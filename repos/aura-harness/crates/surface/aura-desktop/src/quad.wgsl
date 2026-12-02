// One quad of the display list per instance, as a strip of four corners.
// Positions and atlas coordinates are whole pixels, and the atlas is read
// texel for pixel, never filtered.

struct Frame {
    // The target, in pixels
    size: vec2<f32>,
    unused: vec2<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Quad {
    @location(0) at: vec2<i32>,
    @location(1) size: vec2<u32>,
    @location(2) texel: vec2<u32>,
    @location(3) color: vec4<f32>,
    // 0: the color; 1: the color through the atlas's coverage; 2: the
    // atlas's colors
    @location(4) fill: u32,
}

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    // Low byte is the fill. The next byte is a solid's corner radius in
    // its low nibble and, in its high nibble, which corners that rounds.
    @location(2) @interpolate(flat) fill: u32,
    // Pixel position inside the quad, and the quad's size. A pixel's
    // center is where this interpolates to.
    @location(3) local: vec2<f32>,
    @location(4) @interpolate(flat) extent: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, quad: Quad) -> Corner {
    let across = vec2<f32>(f32(index & 1u), f32(index >> 1u)) * vec2<f32>(quad.size);
    let pixel = vec2<f32>(quad.at) + across;
    var corner: Corner;
    corner.position = vec4<f32>(
        pixel.x / frame.size.x * 2.0 - 1.0,
        1.0 - pixel.y / frame.size.y * 2.0,
        0.0,
        1.0,
    );
    corner.texel = vec2<f32>(quad.texel) + across;
    corner.color = quad.color;
    corner.fill = quad.fill;
    corner.local = across;
    corner.extent = vec2<f32>(quad.size);
    return corner;
}

// Colors are not premultiplied; the target blends them by their alpha.
@fragment
fn fragment(corner: Corner) -> @location(0) vec4<f32> {
    let kind = corner.fill & 0xffu;
    if kind == 0u {
        let packed = corner.fill >> 8u;
        let radius = f32(packed & 0xfu);
        if radius == 0.0 {
            return corner.color;
        }
        let cover = round_cover(corner.local, corner.extent, radius, packed >> 4u);
        return vec4<f32>(corner.color.rgb, corner.color.a * cover);
    }
    // A pixel's center is half a texel in, so this rounds down to it.
    let texel = textureLoad(atlas, vec2<i32>(corner.texel), 0);
    let alpha = corner.color.a * texel.a;
    if kind == 1u {
        return vec4<f32>(corner.color.rgb, alpha);
    }
    return vec4<f32>(texel.rgb, alpha);
}

// How much of the pixel at `local` (its center) is inside a rectangle of
// `extent` with corners rounded to `radius`, about one pixel of edge.
// `mask` picks the corners: bit 0 the top-left, then top-right,
// bottom-left, bottom-right. `0` rounds every corner. A corner left out
// is square.
fn round_cover(local: vec2<f32>, extent: vec2<f32>, radius: f32, mask: u32) -> f32 {
    let half = extent * 0.5;
    let from_mid = local - half;
    let bit = select(0u, 1u, from_mid.x >= 0.0) + select(0u, 2u, from_mid.y >= 0.0);
    let round_this = mask == 0u || (mask & (1u << bit)) != 0u;
    let r = select(0.0, min(radius, min(half.x, half.y)), round_this);
    let q = abs(from_mid) - (half - vec2<f32>(r));
    let dist = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    return clamp(0.5 - dist, 0.0, 1.0);
}
