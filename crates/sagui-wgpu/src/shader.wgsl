struct Globals {
    viewport: vec2<f32>,
    is_srgb_target: f32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(1) @binding(0)
var atlas_tex: texture_2d<f32>;

@group(1) @binding(1)
var atlas_samp: sampler;

struct InstanceInput {
    @location(0) rect: vec4<f32>,   // x, y, w, h in physical pixels
    @location(1) uv: vec4<f32>,     // u0, v0, u1, v1
    @location(2) color: vec4<f32>,  // sRGB r, g, b, a (0..1)
    @location(3) params: vec4<f32>, // radius_px, stroke_width_px, kind (0=fill, 1=stroke, 2=glyph, 3=line, 4=image), thickness
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) params: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: InstanceInput,
) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    let px = inst.rect.xy + c * inst.rect.zw;
    let ndc = vec2<f32>(
        (px.x / globals.viewport.x) * 2.0 - 1.0,
        1.0 - (px.y / globals.viewport.y) * 2.0,
    );

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_pos = c * inst.rect.zw;
    out.size = inst.rect.zw;
    if inst.params.z == 3.0 {
        // Line segment: pass constant start point in uv.xy (end point is in params.xy).
        out.uv = inst.uv.xy;
    } else {
        out.uv = mix(inst.uv.xy, inst.uv.zw, c);
    }
    out.color = inst.color;
    out.params = inst.params;
    return out;
}

fn srgb_to_linear_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn to_target_color(c: vec4<f32>) -> vec4<f32> {
    if globals.is_srgb_target > 0.5 {
        return vec4<f32>(
            srgb_to_linear_channel(c.r),
            srgb_to_linear_channel(c.g),
            srgb_to_linear_channel(c.b),
            c.a,
        );
    }
    return c;
}

fn sd_rounded_box(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let r = clamp(radius, 0.0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let kind = in.params.z;
    let base_color = to_target_color(in.color);

    if kind == 4.0 {
        let texel = textureSampleLevel(atlas_tex, atlas_samp, in.uv, 0.0);
        let rgb = texel.rgb / max(texel.a, 0.0001);
        return to_target_color(vec4<f32>(rgb, texel.a * in.color.a));
    }

    if kind == 3.0 {
        // Segment endpoints are expressed in physical pixels relative to the quad.
        let a = in.uv.xy;
        let b = vec2<f32>(in.params.x, in.params.y);
        let pa = in.local_pos - a;
        let ba = b - a;
        let h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.0001), 0.0, 1.0);
        let dist = length(pa - ba * h) - max(in.params.w * 0.5, 0.5);
        let cov = 1.0 - smoothstep(-0.5, 0.5, dist);
        let alpha = base_color.a * cov;
        if alpha <= 0.001 {
            discard;
        }
        return vec4<f32>(base_color.rgb, alpha);
    }

    if kind > 1.5 {
        // Glyph quad sampled from R8Unorm atlas.
        let cov = textureSample(atlas_tex, atlas_samp, in.uv).r;
        let alpha = base_color.a * cov;
        if alpha <= 0.001 {
            discard;
        }
        return vec4<f32>(base_color.rgb, alpha);
    }

    let half_size = in.size * 0.5;
    let p = in.local_pos - half_size;
    let radius = in.params.x;
    let dist = sd_rounded_box(p, half_size, radius);

    var cov: f32 = 0.0;
    if kind < 0.5 {
        // Filled rounded rect (antialiased SDF).
        cov = 1.0 - smoothstep(-0.5, 0.5, dist);
    } else {
        // Stroked rounded rect: inside outer edge and outside inner edge.
        let stroke_w = max(in.params.y, 1.0);
        let outer_cov = 1.0 - smoothstep(-0.5, 0.5, dist);
        let inner_cov = 1.0 - smoothstep(-0.5, 0.5, dist + stroke_w);
        cov = clamp(outer_cov - inner_cov, 0.0, 1.0);
    }

    let alpha = base_color.a * cov;
    if alpha <= 0.001 {
        discard;
    }
    return vec4<f32>(base_color.rgb, alpha);
}
