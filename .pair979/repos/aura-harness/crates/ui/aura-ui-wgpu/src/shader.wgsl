// Boxes and glyphs, one instance each, drawn as a strip of four
// vertices. Colours arrive as straight sRGB; the output is premultiplied
// (the pipeline blends premultiplied alpha), and linear when the target
// is an sRGB format, which converts back on write.

struct Frame {
    size: vec2<f32>,
    srgb: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Instance {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) radius: f32,
    @location(5) border: f32,
    @location(6) kind: u32,
};

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) rect: vec4<f32>,
    @location(1) @interpolate(flat) uv: vec4<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) border_color: vec4<f32>,
    @location(4) @interpolate(flat) shape: vec2<f32>,
    @location(5) @interpolate(flat) kind: u32,
};

@vertex
fn vertex(@builtin(vertex_index) index: u32, instance: Instance) -> Out {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let pixel = instance.rect.xy + corner * instance.rect.zw;
    let clip = pixel / frame.size * 2.0 - 1.0;
    var out: Out;
    out.position = vec4<f32>(clip.x, -clip.y, 0.0, 1.0);
    out.rect = instance.rect;
    out.uv = instance.uv;
    out.color = instance.color;
    out.border_color = instance.border_color;
    out.shape = vec2<f32>(instance.radius, instance.border);
    out.kind = instance.kind;
    return out;
}

fn linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// `color` premultiplied, in the target's space, times `coverage`.
fn shade(color: vec4<f32>, coverage: f32) -> vec4<f32> {
    var rgb = color.rgb;
    if (frame.srgb > 0.5) {
        rgb = linear(rgb);
    }
    let alpha = color.a * coverage;
    return vec4<f32>(rgb * alpha, alpha);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    if (in.kind == 1u) {
        let texel = in.uv.xy + floor(in.position.xy - in.rect.xy);
        let coverage = textureLoad(atlas, vec2<i32>(texel), 0).r;
        return shade(in.color, coverage);
    }
    let half = in.rect.zw * 0.5;
    let p = in.position.xy - (in.rect.xy + half);
    let radius = min(in.shape.x, min(half.x, half.y));
    let q = abs(p) - half + radius;
    let distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    let outer = clamp(0.5 - distance, 0.0, 1.0);
    let inner = clamp(0.5 - (distance + in.shape.y), 0.0, 1.0);
    return shade(in.color, inner) + shade(in.border_color, outer - inner);
}
