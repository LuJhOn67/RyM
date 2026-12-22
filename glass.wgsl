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

// Smooth song-color ambient glass background (pink, green, blue, etc. from the cover):
// blends vivid cover tint + soft opposing corner color pools with zero readable cover text,
// plus optional bass-reactive Liquid Aurora motion when `u.surface > 0.001`.
// The flags the window sends in `cap.w`: 1 = sRGB surface, 2 = song colour off, 4 = light background.
fn surface_is_srgb() -> bool {
    return (u32(u.cap.w + 0.5) & 1u) != 0u;
}

fn song_colour_off() -> bool {
    return (u32(u.cap.w + 0.5) & 2u) != 0u;
}

fn light_bg() -> bool {
    return (u32(u.cap.w + 0.5) & 4u) != 0u;
}

fn song_glow(uv: vec2f) -> vec3f {
    // Off: plain black, the cover's colour doesn't touch the background.
    if (song_colour_off()) {
        return vec3f(0.0);
    }
    let raw = unpack(u.tint);
    let tint = pow(raw, vec3f(2.2));
    // Sample four broad cover corners to get a rich secondary harmony colour with zero sharp detail.
    let c1 = textureSampleLevel(bgt, samp, vec2f(0.22, 0.25), 0.0).rgb;
    let c2 = textureSampleLevel(bgt, samp, vec2f(0.78, 0.75), 0.0).rgb;
    let secondary = mix(tint, (c1 + c2) * 0.5, 0.45);
    let phase = u.progress * 18.0;
    let g1 = exp(-distance(uv, vec2f(0.24 + 0.06 * sin(phase), 0.26 + 0.05 * cos(phase))) * 1.9);
    let g2 = exp(-distance(uv, vec2f(0.78 + 0.06 * cos(phase * 0.8), 0.72 + 0.05 * sin(phase * 0.9))) * 2.0);
    let g3 = exp(-distance(uv, vec2f(0.50, 0.14)) * 2.2);
    let base = vec3f(0.015, 0.015, 0.022) + tint * 0.18;
    return base + tint * (0.48 * g1 + 0.22 * g3) + secondary * (0.40 * g2);
}

fn atmosphere(p: vec2f) -> vec4f {
    if (light_bg()) {
        return vec4f(vec3f(0.97, 0.975, 0.985), 1.0);
    }
    let uv = p / u.screen;
    var c = song_glow(uv);
    let q = (uv - 0.5) * vec2f(1.0, 1.08);
    let edge = smoothstep(0.28, 0.92, length(q));
    c *= mix(1.0, 0.45, edge);
    // Liquid Aurora: smooth flowing cover-tinted light waves pulsing gently with bass (`u.surface`).
    if (u.surface > 0.001 && !song_colour_off()) {
        let bass = clamp(u.surface, 0.0, 1.5);
        let tint = pow(unpack(u.tint), vec3f(2.2));
        let phase = u.progress * 36.0;
        let w1 = exp(-distance(uv, vec2f(0.28 + 0.14 * sin(phase), 0.35 + 0.12 * cos(phase * 0.8))) * 2.4);
        let w2 = exp(-distance(uv, vec2f(0.72 + 0.12 * cos(phase * 0.7), 0.65 + 0.14 * sin(phase * 0.9))) * 2.4);
        let accent = max(tint, vec3f(0.18, 0.32, 0.55));
        let accent2 = vec3f(accent.b, accent.r * 0.85, accent.g * 0.95);
        c += (accent * w1 + accent2 * w2) * (0.24 + 0.28 * bass);
    }
    return vec4f(max(c, vec3f(0.0)), 1.0);
}

@fragment
fn fs_scene(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let desktop = u.style >= 9.5;
    let st = select(u.style, u.style - 10.0, desktop);
    if (desktop) {
        // RustyFiles-style dark smoked frosted glass over the live desktop/windows behind:
        // blurred & dark-tinted (68-84%) so the live screen shows softly through without ever
        // looking raw/invisible or washing out white text.
        if (u.cap.z > 0.5) {
            var acc = desk(p) * 2.0;
            var wsum = 2.0;
            let blur_rad = u.blur * 3.0 * u.k;
            if (blur_rad > 0.5) {
                for (var i = 0; i < 16; i++) {
                    let fi = f32(i);
                    let ang = fi * 2.39996;
                    let ring = sqrt((fi + 0.5) / 16.0);
                    let w = 1.0 - 0.35 * ring;
                    acc += desk(p + vec2f(cos(ang), sin(ang)) * blur_rad * ring) * w;
                    wsum += w;
                }
            }
            let d = acc / wsum;
            // Smoked desktop glass without song colour: balanced veil so desktop shows through
            // cleanly while white text stays readable over busy windows.
            let veil = clamp(0.36 + 0.28 * luma(d), 0.36, 0.64);
            return vec4f(mix(d, vec3f(0.02, 0.02, 0.03), veil), 1.0);
        }
        if (light_bg()) {
            return vec4f(vec3f(0.97, 0.975, 0.985), 1.0);
        }
        if (song_colour_off()) {
            return vec4f(0.0, 0.0, 0.0, 1.0);
        }
        let a = 0.68;
        let glow = mix(vec3f(0.02, 0.02, 0.03), song_glow(p / u.screen), 0.75);
        return vec4f(glow * a, a);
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
    return select(c, pow(c, vec3f(2.2)), surface_is_srgb());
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
        let a = select(0.28, 0.11, light_bg()) * exp(-max(ds, 0.0) / 18.0);
        return vec4f(0.0, 0.0, 0.0, a);
    }
    let depth = -d;
    let inner = v.layer == 1u;
    let band = select(u.band, min(u.band, 10.0 * u.k), inner);
    let bend = select(u.bend, min(u.bend, 2.5 * u.k), inner);
    let glass_blur = select(u.blur, min(u.blur, 3.0 * u.k), inner);
    // Outward normal from the distance field's slope; only the bevel and the rim use it.
    var n = vec2f(0.0);
    if (depth < max(band, 3.0)) {
        n = normalize(vec2f(sd(p + vec2f(1.0, 0.0), v.layer) - sd(p - vec2f(1.0, 0.0), v.layer),
                            sd(p + vec2f(0.0, 1.0), v.layer) - sd(p - vec2f(0.0, 1.0), v.layer)) + vec2f(1e-5));
    }
    // A quarter-circle bevel: 1 right at the rim, falling to 0 at the end of the curve.
    let t = clamp(depth / band, 0.0, 1.0);
    let curve = 1.0 - sqrt(max(1.0 - (1.0 - t) * (1.0 - t), 0.0));
    // Pull what's behind from further inside (against the outward normal).
    let shift = -n * curve * bend;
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
        col = back(p + shift, glass_blur, screen);
    }
    if (curve > 0.0 && st < 0.5 && !inner) {
        col = vec3f(back(p + shift * (1.0 + u.disp), glass_blur, screen).r, col.g, back(p + shift * (1.0 - u.disp), glass_blur, screen).b);
    }
    // Smoked glass, so white text stays readable over a bright window behind.
    if (screen) {
        let smoke = clamp(0.32 + 0.48 * luma(col), 0.32, 0.78);
        col = mix(col, vec3f(0.04, 0.04, 0.06), smoke);
    }
    // Liquid glass: clear refractive glass with subtle cool tint, chromatic bevel, and bright rim.
    var rim = 0.0;
    let light = light_bg() && !screen;
    if (st < 0.5) {
        if (light) {
            col = mix(col, vec3f(0.89, 0.90, 0.94), 0.45);
            let edge = smoothstep(2.2 * u.k, 0.0, depth);
            col -= edge * select(0.14, 0.10, inner);
            if (inner) {
                col = mix(col, vec3f(0.78, 0.80, 0.86), 0.50);
            }
        } else {
            // Keep the refracted scene crisp (light tint only) so edge bending and dispersion pop.
            col = mix(col, vec3f(0.76, 0.80, 0.88), 0.09) * 0.94 + 0.02;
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
    // Keep desktop glass capsules crisp and consistent whether live Reflections is on or off.
    if (screen) {
        a *= 0.94;
    } else if (desktop && st < 0.5 && !light) {
        col = mix(col, vec3f(0.09, 0.10, 0.13), 0.35);
        a *= select(0.88, 0.94, v.layer == 1u);
    }
    return vec4f(col * a, a);
}

// The context menu's blur, in two straight passes (across here, then down in `fs_menu`), so it is
// smooth: a Gaussian reaching 20 logical pixels each way. Its taps are 2 pixels apart from a texel
// corner, so linear filtering takes in every texel once (wider steps leave stripes).
fn menu_taps() -> i32 {
    return i32(round(10.0 * u.k));
}

fn menu_weight(i: i32) -> f32 {
    let sigma = 0.42 * f32(menu_taps());
    return exp(-f32(i * i) / (2.0 * sigma * sigma));
}

@fragment
fn fs_menu_blur(v: V) -> @location(0) vec4f {
    var acc = vec3f(0.0);
    var sum = 0.0;
    let n = menu_taps();
    for (var i = -n; i <= n; i++) {
        let w = menu_weight(i);
        acc += under(vec2f(floor(v.pos.x) + 2.0 * f32(i), v.pos.y)) * w;
        sum += w;
    }
    return vec4f(acc / sum, 1.0);
}

// The context menu: a thick pane of glass over everything else, the last thing drawn before its
// words. It blurs far more than the capsules and lets nothing through sharp, smoked dark (frosted
// white in Light Mode, where the words are dark). The pane is rect 7, its corners info[7].x;
// `under_t` here is what `fs_menu_blur` made.
@fragment
fn fs_menu(v: V) -> @location(0) vec4f {
    let p = v.pos.xy;
    let r = u.rect[7];
    let radius = u.info[7].x;
    let d = rounded(p, r, radius);
    // Outside: a soft shadow under the pane, gone about 100 px out.
    if (d > 0.5) {
        let below = rounded(p - vec2f(0.0, 8.0 * u.k), r, radius);
        return vec4f(0.0, 0.0, 0.0, select(0.45, 0.2, light_bg()) * exp(-max(below, 0.0) / (14.0 * u.k)));
    }
    let depth = -d;
    let n = normalize(vec2f(rounded(p + vec2f(1.0, 0.0), r, radius) - rounded(p - vec2f(1.0, 0.0), r, radius),
                            rounded(p + vec2f(0.0, 1.0), r, radius) - rounded(p - vec2f(0.0, 1.0), r, radius)) + vec2f(1e-5));
    // The capsules' quarter-circle bevel, narrow: only the rim bends what is behind.
    let band = 14.0 * u.k;
    let t = clamp(depth / band, 0.0, 1.0);
    let curve = 1.0 - sqrt(max(1.0 - (1.0 - t) * (1.0 - t), 0.0));
    let pulled = p - n * curve * u.bend;
    var acc = vec3f(0.0);
    var sum = 0.0;
    let taps = menu_taps();
    for (var i = -taps; i <= taps; i++) {
        let w = menu_weight(i);
        acc += under(vec2f(pulled.x, floor(pulled.y) + 2.0 * f32(i))) * w;
        sum += w;
    }
    var col = acc / sum;
    if (light_bg()) {
        col = mix(col, vec3f(0.86, 0.87, 0.91), 0.82);
        col -= smoothstep(1.8 * u.k, 0.0, depth) * 0.12;
    } else {
        // The brighter what's behind, the darker the smoke.
        col = mix(col, vec3f(0.012, 0.013, 0.019), mix(0.72, 0.9, luma(col)));
        // The rim catches the light, most along the top.
        col += smoothstep(1.8 * u.k, 0.0, depth) * (0.1 + 0.35 * max(-n.y, 0.0) + 0.1 * max(n.y, 0.0));
        col += smoothstep(band, 0.0, depth) * max(-n.y, 0.0) * 0.012;
    }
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

// ---- Drops you can see: one quad each, a little lens over what is under it ----

struct B {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,                     // -1 to 1 across the drop
    @location(1) @interpolate(flat) r: f32,
    @location(2) @interpolate(flat) long: f32,
};

// `drop`: centre x, y, radius (pixels), and how much longer than wide it is.
@vertex
fn vs_bead(@builtin(vertex_index) i: u32, @location(0) drop: vec4f) -> B {
    var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
                                  vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let local = corners[i] * 1.5;                  // room for the shadow
    // A negative `long` only says the drop rests on an edge; it must not mirror the quad.
    var p = drop.xy + local * vec2f(drop.z, drop.z * select(drop.w, 1.0, drop.w < 0.0));
    var out: B;
    out.pos = vec4f(p.x / u.screen.x * 2.0 - 1.0, 1.0 - p.y / u.screen.y * 2.0, 0.0, 1.0);
    out.local = local;
    out.r = drop.z;
    out.long = drop.w;
    return out;
}

@fragment
fn fs_bead(b: B) -> @location(0) vec4f {
    // Sitting on something: a wider dome with a flat underside. Running or falling: narrower at the top.
    let sits = b.long < 0.0;
    var q = b.local;
    if (sits) {
        q.x *= 0.82;
    } else {
        q.x *= 1.0 + max(-q.y, 0.0) * (b.long - 1.0) * 0.6;
    }
    let d = length(q);
    // The outline is about a pixel soft whatever the size, so a tiny drop stays crisp.
    let soft = clamp(0.75 / b.r, 0.03, 0.45);
    var edge = 1.0 - smoothstep(1.0 - soft, 1.0 + soft, d);
    // Its shadow, just below it; a drop in the air casts none.
    var shade = 0.34 * (1.0 - smoothstep(0.75, 1.35, length(q - vec2f(0.0, 0.3)))) * (1.0 - edge) * select(0.0, 1.0, b.long <= 1.6);
    if (sits) {
        let floor_ = 1.0 - smoothstep(0.68 - soft, 0.68 + soft, b.local.y);
        edge *= floor_;
        shade *= floor_;
    }
    // A drop is a lens: it shows what is behind it upside down, from well beyond its own size.
    let pulled = b.pos.xy - q * max(b.r * 2.4, 13.0 * u.k);
    let seen = textureSampleLevel(under_t, samp, pulled / vec2f(textureDimensions(under_t)), 0.0);
    // Its upper edge is dark, and the light gathers in its lower half.
    let tone = mix(0.75, 1.6, smoothstep(-0.7, 0.75, q.y));
    let rim = 1.0 - smoothstep(0.5, 1.0, d) * (0.55 - 0.3 * q.y);
    // The finer shine only shows where there is room for it.
    let big = smoothstep(1.5, 3.5, b.r / u.k);
    let glint = smoothstep(0.32, 0.05, length(q - vec2f(-0.3, -0.42))) * mix(0.35, 0.85, big);
    let crescent = smoothstep(0.35, 0.68, d) * (1.0 - smoothstep(0.75, 0.98, d)) * smoothstep(0.1, 0.75, q.y);
    // Clear in the middle, solid at its edge; with nothing behind it to show, clear all over.
    let a = edge * mix(mix(0.65, 0.9, big), 0.94, smoothstep(0.5, 1.0, d)) * mix(0.35, 1.0, seen.a);
    let rgb = (seen.rgb * tone * rim + vec3f(0.055)) * a + vec3f(glint + crescent * mix(0.2, 0.35, big)) * edge;
    return vec4f(rgb, a + shade);
}
