//! RyM Expressive on the PC: a Material 3 color scheme from one color (the playing song's cover),
//! the same math as the phone's (`MaterialColors.kt`): each role is a "tone" of a palette, the
//! same hue and colorfulness at a set lightness (CIELAB L*), so text keeps its contrast whatever
//! the color is. Colors are 0xRRGGBB.

/// The roles RyM Expressive's PC layout uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Roles {
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary_container: u32,
    pub on_secondary_container: u32,
    pub tertiary_container: u32,
    pub on_tertiary_container: u32,
    pub surface: u32,
    pub on_surface: u32,
    pub on_surface_variant: u32,
    pub surface_container: u32,
    pub surface_container_high: u32,
    pub surface_container_highest: u32,
    pub outline_variant: u32,
}

/// One hue and colorfulness, any lightness.
struct Palette {
    hue: f64,
    chroma: f64,
}

impl Palette {
    fn tone(&self, tone: u32) -> u32 {
        match tone {
            0 => 0x000000,
            100.. => 0xffffff,
            t => lch(t as f64, self.chroma, self.hue),
        }
    }
}

/// The scheme from `seed` (the phone's "tonal spot" style), dark or light.
pub fn scheme(seed: u32, dark: bool) -> Roles {
    let (_, _, h) = to_lch(seed);
    let p = Palette { hue: h, chroma: 42.0 };
    let s = Palette { hue: h, chroma: 18.0 };
    let t = Palette { hue: h + 60.0, chroma: 28.0 };
    let n = Palette { hue: h, chroma: 5.0 };
    let nv = Palette { hue: h, chroma: 9.0 };
    if dark {
        Roles {
            primary: p.tone(80),
            on_primary: p.tone(20),
            primary_container: p.tone(30),
            on_primary_container: p.tone(90),
            secondary_container: s.tone(30),
            on_secondary_container: s.tone(90),
            tertiary_container: t.tone(30),
            on_tertiary_container: t.tone(90),
            surface: n.tone(6),
            on_surface: n.tone(90),
            on_surface_variant: nv.tone(80),
            surface_container: n.tone(12),
            surface_container_high: n.tone(17),
            surface_container_highest: n.tone(22),
            outline_variant: nv.tone(30),
        }
    } else {
        Roles {
            primary: p.tone(40),
            on_primary: 0xffffff,
            primary_container: p.tone(90),
            on_primary_container: p.tone(10),
            secondary_container: s.tone(90),
            on_secondary_container: s.tone(10),
            tertiary_container: t.tone(90),
            on_tertiary_container: t.tone(10),
            surface: n.tone(98),
            on_surface: n.tone(10),
            on_surface_variant: nv.tone(30),
            surface_container: n.tone(94),
            surface_container_high: n.tone(92),
            surface_container_highest: n.tone(90),
            outline_variant: nv.tone(80),
        }
    }
}

// ------------------------------------------------------------------ the color math (D65)

fn linear(c: u32) -> f64 {
    let v = c as f64 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn gamma(v: f64) -> f64 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

const XN: f64 = 0.95047;
const ZN: f64 = 1.08883;

fn f(t: f64) -> f64 {
    if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
}

fn f_inv(t: f64) -> f64 {
    if t * t * t > 216.0 / 24389.0 { t * t * t } else { (116.0 * t - 16.0) / (24389.0 / 27.0) }
}

/// L*, C*, h (degrees) of an sRGB color.
pub fn to_lch(rgb: u32) -> (f64, f64, f64) {
    let r = linear(rgb >> 16 & 255);
    let g = linear(rgb >> 8 & 255);
    let b = linear(rgb & 255);
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / XN;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / ZN;
    let l = 116.0 * f(y) - 16.0;
    let aa = 500.0 * (f(x) - f(y));
    let bb = 200.0 * (f(y) - f(z));
    let h = bb.atan2(aa).to_degrees();
    (l, aa.hypot(bb), if h < 0.0 { h + 360.0 } else { h })
}

/// The sRGB color at L*, C*, h, or None when sRGB can't show it.
fn lch_or_none(l: f64, c: f64, h: f64) -> Option<u32> {
    let hr = h.to_radians();
    let (aa, bb) = (c * hr.cos(), c * hr.sin());
    let fy = (l + 16.0) / 116.0;
    let x = XN * f_inv(fy + aa / 500.0);
    let y = f_inv(fy);
    let z = ZN * f_inv(fy - bb / 200.0);
    let r = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let g = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let b = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;
    let eps = 1e-4;
    if [r, g, b].iter().any(|v| *v < -eps || *v > 1.0 + eps) {
        return None;
    }
    let ch = |v: f64| (gamma(v.clamp(0.0, 1.0)) * 255.0).round().clamp(0.0, 255.0) as u32;
    Some(ch(r) << 16 | ch(g) << 8 | ch(b))
}

/// L*, C*, h as sRGB: the lightness and hue kept, the colorfulness lowered until it fits.
fn lch(l: f64, c: f64, h: f64) -> u32 {
    let hue = h.rem_euclid(360.0);
    if let Some(v) = lch_or_none(l, c, hue) {
        return v;
    }
    let (mut lo, mut hi) = (0.0, c);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if lch_or_none(l, mid, hue).is_some() { lo = mid } else { hi = mid }
    }
    lch_or_none(l, lo, hue).or_else(|| lch_or_none(l, 0.0, hue)).unwrap_or(0x808080)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        0.2126 * linear(rgb >> 16 & 255) + 0.7152 * linear(rgb >> 8 & 255) + 0.0722 * linear(rgb & 255)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_keeps_its_contrast_for_any_cover() {
        for seed in [0x6750a4, 0xff5533, 0x1ed760, 0x0061a4, 0xe6c35c, 0x202020] {
            for dark in [true, false] {
                let r = scheme(seed, dark);
                assert!(contrast(r.on_surface, r.surface) >= 7.0, "{seed:06x} {dark}");
                assert!(contrast(r.on_primary, r.primary) >= 4.5, "{seed:06x} {dark}");
                assert!(contrast(r.on_tertiary_container, r.tertiary_container) >= 4.5, "{seed:06x} {dark}");
            }
        }
    }

    #[test]
    fn the_seed_hue_is_kept() {
        let (_, _, h) = to_lch(scheme(0xff5533, true).primary);
        let (_, _, seed) = to_lch(0xff5533);
        assert!((h - seed).abs() < 8.0, "{h} vs {seed}");
    }
}
