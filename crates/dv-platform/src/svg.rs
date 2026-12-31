//! Pictures without a size of their own, drawn by the app where the system has no program for it.

use resvg::{tiny_skia, usvg};
use std::path::Path;

/// The largest side of a picture, in pixels, whatever size it says it has.
const MOST: f32 = 8192.;

/// [`Tools::convert_picture`](crate::Tools::convert_picture) of an SVG file.
pub(crate) fn convert(picture: &Path, size: Option<u32>, png: &Path) -> Option<()> {
    // Files that it names aren't read.
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_data(&std::fs::read(picture).ok()?, &options).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let side = size.map_or(width.max(height), |size| size as f32).min(MOST);
    let scale = side / width.max(height);
    let pixels = |length: f32| (length * scale).round().max(1.) as u32;
    let mut drawn = tiny_skia::Pixmap::new(pixels(width), pixels(height))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut drawn.as_mut());
    drawn.save_png(png).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_gets_the_size_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let (svg, png) = (dir.path().join("a.svg"), dir.path().join("a.png"));
        std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##).unwrap();
        for (size, is) in [(None, (20, 10)), (Some(100), (100, 50))] {
            convert(&svg, size, &png).unwrap();
            let drawn = tiny_skia::Pixmap::load_png(&png).unwrap();
            assert_eq!((drawn.width(), drawn.height()), is);
            let middle = drawn.pixel(is.0 / 2, is.1 / 2).unwrap();
            assert_eq!((middle.red(), middle.green(), middle.alpha()), (255, 0, 255));
        }
        std::fs::write(&svg, "no drawing").unwrap();
        assert!(convert(&svg, None, &png).is_none());
    }
}
