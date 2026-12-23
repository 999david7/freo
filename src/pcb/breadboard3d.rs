//! 3D picture of a breadboard and its parts for the GL renderer: triangles as
//! pos(3) normal(3) colour(3) (colour channels above 2 glow, as lit LEDs do elsewhere),
//! translucent halos as pos(3) rgba(4), and pick targets for the parts and wires.
//!
//! World frame: Y up; the board's x runs along world X, its rows (top edge → bottom edge)
//! along world +Z, the board top is at Y = `HEIGHT`; the board is centred on the origin.

use super::breadboard::*;
use super::devices::{BoardKind, LedColor};
use crate::kernel::math::V3;
use std::collections::HashSet;

/// Board position → world point at height `y` above the table.
pub fn world(size: BoardSize, x: f64, z: f64, y: f64) -> V3 {
    V3::new(x - size.length() / 2.0, y, z - WIDTH / 2.0)
}

/// Centre of a hole on the board top.
pub fn hole_world(size: BoardSize, h: Hole) -> V3 {
    let (x, z) = hole_xy(size, h);
    world(size, x, z, HEIGHT)
}

pub struct SceneOpts<'a> {
    pub sol: Option<&'a Solution>,
    pub selected: Option<u64>,
    pub pressed: &'a HashSet<u64>,
    /// red and black probe of the test probe tool
    pub probes: [Option<Hole>; 2],
}

/// Something that can be clicked: a part or a wire.
#[derive(Clone, Debug)]
pub struct Target {
    pub id: u64,
    pub at: V3,
    pub radius: f64,
}

#[derive(Default)]
pub struct Scene {
    pub solid: Vec<f32>,
    pub glass: Vec<f32>,
    pub lo: V3,
    pub hi: V3,
    pub targets: Vec<Target>,
    /// where a lead part's body (battery, supply, meter) is drawn
    pub bodies: Vec<(u64, V3)>,
}

pub(super) type C = [f32; 3];

pub(super) const PLASTIC: C = [0.93, 0.93, 0.90];
pub(super) const HOLE: C = [0.05, 0.05, 0.06];
pub(super) const RIM: C = [0.78, 0.78, 0.76];
pub(super) const METAL: C = [0.78, 0.79, 0.80];
pub(super) const GOLD: C = [0.85, 0.68, 0.25];
pub(super) const BLACK: C = [0.08, 0.08, 0.09];
pub(super) const RED_LINE: C = [0.85, 0.12, 0.10];
pub(super) const BLUE_LINE: C = [0.12, 0.25, 0.80];

pub(super) struct M<'a> {
    pub(super) s: &'a mut Scene,
    pub(super) tint: Option<C>,
}

impl M<'_> {
    pub(super) fn col(&self, c: C) -> C {
        if c[0] >= 2.0 {
            return c;
        }
        match self.tint {
            Some(t) => [c[0] * 0.55 + t[0] * 0.45, c[1] * 0.55 + t[1] * 0.45, c[2] * 0.55 + t[2] * 0.45],
            None => c,
        }
    }
    pub(super) fn v(&mut self, p: V3, n: V3, c: C) {
        let c = self.col(c);
        self.s.solid.extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32, c[0], c[1], c[2]]);
    }
    pub(super) fn tri(&mut self, a: V3, b: V3, c: V3, col: C) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        self.v(a, n, col);
        self.v(b, n, col);
        self.v(c, n, col);
    }
    pub(super) fn quad(&mut self, a: V3, b: V3, c: V3, d: V3, col: C) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }
    /// Box from a centre and three half-axis vectors.
    pub(super) fn obox(&mut self, c: V3, u: V3, v: V3, w: V3, col: C) {
        let p = |a: f64, b: f64, d: f64| c + u * a + v * b + w * d;
        let f = [
            [p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)],
            [p(-1., 1., -1.), p(1., 1., -1.), p(1., -1., -1.), p(-1., -1., -1.)],
            [p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.)],
            [p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.), p(-1., 1., -1.)],
            [p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(1., -1., 1.)],
            [p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.), p(-1., -1., -1.)],
        ];
        for q in f {
            self.quad(q[0], q[1], q[2], q[3], col);
        }
    }
    pub(super) fn boxx(&mut self, lo: V3, hi: V3, col: C) {
        let c = (lo + hi) * 0.5;
        let h = (hi - lo) * 0.5;
        self.obox(c, V3::X * h.x, V3::Y * h.y, V3::Z * h.z, col);
    }
    /// Frustum from a to b with radii r0, r1 (smooth sides, flat caps).
    pub(super) fn cone(&mut self, a: V3, b: V3, r0: f64, r1: f64, col: C, sides: usize, caps: bool) {
        let ax = (b - a).normalize_or_zero();
        let (u, w) = basis(ax);
        let ring = |k: usize| {
            let t = k as f64 / sides as f64 * std::f64::consts::TAU;
            u * t.cos() + w * t.sin()
        };
        for k in 0..sides {
            let (d0, d1) = (ring(k), ring(k + 1));
            let (p0, p1, q0, q1) = (a + d0 * r0, a + d1 * r0, b + d0 * r1, b + d1 * r1);
            self.v(p0, d0, col);
            self.v(p1, d1, col);
            self.v(q1, d1, col);
            self.v(p0, d0, col);
            self.v(q1, d1, col);
            self.v(q0, d0, col);
            if caps {
                self.v(a, -ax, col);
                self.v(p1, -ax, col);
                self.v(p0, -ax, col);
                self.v(b, ax, col);
                self.v(q0, ax, col);
                self.v(q1, ax, col);
            }
        }
    }
    pub(super) fn cyl(&mut self, a: V3, b: V3, r: f64, col: C, sides: usize) {
        self.cone(a, b, r, r, col, sides, true);
    }
    /// Half sphere on top of `c` towards `up`.
    pub(super) fn dome(&mut self, c: V3, up: V3, r: f64, col: C) {
        let (u, w) = basis(up);
        let (n_lat, n_lon) = (6, 16);
        let pt = |i: usize, j: usize| {
            let lat = i as f64 / n_lat as f64 * std::f64::consts::FRAC_PI_2;
            let lon = j as f64 / n_lon as f64 * std::f64::consts::TAU;
            (u * lon.cos() + w * lon.sin()) * lat.cos() + up * lat.sin()
        };
        for i in 0..n_lat {
            for j in 0..n_lon {
                let (a, b, cc, d) = (pt(i, j), pt(i, j + 1), pt(i + 1, j + 1), pt(i + 1, j));
                self.v(c + a * r, a, col);
                self.v(c + b * r, b, col);
                self.v(c + cc * r, cc, col);
                self.v(c + a * r, a, col);
                self.v(c + cc * r, cc, col);
                self.v(c + d * r, d, col);
            }
        }
    }
    /// Round tube along a polyline.
    pub(super) fn tube(&mut self, pts: &[V3], r: f64, col: C, sides: usize) {
        if pts.len() < 2 {
            return;
        }
        let mut prev_u: Option<V3> = None;
        let mut rings: Vec<Vec<(V3, V3)>> = vec![];
        for (i, &p) in pts.iter().enumerate() {
            let t = if i == 0 { pts[1] - pts[0] } else if i == pts.len() - 1 { pts[i] - pts[i - 1] } else { pts[i + 1] - pts[i - 1] };
            let t = t.normalize_or_zero();
            // parallel transport keeps the tube from twisting
            let u = match prev_u {
                Some(pu) => (pu - t * pu.dot(t)).normalize_or_zero(),
                None => basis(t).0,
            };
            let u = if u.length() < 0.5 { basis(t).0 } else { u };
            let w = t.cross(u);
            prev_u = Some(u);
            rings.push(
                (0..=sides)
                    .map(|k| {
                        let a = k as f64 / sides as f64 * std::f64::consts::TAU;
                        let d = u * a.cos() + w * a.sin();
                        (p + d * r, d)
                    })
                    .collect(),
            );
        }
        for w in rings.windows(2) {
            for k in 0..sides {
                let (a, b, c, d) = (w[0][k], w[0][k + 1], w[1][k + 1], w[1][k]);
                self.v(a.0, a.1, col);
                self.v(b.0, b.1, col);
                self.v(c.0, c.1, col);
                self.v(a.0, a.1, col);
                self.v(c.0, c.1, col);
                self.v(d.0, d.1, col);
            }
        }
    }
    pub(super) fn glass_sphere(&mut self, c: V3, r: f64, rgba: [f32; 4]) {
        let (n_lat, n_lon) = (8, 16);
        let pt = |i: usize, j: usize| {
            let lat = -std::f64::consts::FRAC_PI_2 + i as f64 / n_lat as f64 * std::f64::consts::PI;
            let lon = j as f64 / n_lon as f64 * std::f64::consts::TAU;
            c + V3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()) * r
        };
        for i in 0..n_lat {
            for j in 0..n_lon {
                for p in [pt(i, j), pt(i, j + 1), pt(i + 1, j + 1), pt(i, j), pt(i + 1, j + 1), pt(i + 1, j)] {
                    self.s.glass.extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, rgba[0], rgba[1], rgba[2], rgba[3]]);
                }
            }
        }
    }
}

pub(super) fn basis(n: V3) -> (V3, V3) {
    let a = if n.y.abs() < 0.9 { V3::Y } else { V3::X };
    let u = n.cross(a).normalize_or_zero();
    (u, n.cross(u))
}

/// Resistor colour code (4 bands).
pub fn resistor_bands(ohms: f64) -> [C; 4] {
    const D: [C; 10] = [
        [0.05, 0.05, 0.05],
        [0.45, 0.25, 0.10],
        [0.85, 0.10, 0.08],
        [0.95, 0.50, 0.08],
        [0.95, 0.85, 0.10],
        [0.10, 0.60, 0.15],
        [0.12, 0.25, 0.85],
        [0.55, 0.20, 0.70],
        [0.50, 0.50, 0.50],
        [0.97, 0.97, 0.97],
    ];
    let mut e = ohms.max(0.1).log10().floor() as i32 - 1;
    let mut sig = (ohms / 10f64.powi(e)).round() as i32;
    if sig >= 100 {
        sig /= 10;
        e += 1;
    }
    let (a, b) = ((sig / 10).clamp(0, 9) as usize, (sig % 10).clamp(0, 9) as usize);
    let mult = if e < 0 { GOLD } else { D[(e as usize).min(9)] };
    [D[a], D[b], mult, GOLD]
}

fn led_color(c: LedColor) -> ([f32; 3], [f32; 3]) {
    c.rgb()
}

/// A wire from hole `a` to hole `b`: Dupont housings and an arched lead.
pub fn wire_path(size: BoardSize, a: Hole, b: Hole) -> Vec<V3> {
    let (pa, pb) = (hole_world(size, a), hole_world(size, b));
    let d = (pb - pa).length();
    let top = 7.0;
    let lift = (3.0 + d * 0.22).min(28.0);
    let (a1, b1) = (pa + V3::Y * top, pb + V3::Y * top);
    let n = 24;
    let mut pts = vec![];
    for k in 0..=n {
        let t = k as f64 / n as f64;
        // cubic Bézier: straight up out of the housings, then over
        let c1 = a1 + V3::Y * lift;
        let c2 = b1 + V3::Y * lift;
        let mt = 1.0 - t;
        pts.push(a1 * (mt * mt * mt) + c1 * (3.0 * mt * mt * t) + c2 * (3.0 * mt * t * t) + b1 * (t * t * t));
    }
    pts
}

/// Body centre and size (along x, height, along z) of a part with flying leads.
fn lead_body_dims(k: &PartKind) -> V3 {
    match k {
        PartKind::Battery9V => V3::new(48.5, 17.5, 26.5),
        PartKind::BatteryAA { cells } => V3::new(57.0, 15.0, 15.5 * *cells as f64),
        PartKind::LabSupply { .. } => V3::new(90.0, 45.0, 70.0),
        PartKind::Ext(e) => super::bb_draw::lead_body_dims(e),
        _ => V3::new(72.0, 16.0, 140.0),
    }
}

/// Where the bodies of parts with leads stand: next to the board, on the side of their pins.
pub fn lead_bodies(bb: &Breadboard) -> Vec<(u64, V3, V3)> {
    let mut out: Vec<(u64, V3, V3)> = vec![];
    let len = bb.size.length();
    for p in bb.parts.iter().filter(|p| p.kind.leads()) {
        let dims = lead_body_dims(&p.kind);
        let pts: Vec<V3> = p.pins.iter().map(|h| hole_world(bb.size, *h)).collect();
        let mx = pts.iter().map(|q| q.x).sum::<f64>() / pts.len().max(1) as f64;
        let mz = pts.iter().map(|q| q.z).sum::<f64>() / pts.len().max(1) as f64;
        let top = mz < 0.0;
        let multimeter = matches!(p.kind, PartKind::Multimeter { .. } | PartKind::Ext(super::bb_parts::ExtPart::Scope { .. }));
        let mut c = if multimeter {
            // to the right of the board
            V3::new(len / 2.0 + 25.0 + dims.x / 2.0, dims.y / 2.0, 0.0)
        } else {
            let z = WIDTH / 2.0 + 18.0 + dims.z / 2.0;
            V3::new(mx.clamp(-len / 2.0 + dims.x / 2.0 - 30.0, len / 2.0 - dims.x / 2.0 + 30.0), dims.y / 2.0, if top { -z } else { z })
        };
        // keep clear of bodies already placed
        for _ in 0..12 {
            let hit = out.iter().find(|(_, q, d)| (q.x - c.x).abs() < (d.x + dims.x) / 2.0 + 4.0 && (q.z - c.z).abs() < (d.z + dims.z) / 2.0 + 4.0);
            match hit {
                Some((_, q, d)) => {
                    if multimeter {
                        c.x = q.x + (d.x + dims.x) / 2.0 + 10.0;
                    } else {
                        c.z += if top { -1.0 } else { 1.0 } * ((d.z + dims.z) / 2.0 + 8.0 - (q.z - c.z).abs());
                    }
                }
                None => break,
            }
        }
        out.push((p.id, c, dims));
    }
    out
}

pub fn scene(bb: &Breadboard, o: &SceneOpts) -> Scene {
    let mut s = Scene::default();
    let size = bb.size;
    let len = size.length();
    {
        let mut m = M { s: &mut s, tint: None };
        // body with the centre channel
        let c = WIDTH / 2.0;
        let ch = 1.5;
        let floor = HEIGHT - 1.8;
        let w = |x: f64, z: f64, y: f64| world(size, x, z, y);
        m.boxx(w(0.0, 0.0, 0.0), w(len, WIDTH, floor), PLASTIC);
        m.boxx(w(0.0, 0.0, floor), w(len, c - ch, HEIGHT), PLASTIC);
        m.boxx(w(0.0, c + ch, floor), w(len, WIDTH, HEIGHT), PLASTIC);
        // shallow grooves between rails and terminal strips
        let gy = |r0: u8, r1: u8| (row_y(r0) + row_y(r1)) / 2.0;
        for z in [gy(1, 2), gy(11, 12)] {
            m.boxx(w(0.6, z - 0.35, HEIGHT - 0.0), w(len - 0.6, z + 0.35, HEIGHT + 0.004), [0.84, 0.84, 0.81]);
        }
        // printed rail lines
        let top = HEIGHT + 0.006;
        let (x0, x1) = (hole_xy(size, Hole::new(0, 1)).0 - 2.0, hole_xy(size, Hole::new(0, size.rail_holes())).0 + 2.0);
        for (row, side, col) in [(0u8, -1.0, RED_LINE), (1, 1.0, BLUE_LINE), (12, -1.0, BLUE_LINE), (13, 1.0, RED_LINE)] {
            let z = row_y(row) + side * 1.75;
            if bb.split_rails {
                let mid = (x0 + x1) / 2.0;
                m.boxx(w(x0, z - 0.25, HEIGHT), w(mid - 2.0, z + 0.25, top), col);
                m.boxx(w(mid + 2.0, z - 0.25, HEIGHT), w(x1, z + 0.25, top), col);
            } else {
                m.boxx(w(x0, z - 0.25, HEIGHT), w(x1, z + 0.25, top), col);
            }
        }
        // holes: a bevelled rim around a dark square opening
        let occupied: HashSet<Hole> = bb.occupied().keys().copied().collect();
        for h in bb.holes() {
            let p = hole_world(size, h);
            let r = 0.78;
            let k = 0.5;
            let y1 = HEIGHT + 0.008;
            let y2 = HEIGHT + 0.012;
            m.quad(V3::new(p.x - r, y1, p.z + r), V3::new(p.x + r, y1, p.z + r), V3::new(p.x + r, y1, p.z - r), V3::new(p.x - r, y1, p.z - r), RIM);
            let col = if occupied.contains(&h) { [0.25, 0.22, 0.18] } else { HOLE };
            m.quad(V3::new(p.x - k, y2, p.z + k), V3::new(p.x + k, y2, p.z + k), V3::new(p.x + k, y2, p.z - k), V3::new(p.x - k, y2, p.z - k), col);
        }
    }
    let bodies = lead_bodies(bb);
    let mut targets = vec![];
    for p in &bb.parts {
        let st = o.sol.and_then(|s| s.part(p.id));
        let tint = if o.selected == Some(p.id) { Some([1.0, 0.75, 0.15]) } else if st.is_some_and(|x| x.damaged) { Some([0.35, 0.08, 0.05]) } else { None };
        let mut m = M { s: &mut s, tint };
        let pts: Vec<V3> = p.pins.iter().map(|h| hole_world(size, *h)).collect();
        let at = match &p.kind {
            PartKind::Ext(e) => super::bb_draw::part(&mut m, bb, p, e, &pts, st, o.sol, &bodies),
            _ => part(&mut m, bb, p, &pts, st, o.pressed.contains(&p.id), &bodies),
        };
        targets.push(Target { id: p.id, at, radius: 4.0 });
    }
    for wre in &bb.wires {
        let mut m = M { s: &mut s, tint: if o.selected == Some(wre.id) { Some([1.0, 0.75, 0.15]) } else { None } };
        let col = wre.color.rgb();
        for h in [wre.a, wre.b] {
            let p = hole_world(size, h);
            m.cyl(p - V3::Y * 0.5, p + V3::Y * 0.6, 0.32, METAL, 6);
            m.obox(p + V3::Y * 4.1, V3::X * 1.25, V3::Y * 3.5, V3::Z * 1.25, BLACK);
            m.cyl(p + V3::Y * 7.6, p + V3::Y * 8.3, 0.85, col, 10);
        }
        let path = wire_path(size, wre.a, wre.b);
        let mid = path[path.len() / 2];
        let mut pts = vec![path[0] + V3::Y * 0.0];
        pts.extend(path.iter().copied());
        m.tube(&pts, 0.75, col, 8);
        targets.push(Target { id: wre.id, at: mid, radius: 3.0 });
    }
    // test probes
    for (k, h) in o.probes.iter().enumerate() {
        let Some(h) = h else { continue };
        let mut m = M { s: &mut s, tint: None };
        let p = hole_world(size, *h);
        let col = if k == 0 { [0.85, 0.08, 0.06] } else { BLACK };
        m.cone(p, p + V3::Y * 4.0, 0.15, 0.5, METAL, 8, true);
        m.cone(p + V3::Y * 4.0, p + V3::Y * 7.0, 1.0, 2.0, col, 12, true);
        m.cyl(p + V3::Y * 7.0, p + V3::Y * 30.0, 2.0, col, 12);
        m.tube(&[p + V3::Y * 30.0, p + V3::new(8.0, 45.0, 0.0), p + V3::new(30.0, 55.0, 0.0)], 1.0, col, 8);
    }
    let mut lo = world(size, -10.0, -10.0, 0.0);
    let mut hi = world(size, len + 10.0, WIDTH + 10.0, 30.0);
    for (_, c, d) in &bodies {
        lo = lo.min(*c - *d * 0.5);
        hi = hi.max(*c + *d * 0.5);
    }
    s.lo = lo;
    s.hi = hi;
    s.targets = targets;
    s.bodies = bodies.iter().map(|(id, c, _)| (*id, *c)).collect();
    s
}

/// Legs from the holes up to `y` and along to the body ends `e0`, `e1`.
pub(super) fn legs(m: &mut M, pts: &[V3], ends: &[V3]) {
    for (p, e) in pts.iter().zip(ends) {
        let up = V3::new(p.x, e.y, p.z);
        m.tube(&[*p - V3::Y * 1.5, up, *e], 0.25, METAL, 6);
    }
}

fn part(m: &mut M, bb: &Breadboard, p: &Part, pts: &[V3], st: Option<&PartState>, pressed: bool, bodies: &[(u64, V3, V3)]) -> V3 {
    let size = bb.size;
    let mid = pts.iter().fold(V3::ZERO, |a, b| a + *b) / pts.len().max(1) as f64;
    let along = if pts.len() >= 2 { V3::new(pts[1].x - pts[0].x, 0.0, pts[1].z - pts[0].z).normalize_or_zero() } else { V3::X };
    let along = if along.length() < 0.5 { V3::X } else { along };
    let side = V3::Y.cross(along);
    match &p.kind {
        PartKind::Resistor { ohms, .. } => {
            let h = HEIGHT + 3.0;
            let c = V3::new(mid.x, h, mid.z);
            let half = 3.15;
            let (e0, e1) = (c - along * half, c + along * half);
            legs(m, pts, &[e0 - along * 0.6, e1 + along * 0.6]);
            m.cone(e0 - along * 0.6, e0, 0.3, 1.25, [0.86, 0.75, 0.55], 14, false);
            m.cone(e1, e1 + along * 0.6, 1.25, 0.3, [0.86, 0.75, 0.55], 14, false);
            m.cyl(e0, e1, 1.2, [0.86, 0.75, 0.55], 16);
            let bands = resistor_bands(*ohms);
            for (k, t) in [0.12, 0.28, 0.44, 0.80].iter().enumerate() {
                let q = e0 + along * (2.0 * half * t);
                m.cyl(q - along * 0.35, q + along * 0.35, 1.24, bands[k], 16);
            }
            c
        }
        PartKind::Led { color } => {
            let (off, on) = led_color(*color);
            let glow = st.map_or(0.0, |s| s.glow);
            let col: C = if glow > 0.0 { std::array::from_fn(|k| 2.0 + off[k] + (on[k] - off[k]) * glow) } else { [off[0] * 0.9, off[1] * 0.9, off[2] * 0.9] };
            let base = V3::new(mid.x, HEIGHT + 4.0, mid.z);
            legs(m, pts, &[base - along * 1.27, base + along * 1.27]);
            m.cyl(base, base + V3::Y * 1.0, 2.9, col, 20);
            m.cyl(base + V3::Y * 1.0, base + V3::Y * 5.6, 2.5, col, 20);
            m.dome(base + V3::Y * 5.6, V3::Y, 2.5, col);
            if glow > 0.0 {
                m.glass_sphere(base + V3::Y * 5.0, 4.0 + 3.0 * glow as f64, [on[0], on[1], on[2], 0.12 + 0.18 * glow]);
            }
            base + V3::Y * 4.0
        }
        PartKind::Diode { model } => {
            let c = V3::new(mid.x, HEIGHT + 2.5, mid.z);
            let (half, r, body): (f64, f64, C) = match model {
                DiodeType::N4148 => (1.9, 0.9, [0.85, 0.35, 0.20]),
                DiodeType::N4007 => (2.6, 1.35, BLACK),
            };
            let (e0, e1) = (c - along * half, c + along * half);
            legs(m, pts, &[e0, e1]);
            m.cyl(e0, e1, r, body, 14);
            // cathode band at K (second pin)
            m.cyl(e1 - along * 0.9, e1 - along * 0.3, r * 1.02, if *model == DiodeType::N4148 { BLACK } else { [0.8, 0.8, 0.8] }, 14);
            c
        }
        PartKind::Capacitor { electrolytic, farads, .. } => {
            if *electrolytic {
                let r = if *farads > 220e-6 { 4.0 } else { 2.5 };
                let base = V3::new(mid.x, HEIGHT + 2.0, mid.z);
                legs(m, pts, &[base - along * 1.0, base + along * 1.0]);
                m.cyl(base, base + V3::Y * 11.0, r, [0.10, 0.12, 0.35], 24);
                m.cyl(base + V3::Y * 11.0, base + V3::Y * 11.05, r * 0.9, METAL, 24);
                // minus stripe on the − side
                let sdir = along;
                m.obox(base + V3::Y * 5.5 + sdir * (r - 0.05), side * 0.8, V3::Y * 5.4, sdir * 0.08, [0.75, 0.78, 0.82]);
                base + V3::Y * 6.0
            } else {
                let c = V3::new(mid.x, HEIGHT + 5.0, mid.z);
                legs(m, pts, &[c - along * 1.27 - V3::Y * 2.0, c + along * 1.27 - V3::Y * 2.0]);
                m.cone(c - side * 0.9, c + side * 0.9, 2.6, 2.6, [0.85, 0.55, 0.15], 20, true);
                c
            }
        }
        PartKind::Button => {
            let base = V3::new(mid.x, HEIGHT + 0.3, mid.z);
            for q in pts {
                m.tube(&[*q - V3::Y * 1.5, *q + V3::Y * 0.8], 0.35, METAL, 6);
            }
            m.boxx(base + V3::new(-3.0, 0.0, -3.0), base + V3::new(3.0, 3.4, 3.0), BLACK);
            m.boxx(base + V3::new(-3.0, 3.4, -3.0), base + V3::new(3.0, 3.6, 3.0), METAL);
            let travel = if pressed { 0.25 } else { 1.5 };
            m.cyl(base + V3::Y * 3.6, base + V3::Y * (3.6 + travel), 1.75, [0.12, 0.12, 0.14], 16);
            base + V3::Y * 4.0
        }
        PartKind::Switch { on } => {
            let base = V3::new(mid.x, HEIGHT + 0.5, mid.z);
            legs(m, pts, &[pts[0] + V3::Y * 2.0, pts[1] + V3::Y * 2.0, pts[2] + V3::Y * 2.0]);
            m.obox(base + V3::Y * 2.5, along * 4.3, V3::Y * 2.0, side * 2.2, [0.15, 0.15, 0.17]);
            let s = if *on { 1.0 } else { -1.0 };
            m.obox(base + V3::Y * 5.5 + along * (1.2 * s), along * 0.8, V3::Y * 1.5, side * 0.9, [0.92, 0.92, 0.92]);
            base + V3::Y * 3.0
        }
        PartKind::Potentiometer { pos, .. } => {
            let base = V3::new(mid.x, HEIGHT + 1.0, mid.z) + side * 1.5;
            legs(m, pts, &[pts[0] + V3::Y * 1.5, pts[1] + V3::Y * 1.5, pts[2] + V3::Y * 1.5]);
            m.obox(base + V3::Y * 2.5, along * 3.4, V3::Y * 2.5, side * 3.4, [0.15, 0.30, 0.75]);
            m.cyl(base + V3::Y * 5.0, base + V3::Y * 6.2, 2.4, [0.95, 0.95, 0.92], 20);
            let a = (pos * 270.0 - 135.0).to_radians();
            let d = along * a.sin() + side * a.cos();
            m.obox(base + V3::Y * 6.4, d * 2.2, V3::Y * 0.25, d.cross(V3::Y) * 0.35, [0.25, 0.25, 0.25]);
            base + V3::Y * 4.0
        }
        PartKind::Battery9V | PartKind::BatteryAA { .. } | PartKind::LabSupply { .. } | PartKind::Multimeter { .. } => {
            let (c, d) = bodies.iter().find(|b| b.0 == p.id).map(|b| (b.1, b.2)).unwrap_or((V3::new(0.0, 10.0, -60.0), V3::splat(20.0)));
            let toward = if c.z < 0.0 { 1.0 } else { -1.0 };
            let face = V3::new(c.x, c.y, c.z + toward * d.z / 2.0);
            let (red, black) = ([0.80, 0.08, 0.06], BLACK);
            let jacks: [V3; 2];
            match &p.kind {
                PartKind::Battery9V => {
                    m.boxx(c - d * 0.5, c + d * 0.5, [0.12, 0.12, 0.14]);
                    m.boxx(c - V3::new(d.x * 0.5 - 0.2, d.y * 0.5 - 0.2, -d.z * 0.5 + 6.0), c + V3::new(d.x * 0.5 - 0.2, d.y * 0.5 - 0.2, d.z * 0.5 + 0.05), [0.85, 0.55, 0.12]);
                    let end = V3::new(c.x + d.x / 2.0, c.y, c.z);
                    m.boxx(end + V3::new(0.0, -6.0, -9.0), end + V3::new(6.0, 6.0, 9.0), BLACK);
                    jacks = [end + V3::new(6.0, 2.0, -4.0), end + V3::new(6.0, -2.0, 4.0)];
                }
                PartKind::BatteryAA { cells } => {
                    m.boxx(c - d * 0.5, V3::new(c.x + d.x / 2.0, c.y - d.y / 2.0 + 2.0, c.z + d.z / 2.0), BLACK);
                    for k in 0..*cells as usize {
                        let z = c.z - d.z / 2.0 + 7.75 + k as f64 * 15.5;
                        let y = c.y - d.y / 2.0 + 9.0;
                        let col = if k % 2 == 0 { [0.10, 0.45, 0.20] } else { [0.12, 0.12, 0.13] };
                        m.cyl(V3::new(c.x - 25.0, y, z), V3::new(c.x + 24.0, y, z), 7.0, col, 18);
                        m.cyl(V3::new(c.x + 24.0, y, z), V3::new(c.x + 25.0, y, z), 2.6, METAL, 12);
                    }
                    jacks = [V3::new(c.x + d.x / 2.0, c.y, c.z - 3.0), V3::new(c.x + d.x / 2.0, c.y, c.z + 3.0)];
                }
                PartKind::LabSupply { on, .. } => {
                    m.boxx(c - d * 0.5, c + d * 0.5, [0.55, 0.57, 0.60]);
                    m.boxx(face + V3::new(-40.0, 4.0, -toward * 0.2), face + V3::new(10.0, 19.0, toward * 0.6), if *on { [0.05, 0.12, 0.06] } else { [0.05, 0.05, 0.05] });
                    for (k, col) in [red, black].iter().enumerate() {
                        let q = face + V3::new(22.0 + k as f64 * 14.0, -8.0, 0.0);
                        m.cyl(q, q + V3::Z * toward * 6.0, 3.2, *col, 16);
                    }
                    for k in 0..2 {
                        let q = face + V3::new(22.0 + k as f64 * 14.0, 10.0, 0.0);
                        m.cyl(q, q + V3::Z * toward * 7.0, 4.5, [0.12, 0.12, 0.12], 18);
                    }
                    jacks = [face + V3::new(22.0, -8.0, toward * 6.0), face + V3::new(36.0, -8.0, toward * 6.0)];
                }
                _ => {
                    // multimeter lying flat, display up
                    m.boxx(c - d * 0.5, c + d * 0.5, [0.95, 0.75, 0.10]);
                    m.boxx(c + V3::new(-d.x * 0.5 + 4.0, d.y * 0.5, -d.z * 0.5 + 4.0), c + V3::new(d.x * 0.5 - 4.0, d.y * 0.5 + 0.3, d.z * 0.5 - 4.0), [0.15, 0.15, 0.16]);
                    m.boxx(c + V3::new(-26.0, d.y * 0.5 + 0.3, -60.0), c + V3::new(26.0, d.y * 0.5 + 0.6, -32.0), [0.62, 0.68, 0.58]);
                    m.cyl(c + V3::new(0.0, d.y * 0.5 + 0.3, 5.0), c + V3::new(0.0, d.y * 0.5 + 4.0, 5.0), 15.0, [0.10, 0.10, 0.10], 28);
                    let ang = match &p.kind {
                        PartKind::Multimeter { mode: MeterMode::Volt } => -0.6,
                        PartKind::Multimeter { mode: MeterMode::Ampere } => 0.6,
                        _ => 0.0,
                    };
                    let dir = V3::new((ang as f64).sin(), 0.0, -(ang as f64).cos());
                    m.obox(c + V3::new(0.0, d.y * 0.5 + 4.3, 5.0) + dir * 8.0, dir * 7.0, V3::Y * 0.4, dir.cross(V3::Y) * 1.2, [0.92, 0.92, 0.92]);
                    let jy = c.y + d.y * 0.5;
                    jacks = [V3::new(c.x - 12.0, jy + 2.0, c.z + 55.0), V3::new(c.x + 12.0, jy + 2.0, c.z + 55.0)];
                    for (k, col) in [red, black].iter().enumerate() {
                        m.cyl(jacks[k] - V3::Y * 2.0, jacks[k], 3.0, *col, 14);
                    }
                }
            }
            // leads: from the jacks to the holes, clip/probe at the end
            let cols = [red, black];
            for (k, q) in pts.iter().enumerate().take(2) {
                let j = jacks[k];
                let tip = *q;
                let multimeter = matches!(p.kind, PartKind::Multimeter { .. });
                if multimeter {
                    // probe tip standing in the hole
                    m.cone(tip - V3::Y * 1.0, tip + V3::Y * 4.0, 0.2, 0.5, METAL, 8, true);
                    m.cone(tip + V3::Y * 4.0, tip + V3::Y * 7.0, 1.0, 2.0, cols[k], 12, true);
                    m.cyl(tip + V3::Y * 7.0, tip + V3::Y * 28.0, 2.0, cols[k], 12);
                } else {
                    m.cyl(tip - V3::Y * 1.0, tip + V3::Y * 1.0, 0.32, METAL, 6);
                    m.obox(tip + V3::Y * 4.1, V3::X * 1.25, V3::Y * 3.5, V3::Z * 1.25, cols[k]);
                }
                let start = if multimeter { tip + V3::Y * 28.0 } else { tip + V3::Y * 7.6 };
                let h = (start.y.max(j.y) + 15.0).min(60.0);
                let n = 20;
                let mut path = vec![];
                for s in 0..=n {
                    let t = s as f64 / n as f64;
                    let c1 = start + V3::Y * (h - start.y);
                    let c2 = j + V3::Y * (h - j.y) * 0.6;
                    let mt = 1.0 - t;
                    path.push(start * (mt * mt * mt) + c1 * (3.0 * mt * mt * t) + c2 * (3.0 * mt * t * t) + j * (t * t * t));
                }
                m.tube(&path, 0.9, cols[k], 8);
            }
            c
        }
        PartKind::Board { kind, .. } => {
            let (pcb, t, mcu): (C, f64, f64) = match kind {
                BoardKind::PiPico => ([0.10, 0.46, 0.26], 1.0, 7.0),
                _ => ([0.05, 0.28, 0.62], 1.6, 7.0),
            };
            let n = pts.len() / 2;
            let first = pts[0];
            let last = pts[2 * (n - 1)];
            let across = pts[1] - pts[0];
            let dir = (last - first).normalize_or_zero();
            let acr = across.normalize_or_zero();
            let c0 = (first + last + across) * 0.5;
            let spacer = 2.5;
            let base = HEIGHT + spacer;
            let lenb = (last - first).length() + 2.54 * if *kind == BoardKind::PiPico { 1.0 } else { 3.0 };
            let wid = across.length() + 2.54 * 1.1;
            let center = V3::new(c0.x, base + t / 2.0, c0.z) + dir * if *kind == BoardKind::PiPico { 0.0 } else { -1.2 };
            m.obox(center, dir * (lenb / 2.0), V3::Y * (t / 2.0), acr * (wid / 2.0), pcb);
            // header strips and pins
            for row in 0..2 {
                let a = pts[row];
                let b = pts[2 * (n - 1) + row];
                let cm = (a + b) * 0.5;
                m.obox(V3::new(cm.x, HEIGHT + spacer / 2.0, cm.z), dir * ((b - a).length() / 2.0 + 1.27), V3::Y * (spacer / 2.0), acr * 1.27, BLACK);
            }
            for q in pts {
                m.obox(*q + V3::Y * (base + t + 0.6 - HEIGHT), V3::X * 0.32, V3::Y * 0.6, V3::Z * 0.32, GOLD);
                m.cyl(*q - V3::Y * 1.5, *q, 0.3, GOLD, 6);
            }
            let top = base + t;
            let mc = V3::new(center.x, top, center.z);
            m.obox(mc + V3::Y * 0.5, dir * (mcu / 2.0), V3::Y * 0.5, acr * (mcu / 2.0), [0.10, 0.10, 0.11]);
            // USB connector at the first pins' end
            let usb = V3::new(center.x, top, center.z) - dir * (lenb / 2.0 - 2.5);
            m.obox(usb + V3::Y * 1.3, dir * 2.8, V3::Y * 1.3, acr * 3.8, METAL);
            // lamps
            let lamps = st.map(|s| s.lamps.clone()).unwrap_or_default();
            let names: Vec<&str> = match kind {
                BoardKind::PiPico => vec!["LED"],
                _ => vec!["PWR", "L"],
            };
            for (k, name) in names.iter().enumerate() {
                let lit = lamps.iter().find(|l| l.0 == *name).map_or(0.0, |l| l.1);
                let base_c = if *name == "PWR" { LedColor::Blue.rgb() } else if *kind == BoardKind::PiPico { LedColor::Green.rgb() } else { LedColor::Yellow.rgb() };
                let col: C = if lit > 0.0 { std::array::from_fn(|i| 2.0 + base_c.1[i]) } else { base_c.0 };
                let q = usb + dir * 6.0 + acr * (k as f64 * 2.2 - 1.1);
                m.obox(q + V3::Y * 0.35, dir * 0.5, V3::Y * 0.35, acr * 0.8, col);
                if lit > 0.0 {
                    m.glass_sphere(q + V3::Y * 0.5, 2.5, [base_c.1[0], base_c.1[1], base_c.1[2], 0.25]);
                }
            }
            let _ = size;
            mc + V3::Y * 1.0
        }
        PartKind::Ext(_) => mid,
    }
}

/// Column numbers, row letters and rail signs to print on the board: (text, world point).
pub fn labels(bb: &Breadboard) -> Vec<(String, V3)> {
    let size = bb.size;
    let mut v = vec![];
    let cols = size.columns();
    for c in 1..=cols {
        if c == 1 || c % 5 == 0 {
            let a = hole_world(size, Hole::t('a', c));
            let j = hole_world(size, Hole::t('j', c));
            v.push((c.to_string(), a - V3::Z * 2.0));
            v.push((c.to_string(), j + V3::Z * 2.0));
        }
    }
    for r in 0..10u8 {
        let ch = (b'a' + r) as char;
        let first = hole_world(size, Hole::t(ch, 1));
        let last = hole_world(size, Hole::t(ch, cols));
        v.push((ch.to_string(), first - V3::X * 2.4));
        v.push((ch.to_string(), last + V3::X * 2.4));
    }
    for row in [0u8, 1, 12, 13] {
        let sign = if Hole::new(row, 1).rail_sign() > 0 { "+" } else { "−" };
        let first = hole_world(size, Hole::new(row, 1));
        let last = hole_world(size, Hole::new(row, size.rail_holes()));
        v.push((sign.into(), first - V3::X * 3.0));
        v.push((sign.into(), last + V3::X * 3.0));
    }
    v
}
