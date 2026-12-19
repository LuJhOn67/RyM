// The UI layer: many small quads in one draw, over everything else. Each quad is a rounded
// rectangle (buttons, sliders, fields, menus) or a letter cut from the glyph atlas.

struct Screen {
    size: vec2f,
    _pad: vec2f,
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var picture: texture_2d<f32>;
@group(0) @binding(4) var thumbs: texture_2d<f32>;

struct Quad {
    @location(0) rect: vec4f,  // x, y, width, height in pixels
    @location(1) uv: vec4f,    // a letter's place in the atlas, 0 to 1 (u0, v0, u1, v1)
    @location(2) color: vec4f, // straight alpha
    @location(3) extra: vec4f, // corner radius, kind (0 shape, 1 letter, 2 the cover, 3 a small cover), border width, 0
    @location(4) clip: vec4f,  // nothing is drawn outside this (x, y, width, height)
};

struct V {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) uv: vec2f,
    @location(2) color: vec4f,
    @location(3) @interpolate(flat) rect: vec4f,
    @location(4) @interpolate(flat) extra: vec4f,
    @location(5) @interpolate(flat) clip: vec4f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32, q: Quad) -> V {
    // Two triangles: corners 0 1 2, 2 1 3.
    let corner = array<vec2f, 6>(vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0))[i];
    let p = q.rect.xy + corner * q.rect.zw;
    let clip = vec2f(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0);
    return V(vec4f(clip, 0.0, 1.0), corner * q.rect.zw, mix(q.uv.xy, q.uv.zw, corner), q.color, q.rect, q.extra, q.clip);
}

fn rounded(p: vec2f, size: vec2f, r: f32) -> f32 {
    let q = abs(p - size * 0.5) - size * 0.5 + r;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    if (p.x < v.clip.x || p.y < v.clip.y || p.x > v.clip.x + v.clip.z || p.y > v.clip.y + v.clip.w) {
        discard;
    }
    var a: f32;
    if (v.extra.y > 1.5) {
        // The cover or a small cover, in a rounded shape.
        let d = rounded(v.local, v.rect.zw, min(v.extra.x, min(v.rect.z, v.rect.w) * 0.5));
        let al = clamp(0.5 - d, 0.0, 1.0) * v.color.a;
        var c: vec3f;
        if (v.extra.y > 2.5) {
            c = textureSampleLevel(thumbs, samp, v.uv, 0.0).rgb;
        } else {
            c = textureSampleLevel(picture, samp, v.uv, 0.0).rgb;
        }
        return vec4f(c * al, al);
    }
    if (v.extra.y > 0.5) {
        // Gamma-corrected alpha for crisp anti-aliased glyphs on sRGB targets.
        a = pow(clamp(textureSampleLevel(atlas, samp, v.uv, 0.0).r, 0.0, 1.0), 0.78);
    } else {
        let r = min(v.extra.x, min(v.rect.z, v.rect.w) * 0.5);
        let d = rounded(v.local, v.rect.zw, r);
        a = clamp(0.5 - d, 0.0, 1.0);
        // A border: only the ring `extra.z` wide inside the outline.
        if (v.extra.z > 0.0) {
            a = a * clamp(0.5 + d + v.extra.z, 0.0, 1.0);
        }
    }
    a = a * v.color.a;
    return vec4f(v.color.rgb * a, a);
}
