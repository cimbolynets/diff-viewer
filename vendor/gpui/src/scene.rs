// Changed from the published crate; Cargo.toml says how.
// todo("windows"): remove
#![cfg_attr(windows, allow(dead_code))]

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    AtlasTextureId, AtlasTile, Background, Bounds, ContentMask, Corners, DevicePixels, Edges, HitboxId, Hsla,
    NativeViewId, Path, PathTiles, Pixels, Point, Radians, Rgba, ScaledPixels, Size, TimedTransformation,
    bounds_tree::BoundsTree,
};
use smallvec::SmallVec;
use std::{
    collections::VecDeque, fmt::Debug, iter::Peekable, ops::Range, rc::Rc, slice, time::Duration,
};

#[expect(missing_docs)]
pub type DrawOrder = u32;

/// A boolean stored as a `u32` so that GPU-facing structs contain no
/// compiler-inserted padding bytes, which would be undefined behavior to
/// reinterpret as `&[u8]` when writing instance buffers. Guaranteed to be
/// `0` or `1` by construction; shaders read it as a `u32`/`uint`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct PaddedBool32(u32);

impl From<bool> for PaddedBool32 {
    fn from(value: bool) -> Self {
        PaddedBool32(value as u32)
    }
}

impl PaddedBool32 {
    /// The wrapped boolean.
    pub fn as_bool(self) -> bool {
        self.0 != 0
    }
}

struct Layer {
    primitives: SmallVec<[Range<usize>; 1]>,
    bounds: Bounds<ScaledPixels>,
    max_kind: PrimitiveKind,
    max_shared_kind: PrimitiveKind,
    /// Whether a native view or a backdrop blur was painted in the layer,
    /// which then can't be drawn as one: what was painted before it has to be
    /// drawn first, and what was painted after it has to cover it.
    has_barrier: bool,
}

#[derive(Default)]
#[expect(missing_docs)]
pub struct Scene {
    pub(crate) paint_operations: Vec<PaintOperation>,
    primitive_bounds: BoundsTree,
    layer_stack: Vec<usize>,
    layers: VecDeque<Layer>,
    pub shadows: Vec<Shadow>,
    pub quads: Vec<Quad>,
    pub paths: Vec<PaintedPath>,
    pub underlines: Vec<Underline>,
    pub monochrome_sprites: Vec<MonochromeSprite>,
    pub subpixel_sprites: Vec<SubpixelSprite>,
    pub polychrome_sprites: Vec<PolychromeSprite>,
    pub surfaces: Vec<PaintSurface>,
    pub native_views: Vec<PaintNativeView>,
    pub backdrop_blurs: Vec<BackdropBlur>,
    animations: Vec<SpriteAnimation>,
    pub(crate) fading_ends: Option<FadingEnds>,
    pub(crate) rounded_masks: Vec<RoundedMask>,
}

/// Where what is painted fades out: the left and the right end of `bounds`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FadingEnds {
    pub bounds: Bounds<ScaledPixels>,
    pub left: ScaledPixels,
    pub right: ScaledPixels,
    /// The width of the parts of an end that are each as faint throughout.
    pub step: f32,
}

impl FadingEnds {
    /// The parts of `within`, each with how much of what is in it is seen, from 0 to 1.
    fn parts(&self, within: Bounds<ScaledPixels>) -> Vec<(Bounds<ScaledPixels>, f32)> {
        let part = |from: f32, to: f32| {
            let (from, to) = (from.max(within.left().0), to.min(within.right().0));
            Bounds::from_corners(
                crate::point(ScaledPixels(from), within.top()),
                crate::point(ScaledPixels(to), within.bottom()),
            )
        };
        let (start, end) = (self.bounds.left().0, self.bounds.right().0);
        let steps = |width: ScaledPixels| (width.0 / self.step).round() as usize;
        let (left, right) = (steps(self.left), steps(self.right));
        let seen = |i: usize, of: usize| (i as f32 + 0.5) / of as f32;
        let from_left = (0..left).map(|i| {
            let from = start + i as f32 * self.step;
            (part(from, from + self.step), seen(i, left))
        });
        let from_right = (0..right).map(|i| {
            let to = end - i as f32 * self.step;
            (part(to - self.step, to), seen(i, right))
        });
        let middle = part(
            start + left as f32 * self.step,
            end - right as f32 * self.step,
        );
        std::iter::once((middle, 1.))
            .chain(from_left)
            .chain(from_right)
            .filter(|(part, _)| part.size.width.0 > 0.)
            .collect()
    }
}

/// What is painted shows inside `bounds` only, whose corners are rounded.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RoundedMask {
    bounds: Bounds<ScaledPixels>,
    corner_radii: Corners<ScaledPixels>,
}

impl RoundedMask {
    /// `bounds` are whole pixels.
    pub fn new(bounds: Bounds<ScaledPixels>, corner_radii: Corners<ScaledPixels>) -> Self {
        Self {
            bounds,
            corner_radii: corner_radii.clamp_radii_for_quad_size(bounds.size),
        }
    }

    /// How much of a pixel is inside a corner of `radius`, from 0 to 1, as the renderers draw a quad's. It is
    /// so many pixels away from either of the sides that meet there.
    fn seen(radius: ScaledPixels, across: f32, along: f32) -> f32 {
        let (x, y) = (radius.0 - across - 0.5, radius.0 - along - 0.5);
        if x <= 0. || y <= 0. {
            return 1.;
        }
        (0.5 + radius.0 - x.hypot(y)).clamp(0., 1.)
    }

    /// Whether a corner takes something off of `within`.
    fn cuts(&self, within: &Bounds<ScaledPixels>) -> bool {
        let away = |from: ScaledPixels, to: ScaledPixels| (to.0 - from.0).floor().max(0.);
        let left = away(self.bounds.left(), within.left());
        let top = away(self.bounds.top(), within.top());
        let right = away(within.right(), self.bounds.right());
        let bottom = away(within.bottom(), self.bounds.bottom());
        let radii = &self.corner_radii;
        Self::seen(radii.top_left, left, top) < 1.
            || Self::seen(radii.top_right, right, top) < 1.
            || Self::seen(radii.bottom_right, right, bottom) < 1.
            || Self::seen(radii.bottom_left, left, bottom) < 1.
    }

    /// The parts of `within` that are inside, each with how much of what is in it is seen, from 0 to 1, and
    /// none over another: what is between the upper and the lower corners, and beside them each row of pixels
    /// as far as it is seen whole, rows that are as long together, and by itself each pixel that the edge
    /// goes through.
    fn parts(&self, within: Bounds<ScaledPixels>) -> Vec<(Bounds<ScaledPixels>, f32)> {
        let part = |left: f32, top: f32, right: f32, bottom: f32| {
            Bounds::from_corners(
                crate::point(ScaledPixels(left), ScaledPixels(top)),
                crate::point(ScaledPixels(right), ScaledPixels(bottom)),
            )
        };
        let (left, top) = (self.bounds.left().0, self.bounds.top().0);
        let (right, bottom) = (self.bounds.right().0, self.bounds.bottom().0);
        let radii = &self.corner_radii;
        let rows = |a: ScaledPixels, b: ScaledPixels| a.max(b).0.ceil() as usize;
        let high = self.bounds.size.height.0 as usize;
        let upper = rows(radii.top_left, radii.top_right).min(high);
        // A row that upper and lower corners meet in the middle of is whole: it is one of the upper ones.
        let lower = rows(radii.bottom_left, radii.bottom_right).min(high - upper);
        let between = part(left, top + upper as f32, right, bottom - lower as f32);
        let mut parts = vec![(between, 1.)];
        // From the outermost row inwards.
        let upper = (0..upper).map(|row| (row, top + row as f32, radii.top_left, radii.top_right));
        let lower = (0..lower).map(|row| {
            let y = bottom - row as f32 - 1.;
            (row, y, radii.bottom_left, radii.bottom_right)
        });
        let mut whole: Option<Bounds<ScaledPixels>> = None;
        for (row, y, left_radius, right_radius) in upper.chain(lower) {
            if y + 1. <= within.top().0 || y >= within.bottom().0 {
                continue;
            }
            let mut inset = |radius: ScaledPixels, pixel: &dyn Fn(f32) -> Bounds<ScaledPixels>| {
                let mut across = 0.;
                loop {
                    let seen = Self::seen(radius, across, row as f32);
                    if seen >= 1. {
                        return across;
                    }
                    if seen > 0. {
                        parts.push((pixel(across), seen));
                    }
                    across += 1.;
                }
            };
            let from = left + inset(left_radius, &|by| part(left + by, y, left + by + 1., y + 1.));
            let to = right - inset(right_radius, &|by| part(right - by - 1., y, right - by, y + 1.));
            let row = part(from, y, to, y + 1.);
            match &mut whole {
                Some(rows)
                    if rows.left() == row.left()
                        && rows.right() == row.right()
                        && (rows.bottom() == row.top() || rows.top() == row.bottom()) =>
                {
                    *rows = rows.union(&row);
                }
                _ => parts.extend(whole.replace(row).map(|rows| (rows, 1.))),
            }
        }
        parts.extend(whole.map(|rows| (rows, 1.)));
        parts.retain(|(part, _)| !part.is_empty() && part.intersects(&within));
        parts
    }

    /// What of `primitive` is inside.
    fn cut(&self, primitive: Primitive) -> Vec<Primitive> {
        let within = primitive.clipped_bounds();
        if !self.cuts(&within) {
            return vec![primitive];
        }
        // A plain rectangle is the mask's own shape in its color, where the rectangle is.
        if let Primitive::Quad(quad) = &primitive
            && quad.background.as_solid().is_some()
            && quad.corner_radii == Corners::default()
            && quad.border_widths == Edges::default()
        {
            return vec![Primitive::Quad(Quad {
                bounds: self.bounds,
                corner_radii: self.corner_radii,
                content_mask: ContentMask { bounds: within },
                ..*quad
            })];
        }
        let faded = |(part, seen)| {
            let mut primitive = primitive.clone();
            primitive.fade(part, seen);
            primitive
        };
        self.parts(within).into_iter().map(faded).collect()
    }
}

#[expect(missing_docs)]
impl Scene {
    pub fn clear(&mut self) {
        self.paint_operations.clear();
        self.primitive_bounds.clear();
        self.layer_stack.clear();
        self.layers.clear();
        self.paths.clear();
        self.shadows.clear();
        self.quads.clear();
        self.underlines.clear();
        self.monochrome_sprites.clear();
        self.subpixel_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.native_views.clear();
        self.backdrop_blurs.clear();
        self.animations.clear();
        self.fading_ends = None;
        self.rounded_masks.clear();
    }

    /// Inserts a sprite that [`Self::advance_animations`] keeps moving. The
    /// sprite's color is taken as its color before the animation's alpha.
    pub(crate) fn insert_animated_sprite(
        &mut self,
        mut sprite: MonochromeSprite,
        mut animation: SpriteAnimation,
    ) {
        sprite.animation = SpriteAnimationId(self.animations.len() as u32);
        animation.base_color = sprite.color;
        if self.try_insert_primitive(sprite.into()) {
            self.animations.push(animation);
        }
    }

    /// How long the window may wait between presents of this scene while only
    /// its animations need a frame: `None` when nothing in it animates, and
    /// zero when an animation wants every frame.
    pub(crate) fn animation_frame_interval(&self) -> Option<Duration> {
        self.animations
            .iter()
            .map(|animation| {
                animation
                    .transformation
                    .min_frame_interval()
                    .unwrap_or_default()
            })
            .min()
    }

    /// Moves every animated sprite to its pose at `elapsed` time on the app's
    /// synced animation clock, without the scene being rebuilt.
    pub(crate) fn advance_animations(&mut self, elapsed: Duration) {
        for animation in &self.animations {
            let Some(sprite) = self.monochrome_sprites.get_mut(animation.sprite_index) else {
                continue;
            };
            let pose = animation.transformation.at(elapsed);
            sprite.transformation = pose.into_matrix(animation.center, animation.scale_factor);
            sprite.color = animation.base_color.opacity(pose.alpha_factor());
        }
    }

    pub fn len(&self) -> usize {
        self.paint_operations.len()
    }

    pub fn push_layer(&mut self) {
        self.layer_stack.push(self.layers.len());
        self.layers.push_back(Layer {
            primitives: SmallVec::new(),
            bounds: Bounds::default(),
            max_kind: PrimitiveKind::Shadow,
            max_shared_kind: PrimitiveKind::NativeView,
            has_barrier: false,
        });
        self.paint_operations.push(PaintOperation::StartLayer);
    }

    pub fn pop_layer(&mut self) {
        self.layer_stack.pop();
        if self.layer_stack.is_empty() {
            while let Some(layer) = self.layers.pop_front() {
                self.insert_layer(layer);
            }
        }
        self.paint_operations.push(PaintOperation::EndLayer);
    }

    fn insert_layer(&mut self, layer: Layer) {
        if layer.primitives.is_empty() {
            return;
        }
        if layer.has_barrier {
            self.insert_layer_around_barriers(layer);
            return;
        }
        let order =
            self.primitive_bounds
                .insert(layer.bounds, layer.max_kind, layer.max_shared_kind);
        for index in layer.primitives.into_iter().flatten() {
            if let PaintOperation::Primitive(primitive) = &self.paint_operations[index] {
                let primitive = primitive.clone();
                self.push_primitive(primitive, order);
            }
        }
    }

    /// Inserts a layer that a native view was painted in.
    ///
    /// A layer's primitives share one place in the drawing order, where they
    /// are drawn by kind and not in the order they were painted. A native
    /// view erases what is drawn before it, so the layer is inserted in parts:
    /// what was painted before each view, the view, and what was painted after.
    fn insert_layer_around_barriers(&mut self, layer: Layer) {
        let mut part = Vec::new();
        for index in layer.primitives.into_iter().flatten() {
            let PaintOperation::Primitive(primitive) = &self.paint_operations[index] else {
                continue;
            };
            let primitive = primitive.clone();
            if primitive.kind().is_barrier() {
                self.insert_layer_part(std::mem::take(&mut part));
                self.insert_layer_part(vec![primitive]);
            } else {
                part.push(primitive);
            }
        }
        self.insert_layer_part(part);
    }

    fn insert_layer_part(&mut self, primitives: Vec<Primitive>) {
        let Some(first) = primitives.first() else {
            return;
        };
        let mut bounds = first.ordering_bounds();
        let mut max_kind = PrimitiveKind::Shadow;
        let mut max_shared_kind = PrimitiveKind::NativeView;
        for primitive in &primitives {
            let kind = primitive.kind();
            bounds = bounds.join(&primitive.ordering_bounds());
            max_kind = max_kind.max(kind);
            max_shared_kind = max_shared_kind.min(kind.max_shared_kind());
        }
        let order = self
            .primitive_bounds
            .insert(bounds, max_kind, max_shared_kind);
        for primitive in primitives {
            self.push_primitive(primitive, order);
        }
    }

    pub fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        let primitive = primitive.into();
        let is_cut = || {
            let within = primitive.clipped_bounds();
            !within.is_empty() && self.rounded_masks.iter().any(|mask| mask.cuts(&within))
        };
        let changes = self.fading_ends.is_some() || !self.rounded_masks.is_empty() && is_cut();
        if !changes || !primitive.can_fade() {
            self.try_insert_primitive(primitive);
            return;
        }
        let mut parts = vec![primitive];
        if let Some(ends) = self.fading_ends {
            let faded = |primitive: Primitive| {
                let parts = ends.parts(primitive.clipped_bounds()).into_iter();
                parts.map(move |(part, seen)| {
                    let mut primitive = primitive.clone();
                    primitive.fade(part, seen);
                    primitive
                })
            };
            parts = parts.into_iter().flat_map(faded).collect();
        }
        for mask in &self.rounded_masks {
            parts = parts.into_iter().flat_map(|primitive| mask.cut(primitive)).collect();
        }
        // None of them is over another, so they have one place in the drawing order together.
        let by_themselves = self.layer_stack.is_empty() && parts.len() > 1;
        if by_themselves {
            self.push_layer();
        }
        for part in parts {
            self.try_insert_primitive(part);
        }
        if by_themselves {
            self.pop_layer();
        }
    }

    /// Returns whether the primitive was kept, rather than clipped away.
    fn try_insert_primitive(&mut self, primitive: Primitive) -> bool {
        let clipped_bounds = primitive.clipped_bounds();
        if clipped_bounds.is_empty() {
            return false;
        }

        let kind = primitive.kind();
        if let Some(&layer) = self.layer_stack.last()
            && let Some(layer) = self.layers.get_mut(layer)
        {
            layer.bounds = layer.bounds.join(&clipped_bounds);
            layer.max_kind = layer.max_kind.max(kind);
            layer.max_shared_kind = layer.max_shared_kind.min(kind.max_shared_kind());
            layer.has_barrier |= kind.is_barrier();
            let index = self.paint_operations.len();
            match layer.primitives.last_mut() {
                Some(range) if range.end == index => range.end += 1,
                _ => layer.primitives.push(index..index + 1),
            }
        } else {
            let order = self
                .primitive_bounds
                .insert(primitive.ordering_bounds(), kind, kind.max_shared_kind());
            self.push_primitive(primitive.clone(), order);
        }
        self.paint_operations
            .push(PaintOperation::Primitive(primitive));
        true
    }

    fn push_primitive(&mut self, primitive: Primitive, order: DrawOrder) {
        match primitive {
            Primitive::Shadow(shadow) => self.shadows.push(Shadow { order, ..shadow }),
            Primitive::Quad(quad) => self.quads.push(Quad { order, ..quad }),
            Primitive::Path(mut path) => {
                path.order = order;
                self.paths.push(path);
            }
            Primitive::Underline(underline) => {
                self.underlines.push(Underline { order, ..underline })
            }
            Primitive::MonochromeSprite(sprite) => self
                .monochrome_sprites
                .push(MonochromeSprite { order, ..sprite }),
            Primitive::SubpixelSprite(sprite) => self
                .subpixel_sprites
                .push(SubpixelSprite { order, ..sprite }),
            Primitive::PolychromeSprite(sprite) => self
                .polychrome_sprites
                .push(PolychromeSprite { order, ..sprite }),
            Primitive::Surface(mut surface) => {
                surface.order = order;
                self.surfaces.push(surface);
            }
            Primitive::NativeView(native_view) => self.native_views.push(PaintNativeView {
                order,
                ..native_view
            }),
            Primitive::BackdropBlur(blur) => {
                self.backdrop_blurs.push(BackdropBlur { order, ..blur })
            }
        }
    }

    pub fn replay(&mut self, range: Range<usize>, prev_scene: &Scene) {
        debug_assert!(
            self.rounded_masks.is_empty(),
            "a cached view in a rounded mask is shown as it was cut when it was painted"
        );
        for operation in &prev_scene.paint_operations[range] {
            match operation {
                PaintOperation::Primitive(primitive) => {
                    // Animation ids index the scene they were inserted into.
                    if let Primitive::MonochromeSprite(sprite) = primitive
                        && let Some(animation) =
                            prev_scene.animations.get(sprite.animation.0 as usize)
                    {
                        self.insert_animated_sprite(*sprite, *animation);
                    } else {
                        // It has faded and been cut already.
                        self.try_insert_primitive(primitive.clone());
                    }
                }
                PaintOperation::StartLayer => self.push_layer(),
                PaintOperation::EndLayer => self.pop_layer(),
            }
        }
    }

    pub fn finish(&mut self) {
        debug_assert!(self.layer_stack.is_empty(), "unbalanced scene layers");
        let keys = &mut Vec::new();
        sort_in_place(&mut self.shadows, keys, |shadow| (shadow.order, 0));
        sort_in_place(&mut self.quads, keys, |quad| (quad.order, 0));
        self.paths.sort_by_key(|path| path.order);
        sort_in_place(&mut self.underlines, keys, |underline| (underline.order, 0));
        sort_in_place(&mut self.monochrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.subpixel_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        sort_in_place(&mut self.polychrome_sprites, keys, |sprite| {
            (sprite.order, sprite.tile.texture_id.index)
        });
        self.surfaces.sort_by_key(|surface| surface.order);
        sort_in_place(&mut self.backdrop_blurs, keys, |blur| (blur.order, 0));
        self.native_views
            .sort_by_key(|native_view| native_view.order);
        self.keep_first_painted_native_views();

        // Sorting moved the sprites, so animations learn where theirs ended up.
        if !self.animations.is_empty() {
            for (index, sprite) in self.monochrome_sprites.iter().enumerate() {
                if let Some(animation) = self.animations.get_mut(sprite.animation.0 as usize) {
                    animation.sprite_index = index;
                }
            }
        }
    }

    /// Drops every occurrence of a native view but the one painted first,
    /// because a platform view can only be in one place.
    ///
    /// That is the occurrence whose hitbox takes the view's mouse input. It
    /// isn't always the first in the drawing order, which depends on what each
    /// occurrence overlaps.
    fn keep_first_painted_native_views(&mut self) {
        let native_views = &self.native_views;
        let is_repeated = native_views.iter().enumerate().any(|(index, native_view)| {
            native_views[..index]
                .iter()
                .any(|earlier| earlier.id == native_view.id)
        });
        if !is_repeated {
            return;
        }
        let mut first_painted: Vec<(NativeViewId, HitboxId)> = Vec::new();
        for operation in &self.paint_operations {
            if let PaintOperation::Primitive(Primitive::NativeView(native_view)) = operation
                && !first_painted.iter().any(|(id, _)| *id == native_view.id)
            {
                first_painted.push((native_view.id, native_view.hitbox_id));
            }
        }
        self.native_views
            .retain(|native_view| first_painted.contains(&(native_view.id, native_view.hitbox_id)));
    }

    #[cfg_attr(
        all(
            any(target_os = "linux", target_os = "freebsd"),
            not(any(feature = "x11", feature = "wayland"))
        ),
        allow(dead_code)
    )]
    pub fn batches(&self) -> impl Iterator<Item = PrimitiveBatch> + '_ {
        BatchIterator {
            shadows_start: 0,
            shadows_iter: self.shadows.iter().peekable(),
            quads_start: 0,
            quads_iter: self.quads.iter().peekable(),
            paths_start: 0,
            paths_iter: self.paths.iter().peekable(),
            underlines_start: 0,
            underlines_iter: self.underlines.iter().peekable(),
            monochrome_sprites_start: 0,
            monochrome_sprites_iter: self.monochrome_sprites.iter().peekable(),
            subpixel_sprites_start: 0,
            subpixel_sprites_iter: self.subpixel_sprites.iter().peekable(),
            polychrome_sprites_start: 0,
            polychrome_sprites_iter: self.polychrome_sprites.iter().peekable(),
            surfaces_start: 0,
            surfaces_iter: self.surfaces.iter().peekable(),
            native_views_start: 0,
            native_views_iter: self.native_views.iter().peekable(),
            backdrop_blurs_start: 0,
            backdrop_blurs_iter: self.backdrop_blurs.iter().peekable(),
        }
    }

    /// Splits the batches where a backdrop blur reads the frame.
    ///
    /// Renderers draw a segment's opaque quads up front and then its batches,
    /// and finish the segment before they draw its blurs. That way a blur reads
    /// everything painted before it and nothing painted after it. A scene without
    /// blurs is one segment.
    pub fn segments(&self) -> impl Iterator<Item = SceneSegment> + '_ {
        let mut batches = self.batches();
        let mut quads_end = 0;
        let mut finished = false;
        std::iter::from_fn(move || {
            if finished {
                return None;
            }
            let quads_start = quads_end;
            let mut segment = SceneSegment {
                batches: Vec::new(),
                quads: quads_start..quads_start,
                backdrop_blurs: 0..0,
            };
            finished = true;
            for batch in batches.by_ref() {
                match &batch {
                    PrimitiveBatch::BackdropBlurs(range) => {
                        segment.backdrop_blurs = range.clone();
                        finished = false;
                        break;
                    }
                    PrimitiveBatch::Quads(range) => quads_end = range.end as u32,
                    PrimitiveBatch::Shadows(_)
                    | PrimitiveBatch::Paths(_)
                    | PrimitiveBatch::Underlines(_)
                    | PrimitiveBatch::MonochromeSprites { .. }
                    | PrimitiveBatch::SubpixelSprites { .. }
                    | PrimitiveBatch::PolychromeSprites { .. }
                    | PrimitiveBatch::Surfaces(_)
                    | PrimitiveBatch::NativeViews(_) => {}
                }
                segment.batches.push(batch);
            }
            segment.quads.end = quads_end;
            Some(segment)
        })
    }

    /// Whether any primitive in this scene reads what was drawn before it,
    /// which renderers have to make copyable.
    pub fn has_backdrop_blurs(&self) -> bool {
        !self.backdrop_blurs.is_empty()
    }
}

/// Sorts small `(key, index)` pairs instead of the primitives themselves, then moves each
/// primitive into place once. Primitives are large, so a comparison sort that shuffles them
/// directly spends most of its time copying. Ties keep insertion order, as `sort_by_key`
/// does, because the index is part of what is sorted.
fn sort_in_place<T: Copy>(
    primitives: &mut [T],
    keys: &mut Vec<(u64, u32)>,
    key: impl Fn(&T) -> (u32, u32),
) {
    if primitives.is_sorted_by_key(&key) {
        return;
    }
    keys.clear();
    keys.extend(primitives.iter().enumerate().map(|(index, primitive)| {
        let (major, minor) = key(primitive);
        ((major as u64) << 32 | minor as u64, index as u32)
    }));
    keys.sort_unstable();

    // `keys[target].1` is the source index for `target`. Follow each cycle of that
    // permutation, marking visited slots by pointing them at themselves.
    for start in 0..primitives.len() {
        if keys[start].1 as usize == start {
            continue;
        }
        let displaced = primitives[start];
        let mut target = start;
        loop {
            let source = keys[target].1 as usize;
            keys[target].1 = target as u32;
            if source == start {
                primitives[target] = displaced;
                break;
            }
            primitives[target] = primitives[source];
            target = source;
        }
    }
}

/// The depth step between consecutive quads in a frame with `quad_count` quads.
pub fn quad_depth_scale(quad_count: usize) -> f32 {
    let denominator = (quad_count.min((1 << 24) - 1) + 1).next_power_of_two();
    1.0 / denominator as f32
}

/// Maps a quad's index in [`Scene::quads`] to depth, with greater values closer.
pub fn quad_depth(quad_id: u32, scale: f32) -> f32 {
    ((quad_id + 1) as f32 * scale).min(1.0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
pub(crate) enum PrimitiveKind {
    Shadow,
    #[default]
    Quad,
    Path,
    Underline,
    MonochromeSprite,
    SubpixelSprite,
    PolychromeSprite,
    Surface,
    NativeView,
    BackdropBlur,
}

impl PrimitiveKind {
    /// Kinds that everything painted before them must be drawn before, and
    /// everything painted after them must be drawn after, wherever they meet.
    fn is_barrier(self) -> bool {
        match self {
            Self::NativeView | Self::BackdropBlur => true,
            Self::Shadow
            | Self::Quad
            | Self::Path
            | Self::Underline
            | Self::MonochromeSprite
            | Self::SubpixelSprite
            | Self::PolychromeSprite
            | Self::Surface => false,
        }
    }

    /// We guarantee that overlapping primitives are drawn in paint order.
    /// But, to improve GPU draw batching, the renderer sorts primitives that
    /// share a draw order by kind, then by atlas texture, and only then in
    /// paint order. So, a primitive can only share the draw order of the
    /// topmost primitive it overlaps if that primitive's kind is at most the
    /// one returned here. Otherwise, it needs a new draw order.
    fn max_shared_kind(self) -> Self {
        match self {
            Self::MonochromeSprite => Self::Underline,
            Self::SubpixelSprite => Self::MonochromeSprite,
            Self::PolychromeSprite => Self::SubpixelSprite,
            // A blur over another blur has to see it, so it can't share its order.
            Self::BackdropBlur => Self::NativeView,
            kind => kind,
        }
    }
}

pub(crate) enum PaintOperation {
    Primitive(Primitive),
    StartLayer,
    EndLayer,
}

#[derive(Clone)]
#[expect(missing_docs)]
pub enum Primitive {
    Shadow(Shadow),
    Quad(Quad),
    Path(PaintedPath),
    Underline(Underline),
    MonochromeSprite(MonochromeSprite),
    SubpixelSprite(SubpixelSprite),
    PolychromeSprite(PolychromeSprite),
    Surface(PaintSurface),
    NativeView(PaintNativeView),
    BackdropBlur(BackdropBlur),
}

#[expect(missing_docs)]
impl Primitive {
    pub(crate) fn kind(&self) -> PrimitiveKind {
        match self {
            Primitive::Shadow(_) => PrimitiveKind::Shadow,
            Primitive::Quad(_) => PrimitiveKind::Quad,
            Primitive::Path(_) => PrimitiveKind::Path,
            Primitive::Underline(_) => PrimitiveKind::Underline,
            Primitive::MonochromeSprite(_) => PrimitiveKind::MonochromeSprite,
            Primitive::SubpixelSprite(_) => PrimitiveKind::SubpixelSprite,
            Primitive::PolychromeSprite(_) => PrimitiveKind::PolychromeSprite,
            Primitive::Surface(_) => PrimitiveKind::Surface,
            Primitive::NativeView(_) => PrimitiveKind::NativeView,
            Primitive::BackdropBlur(_) => PrimitiveKind::BackdropBlur,
        }
    }

    pub fn bounds(&self) -> &Bounds<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.bounds,
            Primitive::Quad(quad) => &quad.bounds,
            Primitive::Path(path) => &path.bounds,
            Primitive::Underline(underline) => &underline.bounds,
            Primitive::MonochromeSprite(sprite) => &sprite.bounds,
            Primitive::SubpixelSprite(sprite) => &sprite.bounds,
            Primitive::PolychromeSprite(sprite) => &sprite.bounds,
            Primitive::Surface(surface) => &surface.bounds,
            Primitive::NativeView(native_view) => &native_view.bounds,
            Primitive::BackdropBlur(blur) => &blur.bounds,
        }
    }

    fn can_fade(&self) -> bool {
        !matches!(
            self,
            Primitive::Surface(_) | Primitive::NativeView(_) | Primitive::BackdropBlur(_)
        )
    }

    /// Leaves of it what is in `part`, so much of which is `seen`.
    fn fade(&mut self, part: Bounds<ScaledPixels>, seen: f32) {
        let mask = match self {
            Primitive::Shadow(shadow) => {
                shadow.color = shadow.color.opacity(seen);
                &mut shadow.content_mask
            }
            Primitive::Quad(quad) => {
                quad.background = quad.background.opacity(seen);
                quad.border_color = quad.border_color.opacity(seen);
                &mut quad.content_mask
            }
            Primitive::Path(path) => {
                path.paint.color = path.paint.color.opacity(seen);
                &mut path.paint.content_mask
            }
            Primitive::Underline(underline) => {
                underline.color = underline.color.opacity(seen);
                &mut underline.content_mask
            }
            Primitive::MonochromeSprite(sprite) => {
                sprite.color = sprite.color.opacity(seen);
                &mut sprite.content_mask
            }
            Primitive::SubpixelSprite(sprite) => {
                sprite.color = sprite.color.opacity(seen);
                &mut sprite.content_mask
            }
            Primitive::PolychromeSprite(sprite) => {
                sprite.opacity *= seen;
                &mut sprite.content_mask
            }
            Primitive::Surface(_) | Primitive::NativeView(_) | Primitive::BackdropBlur(_) => return,
        };
        mask.bounds = mask.bounds.intersect(&part);
    }

    fn transformation(&self) -> TransformationMatrix {
        match self {
            Primitive::MonochromeSprite(sprite) => sprite.transformation,
            Primitive::SubpixelSprite(sprite) => sprite.transformation,
            _ => TransformationMatrix::unit(),
        }
    }

    fn clipped_bounds(&self) -> Bounds<ScaledPixels> {
        self.transformation()
            .transform_bounds(*self.bounds())
            .intersect(&self.content_mask().bounds)
    }

    /// The bounds that decide which primitives this one is drawn after, and
    /// which are drawn after it.
    ///
    /// A backdrop blur reads past its own bounds, so what was painted before
    /// it there has to be drawn first, and what is painted later there has to
    /// wait until it has read the frame.
    fn ordering_bounds(&self) -> Bounds<ScaledPixels> {
        let clipped_bounds = self.clipped_bounds();
        match self {
            Primitive::BackdropBlur(blur) => clipped_bounds.dilate(blur.sample_margin()),
            Primitive::Shadow(_)
            | Primitive::Quad(_)
            | Primitive::Path(_)
            | Primitive::Underline(_)
            | Primitive::MonochromeSprite(_)
            | Primitive::SubpixelSprite(_)
            | Primitive::PolychromeSprite(_)
            | Primitive::Surface(_)
            | Primitive::NativeView(_) => clipped_bounds,
        }
    }

    pub fn content_mask(&self) -> &ContentMask<ScaledPixels> {
        match self {
            Primitive::Shadow(shadow) => &shadow.content_mask,
            Primitive::Quad(quad) => &quad.content_mask,
            Primitive::Path(path) => &path.paint.content_mask,
            Primitive::Underline(underline) => &underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &sprite.content_mask,
            Primitive::Surface(surface) => &surface.content_mask,
            Primitive::NativeView(native_view) => &native_view.content_mask,
            Primitive::BackdropBlur(blur) => &blur.content_mask,
        }
    }
}

#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
struct BatchIterator<'a> {
    shadows_start: usize,
    shadows_iter: Peekable<slice::Iter<'a, Shadow>>,
    quads_start: usize,
    quads_iter: Peekable<slice::Iter<'a, Quad>>,
    paths_start: usize,
    paths_iter: Peekable<slice::Iter<'a, PaintedPath>>,
    underlines_start: usize,
    underlines_iter: Peekable<slice::Iter<'a, Underline>>,
    monochrome_sprites_start: usize,
    monochrome_sprites_iter: Peekable<slice::Iter<'a, MonochromeSprite>>,
    subpixel_sprites_start: usize,
    subpixel_sprites_iter: Peekable<slice::Iter<'a, SubpixelSprite>>,
    polychrome_sprites_start: usize,
    polychrome_sprites_iter: Peekable<slice::Iter<'a, PolychromeSprite>>,
    surfaces_start: usize,
    surfaces_iter: Peekable<slice::Iter<'a, PaintSurface>>,
    native_views_start: usize,
    native_views_iter: Peekable<slice::Iter<'a, PaintNativeView>>,
    backdrop_blurs_start: usize,
    backdrop_blurs_iter: Peekable<slice::Iter<'a, BackdropBlur>>,
}

impl<'a> Iterator for BatchIterator<'a> {
    type Item = PrimitiveBatch;

    fn next(&mut self) -> Option<Self::Item> {
        let mut orders_and_kinds = [
            (
                self.shadows_iter.peek().map(|s| s.order),
                PrimitiveKind::Shadow,
            ),
            (self.quads_iter.peek().map(|q| q.order), PrimitiveKind::Quad),
            (
                self.paths_iter.peek().map(|path| path.order),
                PrimitiveKind::Path,
            ),
            (
                self.underlines_iter.peek().map(|u| u.order),
                PrimitiveKind::Underline,
            ),
            (
                self.monochrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::MonochromeSprite,
            ),
            (
                self.subpixel_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::SubpixelSprite,
            ),
            (
                self.polychrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::PolychromeSprite,
            ),
            (
                self.surfaces_iter.peek().map(|s| s.order),
                PrimitiveKind::Surface,
            ),
            (
                self.native_views_iter
                    .peek()
                    .map(|native_view| native_view.order),
                PrimitiveKind::NativeView,
            ),
            (
                self.backdrop_blurs_iter.peek().map(|blur| blur.order),
                PrimitiveKind::BackdropBlur,
            ),
        ];
        orders_and_kinds.sort_by_key(|(order, kind)| (order.unwrap_or(u32::MAX), *kind));

        let first = orders_and_kinds[0];
        let second = orders_and_kinds[1];
        let (batch_kind, max_order_and_kind) = if first.0.is_some() {
            (first.1, (second.0.unwrap_or(u32::MAX), second.1))
        } else {
            return None;
        };

        match batch_kind {
            PrimitiveKind::Shadow => {
                let shadows_start = self.shadows_start;
                let mut shadows_end = shadows_start + 1;
                self.shadows_iter.next();
                while self
                    .shadows_iter
                    .next_if(|shadow| (shadow.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    shadows_end += 1;
                }
                self.shadows_start = shadows_end;
                Some(PrimitiveBatch::Shadows(shadows_start..shadows_end))
            }
            PrimitiveKind::Quad => {
                let quads_start = self.quads_start;
                let mut quads_end = quads_start + 1;
                self.quads_iter.next();
                while self
                    .quads_iter
                    .next_if(|quad| (quad.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    quads_end += 1;
                }
                self.quads_start = quads_end;
                Some(PrimitiveBatch::Quads(quads_start..quads_end))
            }
            PrimitiveKind::Path => {
                let paths_start = self.paths_start;
                let mut paths_end = paths_start + 1;
                self.paths_iter.next();
                while self
                    .paths_iter
                    .next_if(|path| (path.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    paths_end += 1;
                }
                self.paths_start = paths_end;
                Some(PrimitiveBatch::Paths(paths_start..paths_end))
            }
            PrimitiveKind::Underline => {
                let underlines_start = self.underlines_start;
                let mut underlines_end = underlines_start + 1;
                self.underlines_iter.next();
                while self
                    .underlines_iter
                    .next_if(|underline| (underline.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    underlines_end += 1;
                }
                self.underlines_start = underlines_end;
                Some(PrimitiveBatch::Underlines(underlines_start..underlines_end))
            }
            PrimitiveKind::MonochromeSprite => {
                let texture_id = self.monochrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.monochrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.monochrome_sprites_iter.next();
                while self
                    .monochrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.monochrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::SubpixelSprite => {
                let texture_id = self.subpixel_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.subpixel_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.subpixel_sprites_iter.next();
                while self
                    .subpixel_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.subpixel_sprites_start = sprites_end;
                Some(PrimitiveBatch::SubpixelSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::PolychromeSprite => {
                let texture_id = self.polychrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.polychrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.polychrome_sprites_iter.next();
                while self
                    .polychrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.polychrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::Surface => {
                let surfaces_start = self.surfaces_start;
                let mut surfaces_end = surfaces_start + 1;
                self.surfaces_iter.next();
                while self
                    .surfaces_iter
                    .next_if(|surface| (surface.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    surfaces_end += 1;
                }
                self.surfaces_start = surfaces_end;
                Some(PrimitiveBatch::Surfaces(surfaces_start..surfaces_end))
            }
            PrimitiveKind::NativeView => {
                let native_views_start = self.native_views_start;
                let mut native_views_end = native_views_start + 1;
                self.native_views_iter.next();
                while self
                    .native_views_iter
                    .next_if(|native_view| (native_view.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    native_views_end += 1;
                }
                self.native_views_start = native_views_end;
                Some(PrimitiveBatch::NativeViews(
                    native_views_start..native_views_end,
                ))
            }
            PrimitiveKind::BackdropBlur => {
                let blurs_start = self.backdrop_blurs_start;
                let mut blurs_end = blurs_start + 1;
                self.backdrop_blurs_iter.next();
                while self
                    .backdrop_blurs_iter
                    .next_if(|blur| (blur.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    blurs_end += 1;
                }
                self.backdrop_blurs_start = blurs_end;
                Some(PrimitiveBatch::BackdropBlurs(blurs_start..blurs_end))
            }
        }
    }
}

#[derive(Debug)]
#[cfg_attr(
    all(
        any(target_os = "linux", target_os = "freebsd"),
        not(any(feature = "x11", feature = "wayland"))
    ),
    allow(dead_code)
)]
#[allow(missing_docs)]
pub enum PrimitiveBatch {
    Shadows(Range<usize>),
    Quads(Range<usize>),
    Paths(Range<usize>),
    Underlines(Range<usize>),
    MonochromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    SubpixelSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    PolychromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    Surfaces(Range<usize>),
    NativeViews(Range<usize>),
    /// Blurs with nothing drawn between them. They can overlap, so each one has
    /// to be drawn into the frame before the next one reads it.
    BackdropBlurs(Range<usize>),
}

/// The part of a scene drawn between two reads of the frame by backdrop blurs.
/// See [`Scene::segments`].
#[derive(Debug)]
pub struct SceneSegment {
    /// The batches to draw, none of which are backdrop blurs.
    pub batches: Vec<PrimitiveBatch>,
    /// The quads in those batches, as indices into [`Scene::quads`].
    pub quads: Range<u32>,
    /// The blurs to draw after the batches, in order. Empty in the last segment.
    pub backdrop_blurs: Range<usize>,
}

impl PrimitiveBatch {
    #[expect(missing_docs)]
    pub fn label(&self) -> String {
        match self {
            Self::Shadows(range) => format!("shadows ({})", range.len()),
            Self::Quads(range) => format!("quads ({})", range.len()),
            Self::Paths(range) => format!("paths ({})", range.len()),
            Self::Underlines(range) => format!("underlines ({})", range.len()),
            Self::MonochromeSprites { texture_id, range } => {
                format!(
                    "monochrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::SubpixelSprites { texture_id, range } => {
                format!(
                    "subpixel sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::PolychromeSprites { texture_id, range } => {
                format!(
                    "polychrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::Surfaces(range) => format!("surfaces ({})", range.len()),
            Self::NativeViews(range) => format!("native views ({})", range.len()),
            Self::BackdropBlurs(range) => format!("backdrop blurs ({})", range.len()),
        }
    }
}

#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Quad {
    pub order: DrawOrder,
    pub border_style: BorderStyle,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub background: Background,
    pub border_color: Hsla,
    pub corner_radii: Corners<ScaledPixels>,
    pub border_widths: Edges<ScaledPixels>,
}

impl From<Quad> for Primitive {
    fn from(quad: Quad) -> Self {
        Primitive::Quad(quad)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Underline {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub thickness: ScaledPixels,
    pub wavy: PaddedBool32,
}

impl From<Underline> for Primitive {
    fn from(underline: Underline) -> Self {
        Primitive::Underline(underline)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Shadow {
    pub order: DrawOrder,
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub shape_bounds: Bounds<ScaledPixels>,
    pub shape_corner_radii: Corners<ScaledPixels>,
    pub inset: PaddedBool32,
    pub pad: u32, // align to 8 bytes
}

impl From<Shadow> for Primitive {
    fn from(shadow: Shadow) -> Self {
        Primitive::Shadow(shadow)
    }
}

/// The style of a border.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(C)]
pub enum BorderStyle {
    /// A solid border.
    #[default]
    Solid = 0,
    /// A dashed border.
    Dashed = 1,
}

/// A data type representing a 2 dimensional transformation that can be applied to an element.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TransformationMatrix {
    /// 2x2 matrix containing rotation and scale,
    /// stored row-major
    pub rotation_scale: [[f32; 2]; 2],
    /// translation vector
    pub translation: [f32; 2],
}

impl Eq for TransformationMatrix {}

impl TransformationMatrix {
    /// The unit matrix, has no effect.
    pub fn unit() -> Self {
        Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [0.0, 0.0],
        }
    }

    /// Move the origin by a given point
    pub fn translate(self, point: Point<ScaledPixels>) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [point.x.0, point.y.0],
        })
    }

    /// Clockwise rotation in radians around the origin
    pub fn rotate(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [
                [angle.0.cos(), -angle.0.sin()],
                [angle.0.sin(), angle.0.cos()],
            ],
            translation: [0.0, 0.0],
        })
    }

    /// Scale around the origin
    pub fn scale(self, size: Size<f32>) -> Self {
        self.compose(Self {
            rotation_scale: [[size.width, 0.0], [0.0, size.height]],
            translation: [0.0, 0.0],
        })
    }

    /// Perform matrix multiplication with another transformation
    /// to produce a new transformation that is the result of
    /// applying both transformations: first, `other`, then `self`.
    #[inline]
    pub fn compose(self, other: TransformationMatrix) -> TransformationMatrix {
        if other == Self::unit() {
            return self;
        }
        // Perform matrix multiplication
        TransformationMatrix {
            rotation_scale: [
                [
                    self.rotation_scale[0][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][0],
                    self.rotation_scale[0][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][1],
                ],
                [
                    self.rotation_scale[1][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][0],
                    self.rotation_scale[1][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][1],
                ],
            ],
            translation: [
                self.translation[0]
                    + self.rotation_scale[0][0] * other.translation[0]
                    + self.rotation_scale[0][1] * other.translation[1],
                self.translation[1]
                    + self.rotation_scale[1][0] * other.translation[0]
                    + self.rotation_scale[1][1] * other.translation[1],
            ],
        }
    }

    /// The smallest bounds that contain `bounds` once it is transformed.
    pub(crate) fn transform_bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        if *self == Self::unit() {
            return bounds;
        }
        let [[xx, xy], [yx, yy]] = self.rotation_scale;
        let [translate_x, translate_y] = self.translation;
        let corners = [
            bounds.origin,
            bounds.top_right(),
            bounds.bottom_left(),
            bounds.bottom_right(),
        ]
        .map(|corner| {
            Point::new(
                ScaledPixels(xx * corner.x.0 + xy * corner.y.0 + translate_x),
                ScaledPixels(yx * corner.x.0 + yy * corner.y.0 + translate_y),
            )
        });
        let [first, rest @ ..] = corners;
        let top_left = rest.iter().fold(first, |min, corner| min.min(corner));
        let bottom_right = rest.iter().fold(first, |max, corner| max.max(corner));
        Bounds::from_corners(top_left, bottom_right)
    }

    /// Apply transformation to a point, mainly useful for debugging
    pub fn apply(&self, point: Point<Pixels>) -> Point<Pixels> {
        let input = [point.x.0, point.y.0];
        let mut output = self.translation;
        for (i, output_cell) in output.iter_mut().enumerate() {
            for (k, input_cell) in input.iter().enumerate() {
                *output_cell += self.rotation_scale[i][k] * *input_cell;
            }
        }
        Point::new(output[0].into(), output[1].into())
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self::unit()
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct MonochromeSprite {
    pub order: DrawOrder,
    pub animation: SpriteAnimationId,
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
}

/// Refers to an animation of the scene a sprite is inserted into.
///
/// A single `u32` so it fits the sprite's existing padding and leaves the
/// instance layout unchanged on every backend; renderers ignore it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct SpriteAnimationId(u32);

impl SpriteAnimationId {
    /// No animation.
    pub const NONE: Self = Self(u32::MAX);
}

impl Default for SpriteAnimationId {
    fn default() -> Self {
        Self::NONE
    }
}

/// A [`TimedTransformation`] the window applies to a sprite right before
/// every present, so the scene can be presented again without being redrawn.
#[derive(Copy, Clone, Debug)]
pub(crate) struct SpriteAnimation {
    transformation: TimedTransformation,
    center: Point<Pixels>,
    scale_factor: f32,
    base_color: Hsla,
    sprite_index: usize,
}

impl SpriteAnimation {
    pub(crate) fn new(
        transformation: TimedTransformation,
        center: Point<Pixels>,
        scale_factor: f32,
    ) -> Self {
        Self {
            transformation,
            center,
            scale_factor,
            base_color: Hsla::default(),
            sprite_index: usize::MAX,
        }
    }
}

impl From<MonochromeSprite> for Primitive {
    fn from(sprite: MonochromeSprite) -> Self {
        Primitive::MonochromeSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct SubpixelSprite {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub tile: AtlasTile,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub transformation: TransformationMatrix,
}

impl From<SubpixelSprite> for Primitive {
    fn from(sprite: SubpixelSprite) -> Self {
        Primitive::SubpixelSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PolychromeSprite {
    pub order: DrawOrder,
    pub pad: u32,
    pub tile: AtlasTile,
    pub grayscale: PaddedBool32,
    pub opacity: f32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
}

impl From<PolychromeSprite> for Primitive {
    fn from(sprite: PolychromeSprite) -> Self {
        Primitive::PolychromeSprite(sprite)
    }
}

#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct PaintSurface {
    pub order: DrawOrder,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub image_buffer: objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>,
}

impl From<PaintSurface> for Primitive {
    fn from(surface: PaintSurface) -> Self {
        Primitive::Surface(surface)
    }
}

/// Where a platform view shows through the scene.
///
/// The view sits beneath the window's rendered content, so the renderer
/// erases everything painted earlier within these bounds, and everything
/// painted later covers the view. The view is therefore treated as opaque.
#[derive(Clone, Copy, Debug)]
pub struct PaintNativeView {
    /// The view's position among the scene's other primitives.
    pub order: DrawOrder,
    /// The view these bounds belong to.
    pub id: NativeViewId,
    /// The hitbox that decides whether a mouse position reaches the view.
    pub hitbox_id: HitboxId,
    /// Where the view is laid out, before clipping.
    pub bounds: Bounds<ScaledPixels>,
    /// The clip applied to the view.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The color to show where the view has not caught up with these bounds,
    /// or a transparent color for none.
    pub background: Hsla,
}

impl From<PaintNativeView> for Primitive {
    fn from(native_view: PaintNativeView) -> Self {
        Primitive::NativeView(native_view)
    }
}

/// Blurs what was drawn before it beneath its bounds, like CSS
/// `backdrop-filter: blur()`.
///
/// Everything painted earlier that overlaps the bounds is drawn first, the
/// renderer blurs that and draws it back inside the bounds' rounded corners,
/// and everything painted later is drawn over it.
#[derive(Debug, Copy, Clone)]
#[repr(C)]
pub struct BackdropBlur {
    /// The blur's position among the scene's other primitives.
    pub order: DrawOrder,
    /// The Gaussian standard deviation, in device pixels.
    pub sigma: ScaledPixels,
    /// Where the blurred backdrop is shown.
    pub bounds: Bounds<ScaledPixels>,
    /// The clip applied to the blurred backdrop.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The corners the blurred backdrop is rounded to.
    pub corner_radii: Corners<ScaledPixels>,
    /// How strongly the blurred backdrop replaces the sharp one, from 0 to 1.
    pub opacity: f32,
    /// How the blurred backdrop is seen through the pane, its lengths in
    /// device pixels.
    pub glass: BackdropGlass,
}

/// What a pane of glass does to a backdrop besides blurring it. By default, nothing.
#[derive(Debug, Copy, Clone, PartialEq)]
#[repr(C)]
pub struct BackdropGlass {
    /// How far in from the edge the pane is a lens, which bends the backdrop.
    pub rim: f32,
    /// How much further in from the very edge what is seen there is: less and
    /// less over the rim.
    pub bend: f32,
    /// The luminance (linear, from 0 to 1) up to which light passes as it is.
    /// Brighter light is held back, or darker light with `holds_dark`, which
    /// counts from white.
    pub knee: f32,
    /// What light that is held back comes near to but never passes.
    pub most: f32,
    /// Whether it is the dark that is held back.
    pub holds_dark: bool,
    /// What is laid over the backdrop.
    pub tint: Hsla,
    /// The light on the edge.
    pub light: BackdropLight,
}

/// White light on the edge of a pane of glass: a gradient from one end of the
/// pane, and a second one from the other end.
#[derive(Debug, Copy, Clone, Default, PartialEq)]
#[repr(C)]
pub struct BackdropLight {
    /// How far in from the edge it is.
    pub width: f32,
    /// Where it comes from: the angle, in degrees, of a linear gradient that
    /// starts there.
    pub angle: f32,
    /// How strong it is there, from 0 to 1.
    pub near: f32,
    /// Which share of `near` is left at `near_reach`, and further on.
    pub near_rest: f32,
    /// How far over the pane it fades, from 0 to 1.
    pub near_reach: f32,
    /// How strong the light from the other end is there.
    pub far: f32,
    /// How far it fades to nothing.
    pub far_reach: f32,
}

impl BackdropLight {
    /// What a position from the middle of `bounds` is multiplied by to get how
    /// far it is over the pane, from -0.5 to 0.5: as for the gradient of a quad.
    fn along(&self, bounds: Bounds<ScaledPixels>) -> [f32; 2] {
        let (sin, cos) = (self.angle - 90.0).to_radians().sin_cos();
        let (width, height) = (bounds.size.width.0, bounds.size.height.0);
        let (x, y) = if width > height {
            (cos, sin * height / width)
        } else {
            (cos * width / height, sin)
        };
        let extent = if x.abs() > y.abs() { width } else { height };
        let length = x.hypot(y) * extent;
        [x / length, y / length]
    }
}

impl Default for BackdropGlass {
    fn default() -> Self {
        Self {
            rim: 0.0,
            bend: 0.0,
            knee: 1.0,
            most: 1.0,
            holds_dark: false,
            tint: Hsla::default(),
            light: BackdropLight::default(),
        }
    }
}

impl BackdropBlur {
    /// How far outside its bounds a blur reads the backdrop: three standard
    /// deviations, where the Gaussian has faded to almost nothing.
    pub fn sample_margin(&self) -> ScaledPixels {
        ScaledPixels((self.sigma.0 * 3.0).ceil())
    }
}

/// How a renderer reads and blurs the backdrop of a [`BackdropBlur`]: it
/// copies `region` of the frame, shrinks it by `factor` with a box filter,
/// blurs it with a separable Gaussian of `sigma`, and draws it back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropBlurPlan {
    /// The region of the frame to copy, in device pixels.
    pub region: Bounds<DevicePixels>,
    /// Device pixels per texel of the shrunk region.
    pub factor: u32,
    /// The size of the shrunk region, in texels.
    pub shrunk_size: Size<u32>,
    /// The Gaussian standard deviation, in texels of the shrunk region.
    pub sigma: f32,
}

/// The parameters of one pass of a backdrop blur, laid out for a GPU uniform
/// or constant buffer: 176 bytes, with no padding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct BackdropBlurParams {
    /// Where the blurred backdrop is shown: x, y, width, height.
    pub bounds: [f32; 4],
    /// The content mask: x, y, width, height.
    pub clip: [f32; 4],
    /// Top left, top right, bottom right, bottom left.
    pub corner_radii: [f32; 4],
    /// The device position of texel (0, 0) of the copied region.
    pub sample_origin: [f32; 2],
    /// How many texels of the pass's source texture hold the region.
    pub source_size: [f32; 2],
    /// The full size of the pass's source texture.
    pub texture_size: [f32; 2],
    /// (1, 0) for the horizontal pass, (0, 1) for the vertical one.
    pub direction: [f32; 2],
    /// The size of the frame.
    pub viewport: [f32; 2],
    /// The Gaussian standard deviation, in texels of the shrunk region.
    pub sigma: f32,
    /// Device pixels per texel of the shrunk region.
    pub factor: f32,
    /// How strongly the blurred backdrop replaces the sharp one.
    pub opacity: f32,
    /// Nonzero when the target holds premultiplied colors.
    pub premultiplied: u32,
    /// See [`BackdropGlass`], as are the next four.
    pub rim: f32,
    #[allow(missing_docs)]
    pub bend: f32,
    #[allow(missing_docs)]
    pub knee: f32,
    #[allow(missing_docs)]
    pub most: f32,
    #[allow(missing_docs)]
    pub holds_dark: u32,
    /// How far in from the edge the light is; see [`BackdropLight`], as are the
    /// last five.
    pub light_width: f32,
    /// Red, green, blue and alpha of the tint.
    pub tint: [f32; 4],
    /// How far along the light a position is, by its place from the middle.
    pub light_along: [f32; 2],
    #[allow(missing_docs)]
    pub near: f32,
    #[allow(missing_docs)]
    pub near_rest: f32,
    #[allow(missing_docs)]
    pub near_reach: f32,
    #[allow(missing_docs)]
    pub far: f32,
    #[allow(missing_docs)]
    pub far_reach: f32,
    #[allow(missing_docs)]
    pub pad: f32,
}

impl BackdropBlurParams {
    /// The parameters as bytes, for writing to a GPU buffer.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: The struct is `repr(C)` and made only of 4-byte fields, so
        // it has no padding and every byte is initialized.
        unsafe {
            std::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                std::mem::size_of::<Self>(),
            )
        }
    }
}

/// The sizes of the textures a renderer blurs backdrops in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackdropBlurScratchSizes {
    /// The texture that holds the copied region of the frame.
    pub copy: Size<u32>,
    /// Each of the two textures that hold the shrunk region.
    pub shrunk: Size<u32>,
}

impl BackdropBlurScratchSizes {
    /// The sizes to allocate to hold these and `current`. They equal `current`
    /// when that is large enough already. Sizes grow in steps, so a blur that
    /// resizes every frame doesn't reallocate every frame.
    pub fn grown_from(self, current: Option<Self>) -> Self {
        let Self { copy, shrunk } = self;
        let grow = |needed: Size<u32>, current: Option<Size<u32>>| {
            let current = current.unwrap_or_default();
            Size {
                width: needed.width.max(current.width).max(1).next_multiple_of(64),
                height: needed
                    .height
                    .max(current.height)
                    .max(1)
                    .next_multiple_of(64),
            }
        };
        Self {
            copy: grow(copy, current.map(|current| current.copy)),
            shrunk: grow(shrunk, current.map(|current| current.shrunk)),
        }
    }
}

/// The largest factor a backdrop is shrunk by before it is blurred.
const MAX_BACKDROP_BLUR_DOWNSAMPLE: u32 = 16;

impl BackdropBlurPlan {
    /// The texture sizes this blur needs.
    pub fn scratch_sizes(&self) -> BackdropBlurScratchSizes {
        BackdropBlurScratchSizes {
            copy: Size {
                width: self.region.size.width.0 as u32,
                height: self.region.size.height.0 as u32,
            },
            shrunk: self.shrunk_size,
        }
    }

    /// The parameters of a blur's four passes, in order: shrinking the copy,
    /// blurring across, blurring down, and drawing it into the frame.
    pub fn pass_params(
        &self,
        blur: &BackdropBlur,
        viewport: Size<DevicePixels>,
        scratch: BackdropBlurScratchSizes,
        premultiplied: bool,
    ) -> [BackdropBlurParams; 4] {
        let rect = |bounds: Bounds<ScaledPixels>| {
            [
                bounds.origin.x.0,
                bounds.origin.y.0,
                bounds.size.width.0,
                bounds.size.height.0,
            ]
        };
        let shrunk = [
            self.shrunk_size.width as f32,
            self.shrunk_size.height as f32,
        ];
        let shrunk_texture = [scratch.shrunk.width as f32, scratch.shrunk.height as f32];
        let base = BackdropBlurParams {
            bounds: rect(blur.bounds),
            clip: rect(blur.content_mask.bounds),
            corner_radii: [
                blur.corner_radii.top_left.0,
                blur.corner_radii.top_right.0,
                blur.corner_radii.bottom_right.0,
                blur.corner_radii.bottom_left.0,
            ],
            sample_origin: [self.region.origin.x.0 as f32, self.region.origin.y.0 as f32],
            source_size: shrunk,
            texture_size: shrunk_texture,
            viewport: [viewport.width.0 as f32, viewport.height.0 as f32],
            sigma: self.sigma,
            factor: self.factor as f32,
            opacity: blur.opacity,
            premultiplied: premultiplied as u32,
            rim: blur.glass.rim,
            bend: blur.glass.bend,
            knee: blur.glass.knee,
            most: blur.glass.most,
            holds_dark: blur.glass.holds_dark as u32,
            light_width: blur.glass.light.width,
            tint: {
                let tint = Rgba::from(blur.glass.tint);
                [tint.r, tint.g, tint.b, tint.a]
            },
            light_along: blur.glass.light.along(blur.bounds),
            near: blur.glass.light.near,
            near_rest: blur.glass.light.near_rest,
            near_reach: blur.glass.light.near_reach,
            far: blur.glass.light.far,
            far_reach: blur.glass.light.far_reach,
            ..Default::default()
        };
        [
            BackdropBlurParams {
                source_size: [
                    self.region.size.width.0 as f32,
                    self.region.size.height.0 as f32,
                ],
                texture_size: [scratch.copy.width as f32, scratch.copy.height as f32],
                ..base
            },
            BackdropBlurParams {
                direction: [1.0, 0.0],
                ..base
            },
            BackdropBlurParams {
                direction: [0.0, 1.0],
                ..base
            },
            base,
        ]
    }
}

impl BackdropBlur {
    /// Works out which part of a frame of `viewport` size this blur reads and
    /// how far it is shrunk. Returns `None` when the blur shows nothing.
    pub fn plan(&self, viewport: Size<DevicePixels>) -> Option<BackdropBlurPlan> {
        let sigma = self.sigma.0;
        if sigma <= 0.0 || self.opacity <= 0.0 {
            return None;
        }
        // Only the visible part, so a clipped blur reads less.
        let shown = self.bounds.intersect(&self.content_mask.bounds);
        if shown.is_empty() {
            return None;
        }
        let margin = self.sample_margin().0;
        let left = ((shown.origin.x.0 - margin).floor() as i32).max(0);
        let top = ((shown.origin.y.0 - margin).floor() as i32).max(0);
        let right =
            ((shown.origin.x.0 + shown.size.width.0 + margin).ceil() as i32).min(viewport.width.0);
        let bottom = ((shown.origin.y.0 + shown.size.height.0 + margin).ceil() as i32)
            .min(viewport.height.0);
        if right <= left || bottom <= top {
            return None;
        }
        // Shrink until the blur spans two to four texels, which keeps every
        // pass cheap however wide the blur is.
        let mut factor = 1;
        while factor < MAX_BACKDROP_BLUR_DOWNSAMPLE && sigma / (factor as f32) > 4.0 {
            factor *= 2;
        }
        let width = (right - left) as u32;
        let height = (bottom - top) as u32;
        Some(BackdropBlurPlan {
            region: Bounds {
                origin: Point {
                    x: DevicePixels(left),
                    y: DevicePixels(top),
                },
                size: Size {
                    width: DevicePixels(width as i32),
                    height: DevicePixels(height as i32),
                },
            },
            factor,
            shrunk_size: Size {
                width: width.div_ceil(factor),
                height: height.div_ceil(factor),
            },
            sigma: sigma / factor as f32,
        })
    }
}

impl From<BackdropBlur> for Primitive {
    fn from(blur: BackdropBlur) -> Self {
        Primitive::BackdropBlur(blur)
    }
}


#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathCurve {
    pub p0: Point<f32>,
    pub p1: Point<f32>,
    pub a: Point<f32>,
    pub b: Point<f32>,
    pub sign: f32,
    pub pad: u32, // align to 8 bytes
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathPaint {
    /// The path's bounds, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Background,
    pub even_odd: PaddedBool32,
    pub pad: u32, // align to 8 bytes
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathTile {
    pub paint: u32,
    pub curve_start: u32,
    pub curve_count: u32,
    pub backdrop: i32,
    pub top_left: Point<f32>,
    pub bottom_right: Point<f32>,
    pub reference: Point<f32>,
    pub curves_top_left: Point<f32>,
    pub curves_bottom_right: Point<f32>,
}

#[derive(Clone, Debug)]
#[expect(missing_docs)]
pub struct PaintedPath {
    order: DrawOrder,
    bounds: Bounds<ScaledPixels>,
    tiles: Rc<PathTiles>,
    paint: PathPaint,
}

#[expect(missing_docs)]
impl PaintedPath {
    /// Bins `path` into tiles, to be filled with `color` within `content_mask`.
    pub fn new(
        path: Path,
        scale_factor: f32,
        content_mask: ContentMask<Pixels>,
        color: Background,
    ) -> Self {
        let content_mask = content_mask.scale(scale_factor);
        let mut tiles = path.bin(scale_factor);
        tiles.retain_visible(content_mask.bounds);
        let paint = PathPaint {
            bounds: tiles.bounds(),
            content_mask,
            color,
            even_odd: path.even_odd().into(),
            pad: 0,
        };
        Self {
            order: 0,
            bounds: tiles.painted_bounds(),
            tiles: Rc::new(tiles),
            paint,
        }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.tiles().len()
    }

    pub fn append_to(
        &self,
        paints: &mut Vec<PathPaint>,
        curves: &mut Vec<PathCurve>,
        tiles: &mut Vec<PathTile>,
    ) {
        let paint_index = paints.len() as u32;
        let curve_start = curves.len() as u32;
        paints.push(self.paint);
        curves.extend_from_slice(self.tiles.curves());
        tiles.extend(self.tiles.tiles().iter().map(|tile| PathTile {
            paint: paint_index,
            curve_start: curve_start + tile.curve_start,
            ..*tile
        }));
    }
}

impl From<PaintedPath> for Primitive {
    fn from(path: PaintedPath) -> Self {
        Primitive::Path(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{point, size};

    fn square(x: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(0.)),
            size: size(ScaledPixels(10.), ScaledPixels(10.)),
        }
    }

    fn quad(x: f32) -> Quad {
        Quad {
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            ..Default::default()
        }
    }

    fn underline(x: f32) -> Underline {
        Underline {
            order: 0,
            pad: 0,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            color: Hsla::default(),
            thickness: ScaledPixels(1.),
            wavy: false.into(),
        }
    }

    fn batch_labels(scene: &mut Scene) -> Vec<String> {
        scene.finish();
        scene.batches().map(|batch| batch.label()).collect()
    }

    #[test]
    fn a_native_view_in_a_layer_is_covered_by_what_the_layer_paints_after_it() {
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id: HitboxId::placeholder(),
            bounds: square(0.),
            content_mask: ContentMask { bounds: square(0.) },
            background: Hsla::default(),
        });
        scene.insert_primitive(quad(0.));
        // A quad beside the view shares nothing with it, so it isn't held back.
        scene.insert_primitive(quad(20.));
        scene.pop_layer();
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "native views (1)", "quads (2)"]
        );
    }

    #[test]
    fn a_native_view_painted_twice_is_kept_where_it_was_painted_first() {
        let native_view = |hitbox_id: HitboxId, x: f32| PaintNativeView {
            order: 0,
            id: NativeViewId::for_test(1),
            hitbox_id,
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            background: Hsla::default(),
        };
        let first_hitbox = HitboxId::placeholder();
        let second_hitbox = first_hitbox.next();
        let mut scene = Scene::default();
        // The quad can't be drawn with the underline it covers, so the first
        // occurrence, painted over both, is drawn after the second, which
        // overlaps nothing.
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(native_view(first_hitbox, 0.));
        scene.insert_primitive(native_view(second_hitbox, 20.));
        scene.finish();

        let shown = scene
            .native_views
            .iter()
            .map(|native_view| native_view.bounds)
            .collect::<Vec<_>>();
        assert_eq!(shown, [square(0.)]);
    }

    fn backdrop_blur(x: f32, sigma: f32) -> BackdropBlur {
        BackdropBlur {
            order: 0,
            sigma: ScaledPixels(sigma),
            bounds: square(x),
            content_mask: ContentMask { bounds: square(x) },
            corner_radii: Corners::default(),
            opacity: 1.,
            glass: BackdropGlass::default(),
        }
    }

    #[test]
    fn a_backdrop_blur_in_a_layer_splits_what_the_layer_paints() {
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(backdrop_blur(0., 1.));
        scene.insert_primitive(quad(5.));
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        assert_eq!(
            batch_labels(&mut scene),
            [
                "quads (1)",
                "underlines (1)",
                "backdrop blurs (1)",
                "quads (1)",
                "underlines (1)"
            ]
        );
        assert_eq!(scene.backdrop_blurs.len(), 1);
    }

    #[test]
    fn a_backdrop_blur_is_ordered_against_what_it_reads_outside_its_bounds() {
        // The quads are 2 pixels away from the blur, which reads 6 pixels past
        // its bounds: it is drawn after the first quad and before the second.
        let mut scene = Scene::default();
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(quad(0.));
        scene.insert_primitive(backdrop_blur(12., 2.));
        scene.insert_primitive(quad(24.));
        assert_eq!(
            batch_labels(&mut scene),
            [
                "underlines (1)",
                "quads (1)",
                "backdrop blurs (1)",
                "quads (1)"
            ]
        );
    }

    #[test]
    fn segments_end_where_a_backdrop_blur_reads_the_frame() {
        let segments = |scene: &mut Scene| {
            scene.finish();
            scene
                .segments()
                .map(|segment| {
                    let labels = segment.batches.iter().map(PrimitiveBatch::label);
                    (
                        labels.collect::<Vec<_>>(),
                        segment.quads,
                        segment.backdrop_blurs,
                    )
                })
                .collect::<Vec<_>>()
        };
        let mut scene = Scene::default();
        assert_eq!(segments(&mut scene), [(vec![], 0..0, 0..0)]);

        scene.insert_primitive(quad(0.));
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(quad(100.));
        scene.insert_primitive(backdrop_blur(0., 1.));
        scene.insert_primitive(underline(5.));
        scene.insert_primitive(backdrop_blur(0., 1.));
        scene.insert_primitive(quad(0.));
        assert_eq!(
            segments(&mut scene),
            [
                (
                    vec!["quads (2)".to_string(), "underlines (1)".to_string()],
                    0..2,
                    0..1
                ),
                (vec!["underlines (1)".to_string()], 2..2, 1..2),
                (vec!["quads (1)".to_string()], 2..3, 0..0),
            ]
        );
    }

    #[test]
    fn backdrop_blur_textures_grow_in_steps_and_never_shrink() {
        let sizes = |copy: u32, shrunk: u32| BackdropBlurScratchSizes {
            copy: size(copy, copy),
            shrunk: size(shrunk, shrunk),
        };
        let first = sizes(100, 25).grown_from(None);
        assert_eq!(first, sizes(128, 64));
        assert_eq!(sizes(128, 10).grown_from(Some(first)), first);
        assert_eq!(sizes(129, 10).grown_from(Some(first)), sizes(192, 64));
    }

    #[test]
    fn overlapping_backdrop_blurs_are_drawn_one_after_another() {
        let mut scene = Scene::default();
        scene.insert_primitive(backdrop_blur(0., 1.));
        scene.insert_primitive(backdrop_blur(100., 1.));
        scene.insert_primitive(backdrop_blur(5., 1.));
        scene.finish();
        let drawn = scene
            .backdrop_blurs
            .iter()
            .map(|blur| (blur.order, blur.bounds))
            .collect::<Vec<_>>();
        assert_eq!(drawn, [(1, square(0.)), (1, square(100.)), (2, square(5.))]);
    }

    #[test]
    fn a_backdrop_blur_reads_only_the_part_of_the_frame_it_needs() {
        let viewport = size(DevicePixels(200), DevicePixels(100));
        let blur = BackdropBlur {
            bounds: Bounds {
                origin: point(ScaledPixels(50.), ScaledPixels(-20.)),
                size: size(ScaledPixels(100.), ScaledPixels(60.)),
            },
            content_mask: ContentMask {
                bounds: Bounds {
                    origin: point(ScaledPixels(0.), ScaledPixels(0.)),
                    size: size(ScaledPixels(80.), ScaledPixels(100.)),
                },
            },
            ..backdrop_blur(0., 8.)
        };
        // What is shown runs from (50, 0) to (80, 40), and the blur reads 24
        // pixels more on each side that the frame has.
        let plan = blur.plan(viewport).unwrap();
        assert_eq!(
            plan.region,
            Bounds {
                origin: point(DevicePixels(26), DevicePixels(0)),
                size: size(DevicePixels(78), DevicePixels(64)),
            }
        );
        assert_eq!((plan.factor, plan.sigma), (2, 4.));
        assert_eq!(plan.shrunk_size, size(39, 32));

        let hidden = [
            BackdropBlur {
                sigma: ScaledPixels(0.),
                ..blur
            },
            BackdropBlur {
                opacity: 0.,
                ..blur
            },
            BackdropBlur {
                content_mask: ContentMask { bounds: square(0.) },
                ..blur
            },
            backdrop_blur(300., 8.),
        ];
        for blur in hidden {
            assert_eq!(blur.plan(viewport), None, "{blur:?}");
        }
    }

    #[test]
    fn layers_are_drawn_in_paint_order() {
        // A quad painted after a layer goes above it.
        let mut scene = Scene::default();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(5.));
        assert_eq!(
            batch_labels(&mut scene),
            ["quads (1)", "underlines (2)", "quads (1)"]
        );

        // A layer goes above the layer painted before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }

    #[test]
    fn nested_layers_are_drawn_above_their_parents() {
        // A layer has one draw order, so what it paints after a nested layer
        // still goes below that layer.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(underline(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (2)", "quads (1)"]);

        // The same holds when the nested layer shares its parent's order.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.insert_primitive(quad(0.));
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        scene.insert_primitive(quad(8.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["quads (3)"]);
        assert_eq!(
            scene
                .quads
                .iter()
                .map(|quad| quad.bounds)
                .collect::<Vec<_>>(),
            [square(0.), square(8.), square(5.)]
        );

        // A layer goes above the layers nested in the layer before it.
        let mut scene = Scene::default();
        scene.push_layer();
        scene.push_layer();
        scene.insert_primitive(underline(0.));
        scene.pop_layer();
        scene.pop_layer();
        scene.push_layer();
        scene.insert_primitive(quad(5.));
        scene.pop_layer();
        assert_eq!(batch_labels(&mut scene), ["underlines (1)", "quads (1)"]);
    }
}
