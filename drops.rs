//! Rain over the window: drops fall from above, splash on the capsules, covers and buttons, stay on
//! them as beads that merge, run off and drip to whatever is below, and get wiped by the pointer.
//! All on the processor (a few hundred things at most); `glass.wgsl` draws one quad for each.

/// The most of each at once; together they size the buffer the drops are drawn from.
const MAX_FAR: usize = 520;
const MAX_PANE: usize = 1000;
pub const MAX_BEADS: usize = 350;
pub const MAX_FALLING: usize = 150;
pub const MAX_SPRAY: usize = 200;
pub const MAX_INSTANCES: usize = MAX_BEADS + MAX_FALLING + MAX_SPRAY + MAX_FAR + MAX_PANE;

/// Water resting on something, in window pixels; `v` is how fast it runs down.
#[derive(Clone, Copy, Debug)]
pub struct Bead {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub v: f32,
    /// Sitting on top of something: drawn with a flat underside.
    pub top: bool,
}

/// A droplet on the window's own glass: it appears where the rain hits, and dries (`life` seconds left).
#[derive(Clone, Copy, Debug)]
pub struct Speck {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub life: f32,
}

/// Water in the air: a falling drop, or a dot thrown up by a splash (`life` seconds left).
#[derive(Clone, Copy, Debug)]
pub struct Flying {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub r: f32,
    pub life: f32,
}

/// Something the water lands on: x, y, width, height, and the corner radius.
pub type Shape = ([f32; 4], f32);

#[derive(Default)]
pub struct Drops {
    pub beads: Vec<Bead>,
    pub falling: Vec<Flying>,
    pub spray: Vec<Flying>,
    /// Rain further off: only seen, it lands on nothing.
    pub far: Vec<Flying>,
    pub pane: Vec<Speck>,
    /// Where a click landed, for the next update.
    pub splash: Option<[f32; 2]>,
    rng: u64,
    owed: f32,
}

impl Drops {
    /// Whether any water is on screen or on its way.
    pub fn wet(&self) -> bool {
        !(self.beads.is_empty() && self.falling.is_empty() && self.spray.is_empty() && self.far.is_empty() && self.pane.is_empty())
    }

    /// Moves everything `dt` seconds on, with `rate` new drops a second from above.
    pub fn update(&mut self, dt: f32, rate: f32, size: [f32; 2], k: f32, shapes: &[Shape], mouse: [f32; 2]) {
        // A paused window comes back with a long frame: the water must not jump.
        let dt = dt.clamp(0.0, 0.05);
        if self.rng == 0 {
            self.rng = 0x9E37_79B9_7F4A_7C15;
        }
        if let Some([x, y]) = self.splash.take() {
            self.beads.retain(|b| (b.x - x).hypot(b.y - y) > 60.0 * k);
            self.pane.retain(|p| (p.x - x).hypot(p.y - y) > 60.0 * k);
            self.throw(x, y, [0.0, -1.0], 12, k);
        }

        // Far rain: it only passes.
        self.far.retain_mut(|f| {
            f.x += f.vx * dt;
            f.y += f.vy * dt;
            f.y < size[1] + 40.0 * k
        });

        // Droplets on the glass: they dry; the big ones creep down and leave small ones behind.
        let mut trail = Vec::new();
        let rng = &mut self.rng;
        self.pane.retain_mut(|p| {
            p.life -= dt;
            if p.r > 3.4 * k {
                let v = (p.r - 3.4 * k) * 60.0;
                p.y += v * dt;
                p.x += (next(rng) - 0.5) * v * dt * 0.7;
                if next(rng) < dt * v / (9.0 * k) {
                    let r = k * (0.9 + 0.6 * next(rng));
                    trail.push(Speck { x: p.x, y: p.y - p.r - r, r, life: 1.0 + 2.0 * next(rng) });
                    p.r -= 0.12 * r;
                }
            }
            (p.x - mouse[0]).hypot(p.y - mouse[1]) > 30.0 * k && p.life > 0.0 && p.y - p.r < size[1]
        });
        self.pane.extend(trail);
        self.pane.truncate(MAX_PANE);

        // Spray: flies and dies.
        self.spray.retain_mut(|s| {
            s.vy += 900.0 * k * dt;
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.life -= dt;
            s.life > 0.0
        });

        // Falling drops: each is followed along its way, so a fast one can't pass through a thin thing.
        let pointer: Shape = ([mouse[0] - 24.0 * k, mouse[1] - 24.0 * k, 48.0 * k, 48.0 * k], 24.0 * k);
        let mut free: Vec<Shape> = Vec::new();
        let mut i = 0;
        while i < self.falling.len() {
            let mut f = self.falling[i];
            // The air holds it back: any faster and it would jump further between frames than it is long.
            if f.vy < 720.0 * k {
                f.vy += 900.0 * k * dt;
            }
            let steps = ((f.vx.hypot(f.vy) * dt) / (f.r * 2.0)).ceil().max(1.0);
            let step = dt / steps;
            // What it starts inside (just dripped off it) doesn't stop it.
            free.clear();
            free.extend(shapes.iter().chain([&pointer]).copied().filter(|&s| distance([f.x, f.y], s).0 >= f.r));
            let mut landed = None;
            for _ in 0..steps as usize {
                f.x += f.vx * step;
                f.y += f.vy * step;
                if let Some(&s) = free.iter().find(|&&s| distance([f.x, f.y], s).0 < f.r) {
                    landed = Some(s);
                    break;
                }
            }
            if let Some(s) = landed {
                let (d, n) = distance([f.x, f.y], s);
                let at = [f.x + n[0] * (f.r - d), f.y + n[1] * (f.r - d)];
                let count = 2 + (next(&mut self.rng) * 3.0) as usize;
                self.throw(at[0], at[1], n, count, k);
                // The water stays, unless it hit the pointer.
                if s != pointer && self.beads.len() < MAX_BEADS {
                    let r = k * (1.8 + 1.4 * next(&mut self.rng));
                    let (d, n) = distance(at, s);
                    self.beads.push(Bead { x: at[0] + n[0] * (r * 0.7 - d), y: at[1] + n[1] * (r * 0.7 - d), r, v: 0.0, top: n[1] < -0.5 });
                }
                self.falling.swap_remove(i);
            } else if f.y > size[1] {
                self.throw(f.x, size[1], [0.0, -1.0], 2, k);
                self.falling.swap_remove(i);
            } else {
                self.falling[i] = f;
                i += 1;
            }
        }

        // New rain, from above the window.
        self.owed = (self.owed + rate * dt).min(16.0);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            let x = (next(&mut self.rng) * 1.1 - 0.05) * size[0];
            let vy = k * (550.0 + 170.0 * next(&mut self.rng));
            let r = k * (1.7 + 0.5 * next(&mut self.rng));
            if self.falling.len() < MAX_FALLING {
                self.falling.push(Flying { x, y: -30.0 * k, vx: 50.0 * k, vy, r, life: 0.0 });
            }
            // For each drop that lands: a few further off (smaller is farther, so slower), and two
            // droplets on the glass.
            for _ in 0..3 {
                if self.far.len() < MAX_FAR {
                    let near = next(&mut self.rng);
                    let x = (next(&mut self.rng) * 1.1 - 0.05) * size[0];
                    let y = -(30.0 + 300.0 * next(&mut self.rng)) * k;
                    let vy = k * (320.0 + 260.0 * near);
                    self.far.push(Flying { x, y, vx: vy * 0.06, vy, r: k * (0.9 + 0.5 * near), life: 0.0 });
                }
            }
            for _ in 0..2 {
                if self.pane.len() < MAX_PANE {
                    let (x, y) = (next(&mut self.rng) * size[0], next(&mut self.rng) * size[1]);
                    let big = next(&mut self.rng);
                    let r = k * (1.6 + 2.4 * big * big);
                    self.pane.push(Speck { x, y, r, life: 4.0 + 6.0 * next(&mut self.rng) });
                }
            }
        }

        // Beads: each stays on what it landed on, or falls.
        let mut i = 0;
        while i < self.beads.len() {
            let mut b = self.beads[i];
            b.r -= 0.25 * k * dt;
            b.top = false;
            // The pointer wipes.
            let (dx, dy) = (b.x - mouse[0], b.y - mouse[1]);
            let (far, reach) = (dx.hypot(dy), 30.0 * k + b.r);
            if far < reach {
                let (nx, ny) = if far > 0.001 { (dx / far, dy / far) } else { (0.0, 1.0) };
                (b.x, b.y) = (mouse[0] + nx * reach, mouse[1] + ny * reach);
            }
            let under = shapes.iter().map(|&s| (s, distance([b.x, b.y], s))).filter(|(_, (d, _))| *d < b.r + 1.5 * k).min_by(|a, b| a.1.0.total_cmp(&b.1.0));
            let mut falls = under.is_none();
            if let Some((s, (d, n))) = under {
                // Held against the surface.
                let min = b.r * 0.7;
                b.x += n[0] * (min - d);
                b.y += n[1] * (min - d);
                if n[1] < -0.5 {
                    // On top: the bigger ones drain off the nearer end.
                    b.v = 0.0;
                    b.top = true;
                    if b.r > 3.2 * k {
                        let side = if b.x < s.0[0] + s.0[2] / 2.0 { -1.0 } else { 1.0 };
                        b.x += side * 14.0 * b.r * dt;
                    }
                } else if n[1] <= 0.6 {
                    // Down the side.
                    b.v += (30.0 * b.r - b.v) * (dt * 6.0).min(1.0);
                    b.y += b.v * dt;
                } else {
                    // Underneath: a small one hangs, a heavy one drops.
                    b.v = 0.0;
                    falls = b.r > 2.0 * k;
                }
            }
            if b.r < 0.8 * k || b.y - b.r > size[1] {
                self.beads.swap_remove(i);
            } else if falls {
                if self.falling.len() < MAX_FALLING {
                    self.falling.push(Flying { x: b.x, y: b.y, vx: 0.0, vy: b.v.max(60.0 * k), r: (b.r * 0.7).max(1.7 * k), life: 0.0 });
                }
                self.beads.swap_remove(i);
            } else {
                self.beads[i] = b;
                i += 1;
            }
        }

        // Beads that touch become one (the bigger takes the other's water).
        // shortcut: every pair is checked, fine for MAX_BEADS; a grid if that cap ever grows.
        let mut i = 0;
        while i < self.beads.len() {
            let mut j = i + 1;
            while j < self.beads.len() {
                let (a, b) = (self.beads[i], self.beads[j]);
                if (a.x - b.x).hypot(a.y - b.y) < (a.r + b.r) * 0.8 {
                    let (wa, wb) = (a.r * a.r, b.r * b.r);
                    let big = if a.r >= b.r { a } else { b };
                    let t = wb / (wa + wb);
                    self.beads[i] = Bead { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, r: (wa + wb).sqrt().min(5.0 * k), v: big.v, top: big.top };
                    self.beads.swap_remove(j);
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
    }

    /// Dots thrown up from a hit at x, y off a surface facing `n`.
    fn throw(&mut self, x: f32, y: f32, n: [f32; 2], count: usize, k: f32) {
        for _ in 0..count {
            if self.spray.len() >= MAX_SPRAY {
                return;
            }
            let vx = k * ((next(&mut self.rng) - 0.5) * 260.0 + n[0] * 60.0);
            let vy = -k * (60.0 + 180.0 * next(&mut self.rng));
            let r = k * (0.7 + 0.7 * next(&mut self.rng));
            let life = 0.2 + 0.25 * next(&mut self.rng);
            self.spray.push(Flying { x, y, vx, vy, r, life });
        }
    }

    /// What to draw, back to front: x, y, radius, and the shape: below 0 a drop sitting on top of
    /// something, else a drop that many times longer than wide.
    pub fn instances(&self, k: f32) -> Vec<[f32; 4]> {
        // In the air it is still a drop: speed draws it out a little, its tip staying where the drop
        // is, so it enters nothing before it lands.
        let air = |f: &Flying| {
            let (r, long) = (f.r.min(2.2 * k), (1.0 + f.vy.max(0.0) / k / 350.0).min(3.0));
            [f.x, f.y - r * (long - 1.0), r, long]
        };
        let far = self.far.iter().map(air);
        // A droplet shrinks away in its last second.
        let pane = self.pane.iter().map(|p| [p.x, p.y, p.r * p.life.min(1.0), 1.0]);
        let beads = self.beads.iter().map(|b| [b.x, b.y, b.r, if b.top { -1.0 } else { 1.0 + (b.v / (500.0 * k)).min(0.5) }]);
        let spray = self.spray.iter().map(|s| [s.x, s.y, s.r, 1.0]);
        let falling = self.falling.iter().map(air);
        far.chain(pane).chain(beads).chain(spray).chain(falling).take(MAX_INSTANCES).collect()
    }
}

/// How far a point is outside a rounded rectangle (below 0: inside), and the way out.
fn distance(p: [f32; 2], (r, radius): Shape) -> (f32, [f32; 2]) {
    let (dx, dy) = (p[0] - r[0] - r[2] / 2.0, p[1] - r[1] - r[3] / 2.0);
    let (qx, qy) = (dx.abs() - r[2] / 2.0 + radius, dy.abs() - r[3] / 2.0 + radius);
    let out = qx.max(0.0).hypot(qy.max(0.0));
    let d = out + qx.max(qy).min(0.0) - radius;
    let n = if out > 0.001 {
        [qx.max(0.0) / out * dx.signum(), qy.max(0.0) / out * dy.signum()]
    } else if qx > qy {
        [dx.signum(), 0.0]
    } else {
        [0.0, dy.signum()]
    };
    (d, n)
}

/// A number from 0 up to (not including) 1.
fn next(rng: &mut u64) -> f32 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    (*rng >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;
    const SIZE: [f32; 2] = [1000.0, 800.0];
    const AWAY: [f32; 2] = [-1000.0, -1000.0];
    const CAPSULE: Shape = ([300.0, 400.0, 400.0, 60.0], 30.0);
    const LEDGE: Shape = ([0.0, 130.0, 400.0, 4.0], 2.0);

    fn bead(x: f32, y: f32, r: f32) -> Bead {
        Bead { x, y, r, v: 0.0, top: false }
    }

    fn with(beads: &[Bead]) -> Drops {
        Drops { beads: beads.to_vec(), ..Default::default() }
    }

    fn run(d: &mut Drops, frames: usize, shapes: &[Shape]) {
        for _ in 0..frames {
            d.update(DT, 0.0, SIZE, 1.0, shapes, AWAY);
        }
    }

    #[test]
    fn drops_start_above_the_window_at_the_chosen_rate() {
        let mut d = Drops::default();
        d.update(0.05, 200.0, SIZE, 1.0, &[], AWAY);
        assert_eq!(d.falling.len(), 10);
        assert!(d.falling.iter().all(|f| f.y < 0.0 && f.vy > 500.0), "{:?}", d.falling[0]);
    }

    #[test]
    fn a_fast_drop_lands_on_a_thin_ledge_and_splashes() {
        let mut d = Drops { falling: vec![Flying { x: 200.0, y: 90.0, vx: 0.0, vy: 1200.0, r: 1.5, life: 9.0 }], ..Default::default() };
        d.update(0.05, 0.0, SIZE, 1.0, &[LEDGE], AWAY); // 60 px in one frame, through a 4 px line
        assert!(d.falling.is_empty(), "it went through: {:?}", d.falling);
        assert!(d.beads.len() == 1 && d.beads[0].y < 130.0, "{:?}", d.beads);
        assert!(!d.spray.is_empty() && d.spray.iter().all(|s| s.vy < 0.0), "{:?}", d.spray);
        run(&mut d, 60, &[LEDGE]);
        assert!(d.spray.is_empty(), "spray never died");
    }

    #[test]
    fn a_bead_with_nothing_under_it_falls() {
        let mut d = with(&[bead(100.0, 100.0, 3.0)]);
        run(&mut d, 1, &[]);
        assert!(d.beads.is_empty() && d.falling.len() == 1, "{:?} {:?}", d.beads, d.falling);
    }

    #[test]
    fn a_small_bead_stays_on_a_capsule_until_the_capsule_goes() {
        let mut d = with(&[bead(500.0, 398.0, 3.0)]);
        run(&mut d, 60, &[CAPSULE]);
        assert!(d.beads.len() == 1 && (d.beads[0].x - 500.0).abs() < 1.0 && d.beads[0].y < 400.0, "{:?}", d.beads);
        run(&mut d, 1, &[]);
        assert!(d.beads.is_empty() && d.falling.len() == 1, "it hangs in the air");
    }

    #[test]
    fn a_heavy_bead_runs_off_a_capsule_and_drips_from_it() {
        let mut d = with(&[bead(620.0, 394.0, 7.0)]);
        let mut dripped = false;
        for _ in 0..600 {
            run(&mut d, 1, &[CAPSULE]);
            assert!(d.beads.iter().all(|b| distance([b.x, b.y], CAPSULE).0 > 0.0), "inside: {:?}", d.beads);
            dripped |= d.falling.iter().any(|f| f.y > 430.0);
        }
        assert!(dripped && d.beads.is_empty(), "still there: {:?}", d.beads);
    }

    #[test]
    fn beads_that_touch_become_one_with_the_same_water() {
        let mut d = with(&[bead(100.0, 127.2, 4.0), bead(102.0, 127.9, 3.0)]);
        run(&mut d, 1, &[LEDGE]);
        assert_eq!(d.beads.len(), 1);
        assert!((d.beads[0].r - 5.0).abs() < 0.05, "r = {}", d.beads[0].r);
    }

    #[test]
    fn the_pointer_wipes_beads_away() {
        let mut d = with(&[bead(100.0, 127.9, 3.0)]);
        d.update(DT, 0.0, SIZE, 1.0, &[LEDGE], [105.0, 128.0]);
        assert!(d.beads.iter().all(|b| (b.x - 105.0).hypot(b.y - 128.0) >= 30.0), "{:?}", d.beads);
    }

    #[test]
    fn the_glass_gets_droplets_and_far_rain_and_they_go_when_it_stops() {
        let mut d = Drops::default();
        for _ in 0..180 {
            d.update(DT, 30.0, SIZE, 1.0, &[], AWAY);
        }
        assert!(d.pane.len() > 40 && d.far.len() > 40, "{} {}", d.pane.len(), d.far.len());
        run(&mut d, 900, &[]); // 15 seconds dry
        assert!(d.pane.is_empty() && d.far.is_empty(), "{} {}", d.pane.len(), d.far.len());
    }

    #[test]
    fn a_downpour_stays_within_what_is_drawn() {
        let mut d = Drops::default();
        for _ in 0..600 {
            d.update(DT, 2000.0, SIZE, 1.0, &[CAPSULE, LEDGE], AWAY);
            assert!(d.instances(1.0).len() <= MAX_INSTANCES);
        }
        assert!(!d.beads.is_empty() && d.falling.len() <= MAX_FALLING && d.spray.len() <= MAX_SPRAY);
    }

    /// `drops` drawn by the real shader over the picture `back` (`w` a multiple of 64, so the rows
    /// read back without padding). `None` on a machine with no graphics card.
    fn draw(w: u32, h: u32, k: f32, back: &[u8], drops: &[[f32; 4]]) -> Option<image::RgbaImage> {
        let (device, queue) = card()?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let under = crate::texture(&device, &queue, w, h, format, back);
        let dummy = crate::texture(&device, &queue, 1, 1, format, &[0; 4]);
        let views = std::array::from_fn(|_| dummy.clone());
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 336, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut u = [0.0f32; 84];
        (u[0], u[1], u[13]) = (w as f32, h as f32, k);
        queue.write_buffer(&uniforms, 0, bytemuck::cast_slice(&u));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let layout = crate::glass_layout(&device);
        let bind = crate::make_bind((&device, &layout, &uniforms, &sampler, &views, &dummy), &under);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()) });
        let pipeline = crate::bead_pipeline(&device, &pl, &shader, format);
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let target = device.create_texture(&wgpu::TextureDescriptor { label: None, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
        queue.write_texture(target.as_image_copy(), back, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) }, size);
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (MAX_INSTANCES * 16) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(drops));
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (w * h * 4) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let view = target.create_view(&Default::default());
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..6, 0..drops.len() as u32);
        }
        enc.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) } }, size);
        queue.submit([enc.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        Some(image::RgbaImage::from_raw(w, h, read.slice(..).get_mapped_range().unwrap().to_vec()).unwrap())
    }

    /// A drop resting on a capsule is a dome: round above, flat where it sits.
    #[test]
    fn a_resting_drop_is_flat_underneath_not_on_top() {
        let (w, h, r) = (128u32, 128u32, 30.0f32);
        let back = [40u8, 44, 52, 255].repeat((w * h) as usize);
        let Some(all) = draw(w, h, 1.0, &back, &[[64.0, 64.0, r, -1.0]]) else { return };
        let touched: Vec<u32> = (0..h).filter(|&y| all.get_pixel(64, y).0[..3].iter().zip([40u8, 44, 52]).any(|(a, b)| a.abs_diff(b) > 8)).collect();
        let (above, below) = (64.0 - touched[0] as f32, *touched.last().unwrap() as f32 - 64.0);
        assert!(above > below + 0.15 * r, "{above} px above its middle, {below} px below");
    }

    /// Speed draws a falling drop out a little, never into a line, and it stays long enough to cover
    /// what it moves between two frames (90 a second), or it would blink its way down.
    #[test]
    fn a_falling_drop_stays_a_drop_and_covers_its_own_way() {
        let mut d = Drops::default();
        for _ in 0..120 {
            d.update(DT, 100.0, [1000.0, 4000.0], 1.0, &[], AWAY); // tall: they reach their top speed
        }
        let drawn = d.instances(1.0);
        assert!(!d.falling.is_empty());
        for (f, &[_, y, r, long]) in d.falling.iter().zip(&drawn[drawn.len() - d.falling.len()..]) {
            assert!(long <= 3.0 && r <= 2.2, "a line, or a rod: {r} wide, {long} times as long");
            assert!(2.0 * r * long >= f.vy / 90.0, "moves {} a frame, {} long", f.vy / 90.0, 2.0 * r * long);
            assert!((y + r * long - (f.y + r)).abs() < 0.01, "its tip is not where the drop is");
        }
    }

    #[test]
    fn a_drip_that_just_let_go_is_still_round() {
        let one = |vy| Drops { falling: vec![Flying { x: 0.0, y: 0.0, vx: 0.0, vy, r: 6.0, life: 0.0 }], ..Default::default() }.instances(1.0)[0];
        assert!(one(60.0)[3] < 1.3, "a slow drip drawn {} times as long", one(60.0)[3]);
        // A heavy drip is no wider in the air than the rain, or it looks like a glass rod.
        assert!(one(900.0)[2] <= 2.2);
    }

    /// Real droplets are small and many: none on the window grows past a few pixels.
    #[test]
    fn resting_water_stays_in_many_small_drops() {
        let mut d = Drops::default();
        let (mut bead, mut pane) = (0.0f32, 0.0f32);
        for _ in 0..600 {
            d.update(DT, 200.0, SIZE, 1.0, &[CAPSULE, LEDGE], AWAY);
            bead = d.beads.iter().fold(bead, |m, b| m.max(b.r));
            pane = d.pane.iter().fold(pane, |m, p| m.max(p.r));
        }
        assert!(bead <= 5.0 && pane <= 4.0, "beads up to {bead}, droplets up to {pane}");
        assert!(d.pane.len() > 300, "only {} droplets", d.pane.len());
    }

    /// The amount slider still does something in its upper half.
    #[test]
    fn twice_the_rain_leaves_clearly_more_droplets() {
        let after = |rate| {
            let mut d = Drops::default();
            for _ in 0..900 {
                d.update(DT, rate, [1600.0, 1100.0], 1.25, &[], AWAY);
            }
            (d.pane.len(), d.far.len())
        };
        let (half, full) = (after(30.0), after(60.0));
        assert!(full.0 * 2 >= half.0 * 3 && full.1 * 2 >= half.1 * 3, "on the glass and far: {half:?} at half, {full:?} at full");
    }

    /// On a see-through window there is nothing behind a drop for it to show: it stays clear.
    #[test]
    fn a_drop_on_a_see_through_window_is_not_a_dark_disc() {
        let (w, h) = (64u32, 64u32);
        let back = vec![0u8; (w * h * 4) as usize];
        let Some(all) = draw(w, h, 1.0, &back, &[[32.0, 32.0, 3.0, 1.0]]) else { return };
        let middle = all.get_pixel(32, 32).0;
        assert!(middle[3] < 128, "its middle hides {} parts in 255 of what is behind", middle[3]);
    }

    /// A falling drop's tip is where the drop is: it must not reach into what it has not hit yet.
    #[test]
    fn a_falling_drop_is_drawn_no_lower_than_where_it_is() {
        let (w, h, at) = (128u32, 192u32, 120.0f32);
        let back = [40u8, 44, 52, 255].repeat((w * h) as usize);
        let drop = Drops { falling: vec![Flying { x: 64.0, y: at, vx: 0.0, vy: 720.0, r: 1.9, life: 0.0 }], ..Default::default() }.instances(1.0);
        let Some(all) = draw(w, h, 1.0, &back, &drop) else { return };
        let lowest = all.enumerate_pixels().filter(|(_, _, p)| p.0[..3].iter().zip([40u8, 44, 52]).any(|(a, b)| a.abs_diff(b) > 4)).map(|(_, y, _)| y).max().unwrap();
        assert!(lowest as f32 <= at + 3.5, "drawn down to {lowest}, the drop is at {at}");
    }

    /// A picture of the rain to look at, over a made-up window (a dark scene, a capsule, a cover):
    /// `RAIN_PREVIEW=out.png cargo test --release preview -- --ignored`
    #[test]
    #[ignore = "writes a picture for the eyes, checks nothing"]
    fn preview() {
        let Some(out) = std::env::var_os("RAIN_PREVIEW") else { return };
        const W: u32 = 1600; // a multiple of 64, so the rows read back without padding
        const H: u32 = 1088;
        let k = 1.25f32;
        let mut shapes: Vec<Shape> = vec![([450.0, 32.0, 700.0, 68.0], 34.0), ([312.0, 968.0, 976.0, 88.0], 44.0)];
        let cover: Shape = ([660.0, 210.0, 280.0, 280.0], 26.0);
        shapes.push(cover);
        shapes.extend((0..4).map(|i| ([330.0 + 244.0 * i as f32, 660.0, 208.0, 220.0], 22.0)));
        let mut back = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            for x in 0..W {
                let (fx, fy) = (x as f32 / W as f32, y as f32 / H as f32);
                let mut c = [20.0 + 40.0 * fx, 24.0 + 30.0 * (1.0 - fy), 34.0 + 55.0 * fy];
                let p = [x as f32, y as f32];
                if shapes.iter().any(|&s| distance(p, s).0 < 0.0) {
                    c = [c[0] + 34.0, c[1] + 36.0, c[2] + 40.0];
                }
                if distance(p, cover).0 < 0.0 {
                    // Stripes and a sun: something with detail to bend.
                    let stripe = if (x + y) / 22 % 2 == 0 { 1.0 } else { 0.55 };
                    let sun = (1.0 - (p[0] - 850.0).hypot(p[1] - 280.0) / 90.0).max(0.0);
                    c = [210.0 * stripe + 45.0 * sun, 90.0 * stripe + 140.0 * sun, 120.0 * stripe];
                }
                // Lines of "text" in the player and under the cards.
                let player = (996..1004).contains(&y) && (400..700).contains(&x) && x / 14 % 4 != 0 || (1020..1026).contains(&y) && (400..580).contains(&x) && x / 11 % 5 != 0;
                let names = (846..853).contains(&y) && (350..1250).contains(&x) && (x - 350) % 244 < 150 && x / 12 % 4 != 0;
                if player || names {
                    c = [235.0, 235.0, 240.0];
                }
                back.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
            }
        }
        let mut d = Drops::default();
        for _ in 0..600 {
            d.update(1.0 / 60.0, 30.0, [W as f32, H as f32], k, &shapes, [-999.0, -999.0]);
        }

        let all = draw(W, H, k, &back, &d.instances(k)).expect("a graphics card");
        all.save(&out).unwrap();
        // The top capsule's right end, four times the size.
        let close = image::imageops::crop_imm(&all, 640, 40, 256, 160).to_image();
        image::imageops::resize(&close, 1024, 640, image::imageops::FilterType::Nearest).save(std::path::Path::new(&out).with_extension("zoom.png")).unwrap();
        println!("{} beads, {} falling, {} spray, {} on the glass, {} far", d.beads.len(), d.falling.len(), d.spray.len(), d.pane.len(), d.far.len());
    }

    // ---- The shader, on the real card (skipped where the machine has none) ----

    fn card() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// The window's shader, and the drops' pipeline against the window's layout: a mistake in either
    /// only shows when a window opens otherwise.
    #[test]
    fn the_shader_and_the_drops_pipeline_are_valid() {
        let Some((device, _)) = card() else { return };
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layout = crate::glass_layout(&device);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()) });
        let _ = crate::bead_pipeline(&device, &pl, &shader, wgpu::TextureFormat::Bgra8UnormSrgb);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "{error:?}");
    }
}
