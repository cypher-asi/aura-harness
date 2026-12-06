// One quad of the display list per instance, as a strip of four corners.
// Positions and atlas coordinates are whole pixels, and the atlas is read
// texel for pixel, never filtered.
//
// A quad in one of the frame's zooms is the exception: it is scaled and
// moved by the zoom, cut to its clip, covers each pixel by how much of
// the pixel it overlaps, and has its texels averaged over each pixel's
// footprint (`crate::scene::zoom`; `crate::raster::zoom` paints the same
// on the CPU).

// A run of instances drawn scaled: a point `p` of theirs lands at
// `p * scale + offset`, and nothing is drawn outside `clip`.
struct Zoom {
    // First instance of the run, and the one after it
    range: vec2<u32>,
    scale: vec2<f32>,
    offset: vec2<f32>,
    unused: vec2<f32>,
    // Left, top, right and bottom edges
    clip: vec4<f32>,
}

struct Frame {
    // The target, in pixels
    size: vec2<f32>,
    unused: vec2<f32>,
    zoom0: Zoom,
    zoom1: Zoom,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;
// The image viewer's picture, too large for the atlas; 1 x 1 when there
// is none.
@group(0) @binding(2) var picture: texture_2d<f32>;

struct Quad {
    @location(0) at: vec2<i32>,
    @location(1) size: vec2<u32>,
    @location(2) texel: vec2<u32>,
    @location(3) color: vec4<f32>,
    // 0: the color; 1: the color through the atlas's coverage; 2: the
    // atlas's colors; 3: the picture's colors
    @location(4) fill: u32,
}

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    // Low byte is the fill; the next byte is a solid's corner radius;
    // `ZOOMED` is set for a quad of a zoom.
    @location(2) @interpolate(flat) fill: u32,
    // Pixel position inside the quad, and the quad's size. A pixel's
    // center is where this interpolates to.
    @location(3) local: vec2<f32>,
    @location(4) @interpolate(flat) extent: vec2<f32>,
    // A zoomed quad's part on screen (left, top, right, bottom) and its
    // scale; unused otherwise.
    @location(5) @interpolate(flat) shown: vec4<f32>,
    @location(6) @interpolate(flat) scale: vec2<f32>,
}

const ZOOMED: u32 = 0x10000u;
// Most texels read along each axis for one pixel of a shrunk quad.
const MOST_TAPS: f32 = 4.0;

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @builtin(instance_index) instance: u32,
    quad: Quad,
) -> Corner {
    let toward = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    if holds(frame.zoom0, instance) {
        return zoomed(toward, quad, frame.zoom0);
    }
    if holds(frame.zoom1, instance) {
        return zoomed(toward, quad, frame.zoom1);
    }
    let across = toward * vec2<f32>(quad.size);
    let pixel = vec2<f32>(quad.at) + across;
    var corner: Corner;
    corner.position = on_target(pixel);
    corner.texel = vec2<f32>(quad.texel) + across;
    corner.color = quad.color;
    corner.fill = quad.fill;
    corner.local = across;
    corner.extent = vec2<f32>(quad.size);
    corner.scale = vec2<f32>(1.0);
    return corner;
}

fn holds(zoom: Zoom, instance: u32) -> bool {
    return zoom.range.x <= instance && instance < zoom.range.y;
}

fn on_target(pixel: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(
        pixel.x / frame.size.x * 2.0 - 1.0,
        1.0 - pixel.y / frame.size.y * 2.0,
        0.0,
        1.0,
    );
}

// A corner of a zoomed quad: the corner of every whole pixel it touches
// inside the clip, `toward` which one.
fn zoomed(toward: vec2<f32>, quad: Quad, zoom: Zoom) -> Corner {
    let at = vec2<f32>(quad.at);
    let size = vec2<f32>(quad.size);
    let start = at * zoom.scale + zoom.offset;
    let end = (at + size) * zoom.scale + zoom.offset;
    let shown = vec4<f32>(max(start, zoom.clip.xy), min(end, zoom.clip.zw));
    var corner: Corner;
    corner.color = quad.color;
    corner.fill = quad.fill | ZOOMED;
    corner.extent = size;
    corner.shown = shown;
    corner.scale = zoom.scale;
    if shown.z <= shown.x || shown.w <= shown.y {
        // None of it is in the clip: every corner off the target.
        corner.position = vec4<f32>(-2.0, -2.0, 0.0, 1.0);
        return corner;
    }
    let pixel = mix(floor(shown.xy), ceil(shown.zw), toward);
    corner.position = on_target(pixel);
    // Where that corner is in the quad, in the quad's own pixels.
    let local = (pixel - start) / zoom.scale;
    corner.local = local;
    corner.texel = vec2<f32>(quad.texel) + local;
    return corner;
}

// Colors are not premultiplied; the target blends them by their alpha.
@fragment
fn fragment(corner: Corner) -> @location(0) vec4<f32> {
    if (corner.fill & ZOOMED) != 0u {
        return zoomed_fragment(corner);
    }
    let kind = corner.fill & 0xffu;
    if kind == 0u {
        let radius = f32(corner.fill >> 8u);
        if radius == 0.0 {
            return corner.color;
        }
        let cover = round_cover(corner.local, corner.extent, radius);
        return vec4<f32>(corner.color.rgb, corner.color.a * cover);
    }
    // A pixel's center is half a texel in, so this rounds down to it.
    if kind == 3u {
        let shown = textureLoad(picture, vec2<i32>(corner.texel), 0);
        return vec4<f32>(shown.rgb, corner.color.a * shown.a);
    }
    let texel = textureLoad(atlas, vec2<i32>(corner.texel), 0);
    let alpha = corner.color.a * texel.a;
    if kind == 1u {
        return vec4<f32>(corner.color.rgb, alpha);
    }
    return vec4<f32>(texel.rgb, alpha);
}

// A pixel of a zoomed quad, as opaque as the quad covers it.
fn zoomed_fragment(corner: Corner) -> vec4<f32> {
    let pixel = floor(corner.position.xy);
    let shown = corner.shown;
    let cover = overlap(pixel.x, shown.x, shown.z) * overlap(pixel.y, shown.y, shown.w);
    let kind = corner.fill & 0xffu;
    if kind == 0u {
        let radius = f32((corner.fill >> 8u) & 0xffu);
        var rounded = 1.0;
        if radius > 0.0 {
            let dist = round_distance(corner.local, corner.extent, radius);
            let scale = min(corner.scale.x, corner.scale.y);
            rounded = clamp(0.5 - dist * scale, 0.0, 1.0);
        }
        return vec4<f32>(corner.color.rgb, corner.color.a * min(cover, rounded));
    }
    let texel = filtered(kind, corner);
    let alpha = corner.color.a * texel.a * cover;
    if kind == 1u {
        return vec4<f32>(corner.color.rgb, alpha);
    }
    return vec4<f32>(texel.rgb, alpha);
}

// How much of the pixel from `at` to `at + 1` the span from `start` to
// `end` covers.
fn overlap(at: f32, start: f32, end: f32) -> f32 {
    return clamp(min(at + 1.0, end) - max(at, start), 0.0, 1.0);
}

// Texels read along an axis for a pixel of a quad drawn at `scale`.
fn taps(scale: f32) -> u32 {
    if scale >= 1.0 || scale <= 0.0 {
        return 1u;
    }
    return u32(clamp(ceil(1.0 / scale), 1.0, MOST_TAPS));
}

// The texel at `at` of the atlas, or of the picture for `kind` 3.
fn fetch(kind: u32, at: vec2<f32>) -> vec4<f32> {
    if kind == 3u {
        return textureLoad(picture, vec2<i32>(at), 0);
    }
    return textureLoad(atlas, vec2<i32>(at), 0);
}

// The quad's texels under the pixel, not premultiplied: their mean over
// the pixel's footprint when shrunk, read between the four nearest when
// grown. Reads stay inside the quad's own texels.
fn filtered(kind: u32, corner: Corner) -> vec4<f32> {
    let origin = round(corner.texel - corner.local);
    let last = origin + corner.extent - vec2<f32>(1.0);
    let scale = corner.scale;
    var sum = vec4<f32>(0.0);
    if scale.x >= 1.0 && scale.y >= 1.0 {
        let t = corner.texel - vec2<f32>(0.5);
        let base = floor(t);
        let f = t - base;
        let a = premultiplied(fetch(kind, clamp(base, origin, last)));
        let b = premultiplied(fetch(kind, clamp(base + vec2<f32>(1.0, 0.0), origin, last)));
        let c = premultiplied(fetch(kind, clamp(base + vec2<f32>(0.0, 1.0), origin, last)));
        let d = premultiplied(fetch(kind, clamp(base + vec2<f32>(1.0, 1.0), origin, last)));
        sum = mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
    } else {
        let n = vec2<u32>(taps(scale.x), taps(scale.y));
        let count = vec2<f32>(n);
        for (var j = 0u; j < n.y; j += 1u) {
            for (var i = 0u; i < n.x; i += 1u) {
                let along = (vec2<f32>(f32(i), f32(j)) + vec2<f32>(0.5)) / count - vec2<f32>(0.5);
                let at = clamp(floor(corner.texel + along / scale), origin, last);
                sum += premultiplied(fetch(kind, at));
            }
        }
        sum = sum / (count.x * count.y);
    }
    if sum.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(sum.rgb / sum.a, sum.a);
}

fn premultiplied(texel: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(texel.rgb * texel.a, texel.a);
}

// How much of the pixel at `local` (its center) is inside a rectangle of
// `extent` with corners rounded to `radius`, about one pixel of edge.
fn round_cover(local: vec2<f32>, extent: vec2<f32>, radius: f32) -> f32 {
    return clamp(0.5 - round_distance(local, extent, radius), 0.0, 1.0);
}

// How far `local` is outside a rectangle of `extent` with corners
// rounded to `radius`, negative inside.
fn round_distance(local: vec2<f32>, extent: vec2<f32>, radius: f32) -> f32 {
    let half = extent * 0.5;
    let r = min(radius, min(half.x, half.y));
    let q = abs(local - half) - (half - vec2<f32>(r));
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
