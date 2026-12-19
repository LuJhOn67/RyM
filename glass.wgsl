// RyM Engine, first try. Every pass is a triangle over the whole window:
// 1. The scene, into a texture: the picture, and a list of songs that scrolls.
// 2. Into a second texture: the scene, and the first layer of glass (the panel, the player bar).
// 3. On the screen: that, the second layer of glass (the buttons on the bar), and the text.
// Each glass layer reads what is under it, so glass bends glass too.
//
// The glass's optics (after rust-glass's glass.wgsl, MasterKPG, Apache-2.0/MIT): the glass is
// flat in the middle and curves down near its outline. A ray through the curve is bent toward
// the middle, so pixels near the edge show what's behind from further inside, squeezed. Red
// bends a little more than blue (dispersion), so the edge gets a faint rainbow. Shapes of one
// layer join with a smooth minimum, so they flow into each other like drops.

const SHAPES: u32 = 8u;

struct U {
    screen: vec2f,
    bg: vec2f,
    mouse: vec2f,
    blur: f32,     // blur radius in pixels
    bend: f32,     // how far the edge pulls in what's behind, in pixels
    disp: f32,     // dispersion: red and blue bend this much more and less
    band: f32,     // width of the curved edge, in pixels
    surface: f32,  // expressive: the window's colour, 0xRRGGBB
    merge: f32,    // how far apart two shapes start to flow together, in pixels
    progress: f32, // how far into the song, 0 to 1
    k: f32,        // the window's scale (physical pixels per logical one)
    style: f32,    // 0 liquid glass, 1 frosted, 2 solid, 3 solid in the cover's colour, 4 expressive
    tint: f32,     // the cover's colour, 0xRRGGBB (expressive: the panels' colour)
    rect: array<vec4f, 8>,   // x, y, width, height in pixels
    info: array<vec4f, 8>,   // corner radius, layer (0, 1; -1 unused), icon, glow
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var bgt: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var txt: texture_2d<f32>;
@group(0) @binding(5) var under_t: texture_2d<f32>;
@group(0) @binding(6) var bartxt: texture_2d<f32>;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) layer: u32,
};

// The draw's instance number is the glass layer it draws.
@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) layer: u32) -> V {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(xy * 2.0 - 1.0, 0.0, 1.0), layer);
}

// ---- 1. The scene ----

// The picture fills the window (cropped to fit, like `image-fit: cover`), a little darker.
// 0xRRGGBB, carried as a float (exact below 2^24), to a colour.
fn unpack(c: f32) -> vec3f {
    let n = u32(c);
    return vec3f(f32((n >> 16u) & 255u), f32((n >> 8u) & 255u), f32(n & 255u)) / 255.0;
}

fn picture(p: vec2f) -> vec3f {
    let s = max(u.screen.x / u.bg.x, u.screen.y / u.bg.y);
    let size = u.bg * s;
    let uv = (p - (u.screen - size) * 0.5) / size;
    return textureSampleLevel(bgt, samp, uv, 0.0).rgb * 0.8;
}

@fragment
fn fs_scene(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let desktop = u.style >= 9.5;
    let st = select(u.style, u.style - 10.0, desktop);
    // The pages' content is drawn over this by the UI layer, before the glass.
    if (st > 3.5) {
        let a = select(1.0, 0.55, desktop);
        return vec4f(unpack(u.surface) * a, a);
    }
    let a = select(1.0, 0.25, desktop);
    return vec4f(picture(p) * a, a);
}

// ---- 2 and 3. Glass over what is under it ----

// The in-between textures can be larger than the window (see `Gpu::fit`): pixels map 1:1.
fn under(p: vec2f) -> vec3f {
    return textureSampleLevel(under_t, samp, p / vec2f(textureDimensions(under_t)), 0.0).rgb;
}

// Blurred around `p`: 20 taps on a golden-angle spiral (even coverage, no grid pattern).
fn blurred(p: vec2f, r: f32) -> vec3f {
    if (r < 0.5) {
        return under(p);
    }
    var acc = vec3f(0.0);
    for (var i = 0; i < 20; i++) {
        let fi = f32(i);
        let a = fi * 2.39996;
        let o = vec2f(cos(a), sin(a)) * r * sqrt((fi + 0.5) / 20.0);
        acc += under(p + o);
    }
    return acc / 20.0;
}

// Signed distance to a rounded rectangle: below 0 inside, above 0 outside.
fn rounded(p: vec2f, r4: vec4f, radius: f32) -> f32 {
    let c = r4.xy + r4.zw * 0.5;
    let q = abs(p - c) - r4.zw * 0.5 + radius;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// The layer's shapes as one, joined smoothly where they come close.
fn sd(p: vec2f, layer: u32) -> f32 {
    var d = 1e6;
    for (var i = 0u; i < SHAPES; i++) {
        if (u.info[i].y != f32(layer)) {
            continue;
        }
        let b = rounded(p, u.rect[i], u.info[i].x);
        let h = clamp(0.5 + 0.5 * (b - d) / u.merge, 0.0, 1.0);
        d = mix(b, d, h) - u.merge * h * (1.0 - h);
    }
    return d;
}

// Distance to a triangle pointing right, centred, `s` tall (for the play and skip icons).
// Three edges: the flat left one and the two slanted ones (mirrored by `abs`).
fn tri(q: vec2f, s: f32) -> f32 {
    let a = s * 0.45;
    let h = s * 0.5;
    let left = -a - q.x;
    let slant = dot(vec2f(q.x, abs(q.y)) - vec2f(a, 0.0), normalize(vec2f(h, 2.0 * a)));
    return max(left, slant);
}

// White icons on the buttons: 1 back, 2 play, 3 pause, 4 next. Coverage 0 to 1.
fn icon(p: vec2f, layer: u32) -> f32 {
    var a = 0.0;
    for (var i = 0u; i < SHAPES; i++) {
        let kind = u.info[i].z;
        if (u.info[i].y != f32(layer) || kind < 0.5) {
            continue;
        }
        let r = u.rect[i];
        let s = r.w * 0.36;
        var q = p - (r.xy + r.zw * 0.5);
        var d = 1e6;
        if (kind > 0.5 && kind < 1.5) {
            q.x = -q.x;
        }
        if (kind > 1.5 && kind < 2.5) {
            d = tri(q - vec2f(s * 0.12, 0.0), s);
        } else if (kind > 2.5 && kind < 3.5) {
            let bar = abs(vec2f(abs(q.x) - s * 0.25, q.y)) - vec2f(s * 0.1, s * 0.45);
            d = max(bar.x, bar.y);
        } else {
            let t = tri(q + vec2f(s * 0.12, 0.0), s * 0.85);
            let bar = abs(q - vec2f(s * 0.42, 0.0)) - vec2f(s * 0.07, s * 0.4);
            d = min(t, max(bar.x, bar.y));
        }
        a = max(a, clamp(0.5 - d, 0.0, 1.0));
    }
    return a;
}

@fragment
fn fs_copy(v: V) -> @location(0) vec4f {
    return textureSampleLevel(under_t, samp, v.pos.xy / vec2f(textureDimensions(under_t)), 0.0);
}

@fragment
fn fs_glass(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let d = sd(p, v.layer);
    // Outside: a soft shadow below the glass.
    if (d > 0.5) {
        // The shadow is gone (under 1/255) this far out.
        if (d > 110.0) {
            return vec4f(0.0);
        }
        let ds = sd(p - vec2f(0.0, 10.0), v.layer);
        let a = 0.28 * exp(-max(ds, 0.0) / 18.0);
        return vec4f(0.0, 0.0, 0.0, a);
    }
    let depth = -d;
    // Outward normal from the distance field's slope; only the bevel and the rim use it.
    var n = vec2f(0.0);
    if (depth < max(u.band, 3.0)) {
        n = normalize(vec2f(sd(p + vec2f(1.0, 0.0), v.layer) - sd(p - vec2f(1.0, 0.0), v.layer),
                            sd(p + vec2f(0.0, 1.0), v.layer) - sd(p - vec2f(0.0, 1.0), v.layer)) + vec2f(1e-5));
    }
    // A quarter-circle bevel: 1 right at the rim, falling to 0 at the end of the curve.
    let t = clamp(depth / u.band, 0.0, 1.0);
    let curve = 1.0 - sqrt(max(1.0 - (1.0 - t) * (1.0 - t), 0.0));
    // Pull what's behind from further inside (against the outward normal).
    let shift = -n * curve * u.bend;
    let desktop = u.style >= 9.5;
    let st = select(u.style, u.style - 10.0, desktop);
    // Solid styles read nothing behind: a dark grey, or the cover's colour darkened.
    var col: vec3f;
    if (st > 3.5) {
        col = unpack(u.tint);
    } else if (st > 2.5) {
        col = unpack(u.tint) * 0.45;
    } else if (st > 1.5) {
        col = vec3f(0.11, 0.11, 0.12);
    } else {
        // Colours split only where the bevel bends; inside it one blur serves all three.
        col = blurred(p + shift, u.blur);
    }
    if (curve > 0.0 && st < 0.5) {
        col = vec3f(blurred(p + shift * (1.0 + u.disp), u.blur).r, col.g, blurred(p + shift * (1.0 - u.disp), u.blur).b);
    }
    // Expressive is flat Material: no white haze and no lit rim.
    if (st < 3.5) {
        col = mix(col, vec3f(1.0), 0.06);
        // The rim catches light from the top-left, and a little all round.
        let lit = max(dot(n, normalize(vec2f(-1.0, -1.0))), 0.0);
        col += smoothstep(3.0, 0.0, depth) * (0.18 + 0.55 * lit);
    }
    // A shape under the pointer glows (info.w, 0 to 1, follows a spring).
    for (var i = 0u; i < SHAPES; i++) {
        if (u.info[i].y == f32(v.layer) && rounded(p, u.rect[i], u.info[i].x) < 0.0) {
            col += 0.12 * u.info[i].w;
        }
    }
    // The pointer lights the glass under it.
    let m = distance(p, u.mouse);
    col += 0.08 * exp(-(m * m) / (2.0 * 110.0 * 110.0));
    col = mix(col, vec3f(1.0), icon(p, v.layer));
    let a = clamp(0.5 - d, 0.0, 1.0);
    return vec4f(col * a, a);
}

// On the player bar (shape 1), under the buttons' glass: the cover, the song, the progress.
@fragment
fn fs_bar(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let bar = u.rect[1];
    let k = u.k;
    // The cover: a rounded square at the left, the picture's middle cropped into it.
    let side = bar.w - 16.0 * k;
    let cover = vec4f(bar.x + 18.0 * k, bar.y + 8.0 * k, side, side);
    let dc = rounded(p, cover, 12.0 * k);
    if (dc < 0.5) {
        let short = min(u.bg.x, u.bg.y);
        let uv = (vec2f(0.5) * u.bg + ((p - cover.xy) / side - 0.5) * short) / u.bg;
        let a = clamp(0.5 - dc, 0.0, 1.0);
        return vec4f(textureSampleLevel(bgt, samp, uv, 0.0).rgb * a, a);
    }
    // The song and the artist, beside the cover.
    let size = vec2f(textureDimensions(bartxt));
    let uv = (p - vec2f(cover.x + side + 14.0 * k, bar.y + (bar.w - size.y) * 0.5)) / size;
    if (all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0))) {
        let a = textureSampleLevel(bartxt, samp, uv, 0.0).a;
        return vec4f(vec3f(a), a);
    }
    // The progress: a thin line along the bottom, from the song's name to the bar's end.
    let x0 = cover.x + side + 14.0 * k;
    let x1 = bar.x + bar.z - bar.w * 0.5;
    let line = vec4f(x0, bar.y + bar.w - 9.0 * k, x1 - x0, 3.0 * k);
    let dl = rounded(p, line, 1.5 * k);
    if (dl < 0.5) {
        let played = p.x < mix(x0, x1, u.progress);
        let a = clamp(0.5 - dl, 0.0, 1.0) * select(0.3, 0.95, played);
        return vec4f(vec3f(a), a);
    }
    return vec4f(0.0);
}

@fragment
fn fs_text(v: V) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(txt));
    let origin = u.rect[0].xy + vec2f(28.0, 26.0);
    let uv = (v.pos.xy - origin) / size;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return vec4f(0.0);
    }
    let a = textureSampleLevel(txt, samp, uv, 0.0).a;
    return vec4f(vec3f(a), a);
}
