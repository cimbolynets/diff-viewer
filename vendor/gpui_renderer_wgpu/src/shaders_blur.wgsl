// Backdrop blur. `BlurParams` matches `gpui::BackdropBlurParams`.
//
// A blur reads a copy of the region of the frame it samples, shrinks it by
// `factor` with a box filter, blurs it with two separable Gaussian passes, and
// draws it back inside the blur's rounded bounds. Every pass uses the same
// parameter block.

struct BlurParams {
    // Where the blurred backdrop is shown, in device pixels: origin, size.
    bounds: vec4<f32>,
    // The content mask, in device pixels: origin, size.
    clip: vec4<f32>,
    // top left, top right, bottom right, bottom left.
    corner_radii: vec4<f32>,
    // The device position of texel (0, 0) of the copied region.
    sample_origin: vec2<f32>,
    // How many texels of this pass's source texture hold the region.
    source_size: vec2<f32>,
    // The full size of this pass's source texture.
    texture_size: vec2<f32>,
    // (1, 0) for the horizontal pass, (0, 1) for the vertical one.
    direction: vec2<f32>,
    // The size of the target of the composite pass.
    viewport: vec2<f32>,
    // The Gaussian standard deviation, in texels of the shrunk region.
    sigma: f32,
    // Device pixels per texel of the shrunk region.
    factor: f32,
    opacity: f32,
    premultiplied: u32,
    // See `gpui::BackdropGlass`: the lens along the edge, and the light held back.
    rim: f32,
    bend: f32,
    knee: f32,
    most: f32,
    holds_dark: u32,
    // See `gpui::BackdropLight`: the light on the edge.
    light_width: f32,
    tint: vec4<f32>,
    light_along: vec2<f32>,
    near: f32,
    near_rest: f32,
    near_reach: f32,
    far: f32,
    far_reach: f32,
    pad: f32,
}

@group(0) @binding(0) var<uniform> params: BlurParams;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var source_sampler: sampler;

const MAX_KERNEL_RADIUS: i32 = 48;

@vertex
fn vs_blur_fullscreen(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vertex_id << 1u) & 2u), f32(vertex_id & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn load_clamped(position: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(params.source_size) - vec2<i32>(1);
    return textureLoad(source, clamp(position, vec2<i32>(0), last), 0);
}

// Averages the `factor` by `factor` texels under each output texel.
@fragment
fn fs_blur_downsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let factor = max(i32(params.factor), 1);
    let origin = vec2<i32>(floor(position.xy)) * factor;
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < factor; y += 1) {
        for (var x = 0; x < factor; x += 1) {
            sum += load_clamped(origin + vec2<i32>(x, y));
        }
    }
    return sum / f32(factor * factor);
}

// One direction of a separable Gaussian, with the edges of the region repeated.
@fragment
fn fs_blur_gaussian(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let center = vec2<i32>(floor(position.xy));
    let sigma = params.sigma;
    if (sigma <= 0.0) {
        return load_clamped(center);
    }
    let radius = min(i32(ceil(sigma * 3.0)), MAX_KERNEL_RADIUS);
    let step = vec2<i32>(params.direction);
    let falloff = -0.5 / (sigma * sigma);
    var sum = vec4<f32>(0.0);
    var weight_sum = 0.0;
    for (var offset = -radius; offset <= radius; offset += 1) {
        let distance = f32(offset);
        let weight = exp(distance * distance * falloff);
        sum += load_clamped(center + step * offset) * weight;
        weight_sum += weight;
    }
    return sum / weight_sum;
}

@vertex
fn vs_blur_composite(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    // Only the part of the bounds inside the content mask is drawn.
    let top_left = max(params.bounds.xy, params.clip.xy);
    let bottom_right = min(params.bounds.xy + params.bounds.zw, params.clip.xy + params.clip.zw);
    let size = max(bottom_right - top_left, vec2<f32>(0.0));
    let unit = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let device = top_left + unit * size;
    let ndc = device / params.viewport * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return vec4<f32>(ndc, 0.0, 1.0);
}

// Signed distance to the rounded bounds: negative inside.
fn blur_bounds_sdf(point: vec2<f32>) -> f32 {
    let half_size = params.bounds.zw * 0.5;
    let center_to_point = point - (params.bounds.xy + half_size);
    var radius: f32;
    if (center_to_point.x < 0.0) {
        radius = select(params.corner_radii.w, params.corner_radii.x, center_to_point.y < 0.0);
    } else {
        radius = select(params.corner_radii.z, params.corner_radii.y, center_to_point.y < 0.0);
    }
    let corner_center_to_point = abs(center_to_point) - half_size + radius;
    if (radius == 0.0) {
        return max(corner_center_to_point.x, corner_center_to_point.y);
    }
    let outside = length(max(vec2<f32>(0.0), corner_center_to_point));
    let inside = min(0.0, max(corner_center_to_point.x, corner_center_to_point.y));
    return outside + inside - radius;
}

// Where what is seen at `point`, `depth` in from the edge, is: the rim is a
// lens, which stretches the backdrop around the middle of the pane, most at the
// very edge.
fn blur_lens(point: vec2<f32>, depth: f32) -> vec2<f32> {
    if (params.rim <= 0.0) {
        return point;
    }
    let t = 1.0 - saturate(depth / params.rim);
    let by = params.bend * t * t;
    let half_size = params.bounds.zw * 0.5;
    let middle = params.bounds.xy + half_size;
    return middle + (point - middle) / (1.0 + by / max(half_size, vec2<f32>(max(by, 1.0))));
}

fn blur_to_linear(color: vec3<f32>) -> vec3<f32> {
    let curve = pow((color + 0.055) / 1.055, vec3<f32>(2.4));
    return select(curve, color / 12.92, color <= vec3<f32>(0.04045));
}

fn blur_from_linear(color: vec3<f32>) -> vec3<f32> {
    let curve = 1.055 * pow(color, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(curve, color * 12.92, color <= vec3<f32>(0.0031308));
}

// Holds the bright back, or the dark, which is counted from white.
fn blur_hold(color: vec3<f32>) -> vec3<f32> {
    if (params.knee >= params.most) {
        return color;
    }
    var light = blur_to_linear(color);
    if (params.holds_dark != 0u) {
        light = 1.0 - light;
    }
    let luminance = dot(light, vec3<f32>(0.2126, 0.7152, 0.0722));
    if (luminance > params.knee) {
        let room = params.most - params.knee;
        light *= (params.knee + room * (1.0 - exp((params.knee - luminance) / room))) / luminance;
    }
    if (params.holds_dark != 0u) {
        light = 1.0 - light;
    }
    return blur_from_linear(saturate(light));
}

// How white the light on the edge makes a position.
fn blur_light(point: vec2<f32>, distance: f32) -> f32 {
    if (params.light_width <= 0.0) {
        return 0.0;
    }
    let in_ring = saturate(0.5 + distance + params.light_width);
    let middle = params.bounds.xy + params.bounds.zw * 0.5;
    let along = dot(point - middle, params.light_along) + 0.5;
    let near = params.near * mix(1.0, params.near_rest, saturate(along / params.near_reach));
    let far = params.far * (1.0 - saturate((1.0 - along) / params.far_reach));
    return in_ring * (1.0 - (1.0 - near) * (1.0 - far));
}

@fragment
fn fs_blur_composite(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let distance = blur_bounds_sdf(position.xy);
    let coverage = saturate(0.5 - distance);
    let alpha = coverage * params.opacity;
    if (alpha <= 0.0) {
        discard;
    }
    let seen = blur_lens(position.xy, -distance);
    let texel = (seen - params.sample_origin) / params.factor;
    let clamped = clamp(texel, vec2<f32>(0.5), params.source_size - vec2<f32>(0.5));
    let color = textureSampleLevel(source, source_sampler, clamped / params.texture_size, 0.0);
    // Where the window is see-through, colors are stored darker by as much.
    var rgb = color.rgb;
    if (color.a > 0.0) {
        rgb = saturate(color.rgb / color.a);
    }
    rgb = blur_hold(rgb);
    rgb = mix(rgb, params.tint.rgb, params.tint.a);
    rgb = mix(rgb, vec3<f32>(1.0), blur_light(position.xy, distance));
    let multiplier = select(1.0, alpha, params.premultiplied != 0u);
    return vec4<f32>(rgb * multiplier, alpha);
}

// Copies a frame drawn off screen to the surface.
@fragment
fn fs_blur_present(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(floor(position.xy)), 0);
}
