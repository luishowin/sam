//! The thinking orb: a small purple cube of crosses at the start of the bar,
//! before the caret, that shows what Sam is doing.
//!
//! A port of the cube shape, the crosses render and six states of Thinking
//! Orbs (<https://github.com/yogesharc/thinking-orbs>). The maths follows its
//! `orb-core.ts`, `shapes.ts` and `renders.ts`; the drawing is Cairo instead
//! of SVG. Its licence:
//!
//! MIT License
//!
//! Copyright (c) 2026 Yogesh
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

use std::cell::RefCell;
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, glib};

/// What the orb shows. Each maps to one Thinking Orbs state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbState {
    /// Nothing in flight: a slow turn.
    Idle,
    /// A model is loading: a ring of light runs down the cube.
    Working,
    /// The local model is writing an answer: a lit walk wanders the face.
    Reasoning,
    /// The router is choosing an action: a lens hops over the face.
    Searching,
    /// Sam waits for you (a confirmation): a comet circles the cube.
    Waiting,
    /// The microphone is open: the cube pulses like a recording light.
    Recording,
}

impl OrbState {
    const ALL: [OrbState; 6] = [
        OrbState::Idle,
        OrbState::Working,
        OrbState::Reasoning,
        OrbState::Searching,
        OrbState::Waiting,
        OrbState::Recording,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// One full turn, in ms.
    fn period(self) -> f64 {
        match self {
            OrbState::Idle | OrbState::Reasoning => 6500.0,
            OrbState::Working => 3000.0,
            OrbState::Searching | OrbState::Waiting | OrbState::Recording => 13000.0,
        }
    }

    /// Busy states run a little faster than designed; idle stays calm.
    fn speed(self) -> f64 {
        match self {
            OrbState::Idle => 0.85,
            _ => 1.4,
        }
    }
}

/// Width and height in logical px.
pub const SIZE: i32 = 30;
/// The bar's purple, oklch(0.628 0.225 300).
const INK: (f64, f64, f64) = (160.0 / 255.0, 92.0 / 255.0, 249.0 / 255.0);
/// Dots per px of size, before the cube rounds it to a grid.
const DENSITY: f64 = 0.55;
const DOT_SIZE: f64 = 1.6;
/// Degrees seen from above.
const TILT: f64 = 22.0;
/// The cube touches the unit sphere only at its corners, so it draws larger.
const CUBE_SCALE: f64 = 1.2;
/// Idle redraws at 20 fps: it turns slowly, and the panel can stay open.
const IDLE_FRAME_MS: f64 = 50.0;
/// Busy states are short; they run near the display's rate.
const BUSY_FRAME_MS: f64 = 16.0;

// Reasoning's walk: a hop every HOP ms to one of the REACH nearest dots, the
// last TAIL lit and fading; WALK dots kept.
const HOP: f64 = 220.0;
const TAIL: usize = 5;
const REACH: usize = 24;
const WALK: usize = 16;
// Searching's lens.
const LENS_MS: f64 = 1800.0;
const MOVE: f64 = 0.4;
const LENS: f64 = 0.6;
// Recording's pulse.
const REC: f64 = 1200.0;

fn ease(x: f64) -> f64 {
    (1.0 - (PI * x).cos()) / 2.0
}

fn hash(n: f64) -> f64 {
    let s = (n * 127.1).sin() * 43758.5453;
    s - s.floor()
}

fn dist2(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// A cube's surface on a grid: n steps along each edge, 6n² + 2 dots.
fn cube(count: usize) -> Vec<[f64; 3]> {
    let n = (((count.saturating_sub(2)) as f64 / 6.0).sqrt().round() as usize).max(1);
    let at = |i: usize| (2.0 * i as f64 / n as f64 - 1.0) / 3f64.sqrt();
    let mut out = Vec::new();
    for a in 0..=n {
        for b in 0..=n {
            for c in 0..=n {
                if a % n == 0 || b % n == 0 || c % n == 0 {
                    out.push([at(a), at(b), at(c)]);
                }
            }
        }
    }
    out
}

/// The k points nearest pts[i], nearest first.
fn nearest(pts: &[[f64; 3]], i: usize, k: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..pts.len()).filter(|&j| j != i).collect();
    order.sort_by(|&a, &b| dist2(&pts[i], &pts[a]).total_cmp(&dist2(&pts[i], &pts[b])));
    order.truncate(k);
    order
}

/// Searching's k-th spot, in view space, 15–45° off centre.
fn spot(k: f64) -> [f64; 3] {
    let phi = k * 2.45 + hash(k) * 1.5;
    let theta = (15.0 + 30.0 * hash(k + 0.5)).to_radians();
    [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()]
}

fn lens_at(t: f64) -> [f64; 3] {
    let k = (t / LENS_MS).floor();
    let u = t / LENS_MS - k;
    let e = if u < MOVE { ease(u / MOVE) } else { 1.0 };
    let (a, b) = (spot(k), spot(k + 1.0));
    let v = [0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * e);
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / n)
}

struct Clock {
    t: f64,
    last: Option<f64>,
}

struct Inner {
    state: OrbState,
    pts: Vec<[f64; 3]>,
    near: Vec<Vec<usize>>,
    clocks: Vec<Clock>,
    walk: Vec<usize>,
    hops: i64,
    /// The current state's time, in ms, as of the last tick.
    now: f64,
    still: bool,
}

impl Inner {
    fn new(size: f64) -> Inner {
        let count = ((size * 4.0 * DENSITY).round() as usize).max(8);
        let pts = cube(count);
        let near = (0..pts.len()).map(|i| nearest(&pts, i, REACH)).collect();
        Inner {
            state: OrbState::Idle,
            pts,
            near,
            clocks: OrbState::ALL.iter().map(|_| Clock { t: 0.0, last: None }).collect(),
            walk: Vec::new(),
            hops: 0,
            now: 0.0,
            still: false,
        }
    }

    /// Move the state's clock on to `wall` ms; a gap counts at most 100 ms,
    /// so a panel shown again carries on instead of jumping.
    fn tick(&mut self, wall: f64) -> f64 {
        let speed = self.state.speed();
        let clock = &mut self.clocks[self.state.index()];
        if let Some(last) = clock.last {
            if wall > last {
                clock.t += (wall - last).min(100.0) * speed;
            }
        }
        clock.last = Some(wall);
        self.now = clock.t;
        self.now
    }

    fn set_state(&mut self, state: OrbState) {
        if self.state == state {
            return;
        }
        // The state's clock resumes from where it was; its last wall time
        // is stale, so it starts counting again from the next frame.
        self.clocks[state.index()].last = None;
        if state == OrbState::Reasoning {
            self.walk.clear();
            self.hops = 0;
        }
        self.state = state;
    }

    fn paint(&mut self, cr: &cairo::Context, size: f64) {
        let t = if self.still { 0.0 } else { self.now };
        let state = self.state;
        let period = state.period();
        let yaw = t / period * TAU;
        let pitch = TILT.to_radians();
        let (sy, cy, st, ct) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
        let c = size / 2.0;
        let radius = c * 0.8 * CUBE_SCALE;
        let rs = (size / 64.0).powf(0.6) * 0.72 * DOT_SIZE;
        let pts = &self.pts;
        let facing = |k: usize| pts[k][1] * st + (-pts[k][0] * sy + pts[k][2] * cy) * ct;

        // Reasoning: the walk so far, and how lit each dot on its tail is.
        let mut lit = vec![0.0f64; pts.len()];
        if state == OrbState::Reasoning && pts.len() > 1 {
            let s = t / HOP;
            let n = s.floor() as i64;
            let f = s - s.floor();
            if self.walk.is_empty() {
                let first = (0..pts.len()).fold(0, |b, k| if facing(k) > facing(b) { k } else { b });
                self.walk.push(first);
            }
            self.hops = self.hops.max(n - WALK as i64);
            while self.hops < n {
                let from = *self.walk.last().expect("walk starts with a dot");
                let recent: Vec<usize> = self.walk.iter().rev().take(8).copied().collect();
                let mut best = None;
                let mut score = f64::NEG_INFINITY;
                for (j, &k) in self.near[from].iter().enumerate() {
                    let sc = facing(k) + 0.35 * hash((self.hops * 31 + j as i64) as f64);
                    if !recent.contains(&k) && sc > score {
                        score = sc;
                        best = Some(k);
                    }
                }
                self.walk.push(best.unwrap_or(self.near[from][0]));
                if self.walk.len() > WALK {
                    self.walk.remove(0);
                }
                self.hops += 1;
            }
            for j in (0..TAIL).rev() {
                let Some(&k) = self.walk.len().checked_sub(1 + j).and_then(|i| self.walk.get(i)) else {
                    continue;
                };
                let v = if j == 0 {
                    ease((f * 2.0).min(1.0))
                } else {
                    1.0 - (j as f64 - 1.0 + f) / TAIL as f64
                };
                lit[k] = lit[k].max(v);
            }
        }

        // Waiting: a comet's head laps every 2 s, spiralling pole to pole every 6 s.
        let head = t / 2000.0 * TAU + yaw;
        let ahead = TAU / 2000.0 + TAU / period;
        let head_lat = |tt: f64| 70f64.to_radians() * (1.0 - 2.0 * (tt.rem_euclid(6000.0) / 6000.0));
        let glow = (3.0 * (PI * (t.rem_euclid(6000.0) / 6000.0)).sin()).min(1.0);
        let lens = (state == OrbState::Searching).then(|| lens_at(t));
        let rec = (state == OrbState::Recording).then(|| (1.0 - 2.0 * (t.rem_euclid(REC) / REC)).abs());
        let ring_axis = {
            let (tip, roll) = (30f64.to_radians(), 10f64.to_radians());
            [-roll.sin() * tip.cos(), roll.cos() * tip.cos(), tip.sin()]
        };

        cr.set_line_cap(cairo::LineCap::Round);
        for (i, &[x, y, z]) in pts.iter().enumerate() {
            let z1 = -x * sy + z * cy;
            let mut vx = x * cy + z * sy;
            let mut vy = y * ct - z1 * st;
            let vz = y * st + z1 * ct;
            let d = (vz + 1.0) / 2.0;
            let mut r = (0.5 + 1.4 * d) * rs;
            // The back fades out rather than leaving a haze.
            let mut a = ((d - 0.3) / 0.7).max(0.0);

            if let Some(lens) = lens {
                let norm = (vx * vx + vy * vy + vz * vz).sqrt().max(1e-9);
                let ang = ((vx * lens[0] + vy * lens[1] + vz * lens[2]) / norm).min(1.0).acos();
                let w = if ang < LENS { (1.0 - (ang / LENS).powi(2)).powi(2) } else { 0.0 };
                a *= 1.0 - 0.55 * (1.0 - w);
                if size <= 24.0 {
                    r *= 1.0 + 0.5 * w;
                }
                if w > 0.0 {
                    vx *= 1.0 + 0.12 * w;
                    vy *= 1.0 + 0.12 * w;
                    vx += (vx - lens[0]) * 0.35 * w;
                    vy += (vy - lens[1]) * 0.35 * w;
                    r *= 1.0 + 0.9 * w;
                    a += (1.0 - a) * w;
                }
            }
            if state == OrbState::Working {
                // Every 1.7 s a ring of light runs down over 1.2 s; what it
                // has passed pulls in a little, then lets go.
                let u = t.rem_euclid(1700.0);
                let at = 1.3 - 2.6 * ease((u / 1200.0).min(1.0));
                let q = vx * ring_axis[0] + vy * ring_axis[1] + vz * ring_axis[2];
                let g = if u < 1200.0 { (-((q - at) / 0.2).powi(2)).exp() } else { 0.0 };
                r *= 1.0 + 0.6 * g;
                a += (1.0 - a) * g;
                let fade = if u < 1200.0 { 1.0 } else { 1.0 - (1.6 * ((u - 1200.0) / 800.0)).min(1.0) };
                let w = ((q - at) / 0.2).clamp(0.0, 1.0) * fade;
                vx *= 1.0 - 0.08 * w;
                vy *= 1.0 - 0.08 * w;
                r *= 1.0 - 0.15 * w;
            }
            if state == OrbState::Reasoning {
                a *= 0.5;
                let spark = lit[i];
                if spark > 0.0 {
                    r *= 1.0 + 0.8 * spark;
                    a += (1.0 - a) * spark;
                }
            }
            if state == OrbState::Waiting {
                let len = (x * x + y * y + z * z).sqrt().max(1e-9);
                let lat = (y / len).asin();
                let lon = z.atan2(x);
                let off = (lon - head).sin().atan2((lon - head).cos());
                let along = off * lat.cos();
                let width = if off * ahead > 0.0 { 0.12 } else { 1.0 };
                let g = (-((lat - head_lat(t + off / ahead)) / 0.28).powi(2)).exp()
                    * (-(along / width).powi(2)).exp();
                let w = glow * g.powf(0.6);
                a = a * 0.5 + (1.0 - a * 0.5) * w;
                r *= 1.0 + 1.1 * w;
            }
            if let Some(rec) = rec {
                vx *= 0.92 + 0.08 * rec;
                vy *= 0.92 + 0.08 * rec;
                a *= 0.3 + 0.7 * rec;
            }

            if a < 0.005 {
                continue;
            }
            let (px, py) = (c + vx * radius, c - vy * radius);
            let rr = r.max(0.45);
            let h = rr * 1.4;
            cr.set_source_rgba(INK.0, INK.1, INK.2, a.min(1.0));
            cr.set_line_width((rr * 0.7).max(0.5));
            cr.move_to(px - h, py);
            cr.line_to(px + h, py);
            cr.move_to(px, py - h);
            cr.line_to(px, py + h);
            let _ = cr.stroke();
        }
    }
}

/// The widget. Cheap to clone; every clone is the same orb.
#[derive(Clone)]
pub struct Orb {
    area: gtk::DrawingArea,
    inner: Rc<RefCell<Inner>>,
    timer: Rc<RefCell<Option<glib::SourceId>>>,
}

impl Orb {
    pub fn new() -> Orb {
        let area = gtk::DrawingArea::builder()
            .content_width(SIZE)
            .content_height(SIZE)
            .valign(gtk::Align::Center)
            .css_classes(["sam-orb"])
            .build();
        area.update_property(&[gtk::accessible::Property::Label("Sam is idle")]);
        let inner = Rc::new(RefCell::new(Inner::new(f64::from(SIZE))));
        inner.borrow_mut().still = !gtk::Settings::default()
            .is_some_and(|settings| settings.is_gtk_enable_animations());

        let drawn = inner.clone();
        area.set_draw_func(move |_, cr, width, height| {
            let size = f64::from(width.min(height));
            cr.translate(
                (f64::from(width) - size) / 2.0,
                (f64::from(height) - size) / 2.0,
            );
            drawn.borrow_mut().paint(cr, size);
        });

        let orb = Orb {
            area,
            inner,
            timer: Rc::new(RefCell::new(None)),
        };
        // A timer, not the frame clock: a tick callback keeps the clock at
        // the display's rate even when it skips frames. It runs only while
        // the panel is mapped, so a hidden panel costs nothing.
        let shown = orb.clone();
        orb.area.connect_map(move |_| shown.run());
        let hidden = orb.clone();
        orb.area.connect_unmap(move |_| hidden.stop());
        orb
    }

    fn stop(&self) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
    }

    /// (Re)start the timer at the current state's rate.
    fn run(&self) {
        self.stop();
        if self.inner.borrow().still || !self.area.is_mapped() {
            return;
        }
        let frame = if self.state() == OrbState::Idle {
            IDLE_FRAME_MS
        } else {
            BUSY_FRAME_MS
        };
        let inner = self.inner.clone();
        let area = self.area.downgrade();
        let id = glib::timeout_add_local(
            std::time::Duration::from_millis(frame as u64),
            move || {
                let Some(area) = area.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                inner.borrow_mut().tick(glib::monotonic_time() as f64 / 1000.0);
                area.queue_draw();
                glib::ControlFlow::Continue
            },
        );
        self.timer.replace(Some(id));
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn state(&self) -> OrbState {
        self.inner.borrow().state
    }

    pub fn set_state(&self, state: OrbState) {
        if self.state() == state {
            return;
        }
        self.inner.borrow_mut().set_state(state);
        self.run();
        let label = match state {
            OrbState::Idle => "Sam is idle",
            OrbState::Working => "Loading a local model",
            OrbState::Reasoning => "Thinking",
            OrbState::Searching => "Asking the local router",
            OrbState::Waiting => "Waiting for you",
            OrbState::Recording => "Listening",
        };
        self.area
            .update_property(&[gtk::accessible::Property::Label(label)]);
        self.area.queue_draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cube_is_its_surface_only() {
        let pts = cube(67);
        // n = 3: 4³ grid points less the 2³ inside.
        assert_eq!(pts.len(), 56);
        let corner = 1.0 / 3f64.sqrt();
        assert!(pts.iter().all(|p| p.iter().any(|v| (v.abs() - corner).abs() < 1e-9)));
        assert!(pts.iter().all(|p| p.iter().map(|v| v * v).sum::<f64>() <= 1.0 + 1e-9));
    }

    #[test]
    fn every_state_paints_and_keeps_its_own_clock() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, SIZE, SIZE).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        let mut inner = Inner::new(f64::from(SIZE));
        for (n, state) in OrbState::ALL.into_iter().enumerate() {
            inner.set_state(state);
            for frame in 0..40 {
                inner.tick(n as f64 * 10_000.0 + f64::from(frame) * 16.0);
                inner.paint(&cr, f64::from(SIZE));
            }
        }
        // Idle ran for 39 frames of 16 ms at its own speed before the others started.
        assert!((inner.clocks[0].t - 39.0 * 16.0 * OrbState::Idle.speed()).abs() < 1e-6);
        assert!(inner.walk.len() <= WALK);
    }

    /// `ORB_FRAMES=dir cargo test -p sam orb::tests::frames -- --ignored`
    /// writes a contact sheet per state, for looking at the motion.
    #[test]
    #[ignore]
    fn frames() {
        let dir = std::env::var("ORB_FRAMES").expect("set ORB_FRAMES to a directory");
        let scale: f64 = std::env::var("ORB_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(6.0);
        let cols = 8;
        for state in OrbState::ALL {
            let px = (f64::from(SIZE) * scale) as i32;
            let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, px * cols, px).unwrap();
            let cr = cairo::Context::new(&surface).unwrap();
            cr.set_source_rgb(0.0, 0.0, 0.0);
            cr.paint().unwrap();
            let mut inner = Inner::new(f64::from(SIZE));
            inner.set_state(state);
            for col in 0..cols {
                for step in 0..25 {
                    inner.tick(f64::from(col * 25 + step) * 16.0);
                }
                cr.save().unwrap();
                cr.translate(f64::from(col * px), 0.0);
                cr.scale(scale, scale);
                inner.paint(&cr, f64::from(SIZE));
                cr.restore().unwrap();
            }
            drop(cr);
            // A PPM: cairo here is built without PNG support. Black ground,
            // so the premultiplied colour is the colour.
            let (w, h, stride) = (surface.width(), surface.height(), surface.stride());
            let data = surface.data().unwrap();
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for row in 0..h {
                for col in 0..w {
                    let at = (row * stride + col * 4) as usize;
                    ppm.extend_from_slice(&[data[at + 2], data[at + 1], data[at]]);
                }
            }
            let path = format!("{dir}/orb-{state:?}.ppm").to_lowercase();
            std::fs::write(path, ppm).unwrap();
        }
    }
}
