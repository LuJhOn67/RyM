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
    cap: vec4f,    // the desktop behind the window: its corner in the monitor's pixels (x, y), on (z), sRGB surface (w)
    rect: array<vec4f, 8>,   // x, y, width, height in pixels
    info: array<vec4f, 8>,   // corner radius, layer (0, 1; -1 unused), icon, glow
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var bgt: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var txt: texture_2d<f32>;
@group(0) @binding(5) var under_t: texture_2d<f32>;
@group(0) @binding(6) var bartxt: texture_2d<f32>;
@group(0) @binding(7) var desk_t: texture_2d<f32>;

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

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

// Clean silky Liquid Glass canvas: smooth two-ring cover blur, soft dark vignette,
// optional bass-reactive Liquid Aurora glow (when u.surface > 0.001 in style 0),
// and zero noisy static grain. `.w` controls desktop translucency cleanly.
fn atmosphere(p: vec2f) -> vec4f {
    var acc = picture(p) * 2.0;
    var wsum = 2.0;
    for (var i = 0; i < 16; i++) {
        let fi = f32(i);
        let a = fi * 2.39996;
        let ring = sqrt((fi + 0.5) / 16.0);
        let w = 1.0 - 0.45 * ring;
        acc += picture(p + vec2f(cos(a), sin(a)) * 46.0 * u.k * ring) * w;
        wsum += w;
    }
    var c = (acc / wsum) * 0.68;
    let uv = p / u.screen;
    let q = (uv - 0.5) * vec2f(1.0, 1.08);
    let edge = smoothstep(0.24, 0.82, length(q));
    c *= mix(1.0, 0.28, edge);
    // Liquid Aurora: smooth flowing cover-tinted light waves pulsing gently with bass (`u.surface`).
    if (u.surface > 0.001) {
        let bass = clamp(u.surface, 0.0, 1.5);
        let tint = unpack(u.tint);
        let phase = u.progress * 36.0;
        let w1 = exp(-distance(uv, vec2f(0.28 + 0.14 * sin(phase), 0.35 + 0.12 * cos(phase * 0.8))) * 2.4);
        let w2 = exp(-distance(uv, vec2f(0.72 + 0.12 * cos(phase * 0.7), 0.65 + 0.14 * sin(phase * 0.9))) * 2.4);
        let accent = max(tint, vec3f(0.25, 0.40, 0.65));
        let accent2 = vec3f(accent.b, accent.r * 0.85, accent.g * 0.95);
        c += (accent * w1 + accent2 * w2) * (0.24 + 0.26 * bass);
    }
    // Clean translucent glass floor so Windows Dark Acrylic shows smoothly without ever washing white.
    return vec4f(max(c, vec3f(0.0)), mix(0.46, 0.76, edge));
}

@fragment
fn fs_scene(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let desktop = u.style >= 9.5;
    let st = select(u.style, u.style - 10.0, desktop);
    if (desktop) {
        // RustyFiles-style deep dark smoked glass over Windows 11 Acrylic:
        // premultiplied dark obsidian at ~68% alpha so blurred windows/desktop behind shine
        // softly through while white text and cards stay high-contrast and never wash white.
        // With the live screen behind (u.cap.z) the window is clear; the veil follows how bright
        // that is (four taps, so text edges don't make it flicker), to keep white text readable.
        let a = 0.68;
        // With the live screen, the window draws what is behind it itself (Windows shows white,
        // not the desktop, behind a clear window without Acrylic). A page card holds the text, so
        // the rest is the plain screen; without one (lyrics) a veil that follows its brightness.
        if (u.cap.z > 0.5) {
            let d = desk(p);
            if (has_card()) {
                return vec4f(d, 1.0);
            }
            let o = 10.0 * u.k;
            let l = (luma(desk(p + vec2f(o, o))) + luma(desk(p + vec2f(-o, o))) + luma(desk(p + vec2f(o, -o))) + luma(desk(p + vec2f(-o, -o)))) * 0.25;
            return vec4f(mix(d, vec3f(0.035, 0.035, 0.045), clamp(0.10 + 0.60 * sqrt(l), 0.10, 0.70)), 1.0);
        }
        return vec4f(vec3f(0.035, 0.035, 0.045) * a, a);
    }
    if (st < 0.5) {
        let at = atmosphere(p);
        return vec4f(at.rgb, 1.0);
    }
    // The pages' content is drawn over this by the UI layer, before the glass.
    if (st > 3.5) {
        return vec4f(unpack(u.surface), 1.0);
    }
    return vec4f(picture(p), 1.0);
}

// ---- 2 and 3. Glass over what is under it ----

// The in-between textures can be larger than the window (see `Gpu::fit`): pixels map 1:1.
fn under(p: vec2f) -> vec3f {
    return textureSampleLevel(under_t, samp, p / vec2f(textureDimensions(under_t)), 0.0).rgb;
}

// The screen behind the window (a live picture of it, see capture.rs): `p` is in the window's pixels.
fn desk(p: vec2f) -> vec3f {
    let c = textureSampleLevel(desk_t, samp, (p + u.cap.xy) / vec2f(textureDimensions(desk_t)), 0.0).rgb;
    // The screen's pixels are sRGB numbers; the window computes in light and the sRGB surface encodes it (u.cap.w).
    return select(c, pow(c, vec3f(2.2)), u.cap.w > 0.5);
}

// Whether a page card (kind 9) is among the shapes, and whether `p` is on it.
fn has_card() -> bool {
    for (var i = 0u; i < SHAPES; i++) {
        if (u.info[i].z > 8.5) {
            return true;
        }
    }
    return false;
}

fn on_card(p: vec2f) -> bool {
    for (var i = 0u; i < SHAPES; i++) {
        if (u.info[i].z > 8.5 && rounded(p, u.rect[i], u.info[i].x) < 0.0) {
            return true;
        }
    }
    return false;
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// What glass reads behind it: the scene, or on the desktop with capture the screen itself.
fn back(p: vec2f, r: f32, screen: bool) -> vec3f {
    if (!screen) {
        return blurred(p, r);
    }
    if (r < 0.5) {
        return desk(p);
    }
    var acc = vec3f(0.0);
    for (var i = 0; i < 20; i++) {
        let fi = f32(i);
        let a = fi * 2.39996;
        acc += desk(p + vec2f(cos(a), sin(a)) * r * sqrt((fi + 0.5) / 20.0));
    }
    return acc / 20.0;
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
        if (u.info[i].y != f32(layer) || kind < 0.5 || kind > 4.5) {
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
    // The first layer of glass bends the live screen behind the window; the second reads the first.
    let screen = desktop && u.cap.z > 0.5 && v.layer == 0u;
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
        col = back(p + shift, u.blur, screen);
    }
    if (curve > 0.0 && st < 0.5) {
        col = vec3f(back(p + shift * (1.0 + u.disp), u.blur, screen).r, col.g, back(p + shift * (1.0 - u.disp), u.blur, screen).b);
    }
    // Smoked glass, so white text stays readable over a bright window behind.
    if (screen) {
        // The page card is darker still: it carries the page's text and buttons.
        let smoke = select(clamp(0.30 + 0.50 * luma(col), 0.30, 0.80), clamp(0.60 + 0.30 * luma(col), 0.60, 0.88), on_card(p));
        col = mix(col, vec3f(0.04, 0.04, 0.06), smoke);
    }
    // Liquid glass: clear refractive glass with subtle cool tint, chromatic bevel, and bright rim.
    var rim = 0.0;
    if (st < 0.5) {
        // Keep the refracted scene crisp (light tint only) so edge bending and dispersion pop.
        col = mix(col, vec3f(0.76, 0.80, 0.88), 0.09) * 0.94 + 0.02;
        let inner = v.layer == 1u;
        let vert = n.y * n.y;
        let top = select(0.75, 1.0, n.y < 0.0);
        rim = smoothstep(2.6 * u.k, 0.0, depth) * (0.28 + 0.72 * vert) * top * select(1.0, 0.6, inner);
        // Subtle refractive caustic glow along the curved bevel band.
        let caustic = curve * (1.0 - curve) * 4.0 * 0.14;
        col += rim * 0.95 + caustic + smoothstep(14.0 * u.k, 0.0, depth) * max(-n.y, 0.0) * 0.08;
        if (inner) {
            col *= 0.76;
        }
    }
    // Expressive is flat Material: no white haze and no lit rim.
    if (st > 0.5 && st < 3.5) {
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
    var a = clamp(0.5 - d, 0.0, 1.0);
    // On the desktop the glass capsules stay light and see-through while the specular rim stays bright.
    if (screen) {
        // It holds the screen behind it already: nearly solid.
        a *= 0.94;
    } else if (desktop && st < 0.5) {
        a *= mix(select(0.45, 0.55, v.layer == 1u), 1.0, clamp(rim, 0.0, 1.0));
    }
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
