//! 3D models of the extended breadboard parts (packages drawn to their datasheet
//! dimensions): TO-92 and TO-220 transistors and regulators, DIP-8 / DIP-14 ICs with pin-1
//! notch, the seven-segment display with lit segments, RGB LED, relay, motor with turning
//! shaft, buzzer, photoresistor, thermistor, inductor, polyfuse, function generator and
//! oscilloscope with their clip leads.

use super::bb_models::*;
use super::bb_parts::*;
use super::breadboard::*;
use super::breadboard3d::{legs, M, BLACK, C, GOLD, METAL};
use super::devices::LedColor;
use crate::kernel::math::V3;

/// Body size (x, height, z) of extended parts with flying leads.
pub fn lead_body_dims(e: &ExtPart) -> V3 {
    match e {
        ExtPart::Motor => V3::new(32.0, 20.0, 20.0),
        ExtPart::FunctionGen { .. } => V3::new(110.0, 55.0, 85.0),
        ExtPart::Scope { .. } => V3::new(150.0, 80.0, 120.0),
        _ => V3::splat(20.0),
    }
}

fn lit(base: [f32; 3], on: [f32; 3], glow: f32) -> C {
    if glow > 0.0 {
        std::array::from_fn(|k| 2.0 + base[k] + (on[k] - base[k]) * glow)
    } else {
        [base[0] * 0.9, base[1] * 0.9, base[2] * 0.9]
    }
}

fn lamp(st: Option<&PartState>, name: &str) -> f32 {
    st.and_then(|s| s.lamps.iter().find(|l| l.0 == name)).map_or(0.0, |l| l.1)
}

/// Draws an extended part; returns the point its label and pick target sit at.
#[allow(clippy::too_many_arguments)]
pub(super) fn part(m: &mut M, bb: &Breadboard, p: &Part, e: &ExtPart, pts: &[V3], st: Option<&PartState>, sol: Option<&Solution>, bodies: &[(u64, V3, V3)]) -> V3 {
    let mid = pts.iter().fold(V3::ZERO, |a, b| a + *b) / pts.len().max(1) as f64;
    let along = if pts.len() >= 2 { V3::new(pts[1].x - pts[0].x, 0.0, pts[1].z - pts[0].z).normalize_or_zero() } else { V3::X };
    let along = if along.length() < 0.5 { V3::X } else { along };
    let side = V3::Y.cross(along);
    let dev = sol.map(|s| s.ext.dev(p.id)).unwrap_or_default();
    let _ = bb;
    match e {
        ExtPart::Transistor { model } => {
            let marking = match model {
                BjtType::Bc547 => [0.08, 0.08, 0.09],
                BjtType::Bc557 => [0.10, 0.09, 0.08],
                BjtType::N2222 => [0.12, 0.12, 0.12],
            };
            to92(m, pts, mid, along, side, marking)
        }
        ExtPart::Mosfet { model: MosType::N2n7000 } => to92(m, pts, mid, along, side, [0.07, 0.07, 0.08]),
        ExtPart::Mosfet { model: MosType::Irlz44n } => to220(m, pts, mid, along, side, false),
        ExtPart::Regulator { model: RegType::L7805, heatsink } => to220(m, pts, mid, along, side, *heatsink),
        ExtPart::Regulator { model: RegType::Ams1117, .. } => {
            // SOT-223 on a small breakout board with three header pins
            let base = V3::new(mid.x, HEIGHT + 2.5, mid.z);
            for q in pts {
                m.cyl(*q - V3::Y * 1.5, *q + V3::Y * 2.5, 0.3, GOLD, 6);
            }
            m.obox(base + V3::Y * 0.8, along * 4.2, V3::Y * 0.8, side * 5.0, [0.05, 0.30, 0.15]);
            m.obox(base + V3::Y * 2.4 + side * 1.0, along * 3.3, V3::Y * 0.8, side * 1.8, BLACK);
            m.obox(base + V3::Y * 2.0 - side * 2.4, along * 1.5, V3::Y * 0.4, side * 0.7, METAL);
            base + V3::Y * 3.0
        }
        ExtPart::Zener { .. } => {
            let c = V3::new(mid.x, HEIGHT + 2.5, mid.z);
            let half = 1.9;
            let (e0, e1) = (c - along * half, c + along * half);
            legs(m, pts, &[e0, e1]);
            m.cyl(e0, e1, 0.9, [0.80, 0.20, 0.18], 14);
            m.cyl(e1 - along * 0.9, e1 - along * 0.3, 0.92, BLACK, 14);
            c
        }
        ExtPart::OpAmp | ExtPart::Timer555 | ExtPart::Logic { .. } => {
            let n = pts.len();
            dip(m, pts, n);
            let top = HEIGHT + 0.5 + 3.3;
            let c = (pts[0] + pts[n / 2 - 1] + pts[n / 2] + pts[n - 1]) * 0.25;
            V3::new(c.x, top, c.z)
        }
        ExtPart::SevenSeg { color } => seven_seg(m, pts, *color, st),
        ExtPart::RgbLed => {
            let base = V3::new(mid.x, HEIGHT + 4.0, mid.z);
            let ends: Vec<V3> = (0..4).map(|k| base + along * ((k as f64 - 1.5) * 0.9)).collect();
            legs(m, pts, &ends);
            let (r, g, b) = (lamp(st, "R"), lamp(st, "G"), lamp(st, "B"));
            let sum = r + g + b;
            let col: C = if sum > 0.0 { [2.0 + 0.6 + 0.4 * r.min(1.0), 2.0 + 0.6 + 0.4 * g.min(1.0), 2.0 + 0.6 + 0.4 * b.min(1.0)] } else { [0.85, 0.85, 0.87] };
            let col = if sum > 0.0 { [2.0 + r.min(1.0), 2.0 + g.min(1.0), 2.0 + b.min(1.0)] } else { col };
            m.cyl(base, base + V3::Y * 1.0, 2.9, col, 20);
            m.cyl(base + V3::Y * 1.0, base + V3::Y * 5.6, 2.5, col, 20);
            m.dome(base + V3::Y * 5.6, V3::Y, 2.5, col);
            if sum > 0.0 {
                let mx = r.max(g).max(b).max(1e-3);
                m.glass_sphere(base + V3::Y * 5.0, 4.0 + 3.0 * mx as f64, [r / mx, g / mx, b / mx, 0.12 + 0.18 * mx]);
            }
            base + V3::Y * 4.0
        }
        ExtPart::Relay => {
            // blue SRD housing 19 × 15.5 × 15 mm above the pins
            let c = (pts[0] + pts[2] + pts[3] + pts[4]) * 0.25;
            let dir = (pts[2] - pts[0]).normalize_or_zero();
            let acr = (pts[3] - pts[0]).normalize_or_zero();
            for q in pts {
                m.cyl(*q - V3::Y * 1.5, *q + V3::Y * 1.0, 0.35, METAL, 6);
            }
            let base = V3::new(c.x, HEIGHT + 0.5, c.z);
            m.obox(base + V3::Y * 7.5, dir * 9.5, V3::Y * 7.5, acr * 7.75, [0.10, 0.25, 0.70]);
            // printed label strip and armature indicator
            m.obox(base + V3::Y * 15.05, dir * 7.0, V3::Y * 0.05, acr * 4.0, [0.92, 0.92, 0.92]);
            let on = dev.latch;
            let k = if on { 1.0 } else { -1.0 };
            m.obox(base + V3::Y * 15.2 + dir * (3.0 * k), dir * 1.2, V3::Y * 0.2, acr * 1.2, if on { [2.2, 2.1, 0.3] } else { [0.3, 0.3, 0.3] });
            base + V3::Y * 15.5
        }
        ExtPart::Buzzer { active } => {
            let base = V3::new(mid.x, HEIGHT + 0.8, mid.z);
            legs(m, pts, &[base - along * 3.8, base + along * 3.8]);
            m.cyl(base, base + V3::Y * 9.5, 6.0, BLACK, 28);
            m.cyl(base + V3::Y * 9.5, base + V3::Y * 9.55, 1.0, [0.02, 0.02, 0.02], 12);
            if *active {
                // white sticker on new active buzzers
                m.cyl(base + V3::Y * 9.55, base + V3::Y * 9.6, 3.0, [0.9, 0.9, 0.9], 20);
            }
            let sounding = st.is_some_and(|s| s.glow > 0.0);
            if sounding {
                for k in 1..=3 {
                    let r = 6.0 + k as f64 * 3.0;
                    m.glass_sphere(base + V3::Y * 10.0, r, [1.0, 1.0, 1.0, 0.05]);
                }
            }
            base + V3::Y * 10.0
        }
        ExtPart::Ldr { lux } => {
            let base = V3::new(mid.x, HEIGHT + 4.0, mid.z);
            legs(m, pts, &[base - along * 1.7, base + along * 1.7]);
            m.cone(base - side * 0.8, base + side * 0.8, 2.6, 2.6, [0.85, 0.45, 0.15], 20, true);
            // the serpentine track on the face
            for k in 0..5 {
                let off = (k as f64 - 2.0) * 0.9;
                m.obox(base + side * 0.82 + along * off, along * 0.15, V3::Y * 1.8, side * 0.02, [0.45, 0.25, 0.1]);
            }
            let l = ((lux / 1000.0).min(1.0)) as f32;
            if l > 0.05 {
                m.glass_sphere(base + V3::Y * 6.0, 2.0 + 4.0 * l as f64, [1.0, 0.95, 0.7, 0.08 + 0.12 * l]);
            }
            base
        }
        ExtPart::Ntc { celsius } => {
            let base = V3::new(mid.x, HEIGHT + 4.0, mid.z);
            legs(m, pts, &[base - along * 1.0, base + along * 1.0]);
            let warm = ((celsius - 25.0) / 75.0).clamp(0.0, 1.0) as f32;
            let col = [0.10 + 0.6 * warm, 0.10, 0.12 - 0.08 * warm];
            m.dome(base, V3::Y, 2.2, col);
            m.dome(base, -V3::Y, 2.2, col);
            base
        }
        ExtPart::Inductor { henry, .. } => {
            let base = V3::new(mid.x, HEIGHT + 0.8, mid.z);
            legs(m, pts, &[base - along * 2.5, base + along * 2.5]);
            let r = if *henry > 0.05 { 5.0 } else { 4.0 };
            m.cyl(base, base + V3::Y * 1.0, r, BLACK, 20);
            m.cyl(base + V3::Y * 1.0, base + V3::Y * 9.0, r * 0.9, [0.70, 0.40, 0.15], 20);
            for k in 0..8 {
                let y = 1.5 + k as f64 * 0.95;
                m.cyl(base + V3::Y * y, base + V3::Y * (y + 0.5), r * 0.93, [0.80, 0.45, 0.18], 20);
            }
            m.cyl(base + V3::Y * 9.0, base + V3::Y * 10.0, r, BLACK, 20);
            base + V3::Y * 10.0
        }
        ExtPart::Fuse { .. } => {
            let base = V3::new(mid.x, HEIGHT + 5.0, mid.z);
            legs(m, pts, &[base - along * 2.5 - V3::Y * 3.0, base + along * 2.5 - V3::Y * 3.0]);
            let tripped = dev.latch;
            m.obox(base, along * 3.6, V3::Y * 3.0, side * 1.4, if tripped { [0.55, 0.30, 0.05] } else { [0.85, 0.70, 0.10] });
            base + V3::Y * 3.0
        }
        ExtPart::Motor | ExtPart::FunctionGen { .. } | ExtPart::Scope { .. } => lead_part(m, p, e, pts, st, &dev, bodies),
    }
}

/// TO-92: half-cylinder 4.8 mm wide, 4.8 mm high, flat side to −side, three legs.
fn to92(m: &mut M, pts: &[V3], mid: V3, along: V3, side: V3, col: C) -> V3 {
    let base = V3::new(mid.x, HEIGHT + 4.0, mid.z);
    let ends: Vec<V3> = (0..3).map(|k| base + along * ((k as f64 - 1.0) * 1.27)).collect();
    legs(m, pts, &ends);
    // half cylinder: a box for the flat half and a cylinder sliver for the round back
    let r = 2.4;
    let n = 16;
    for k in 0..n {
        let a0 = k as f64 / n as f64 * std::f64::consts::PI;
        let a1 = (k + 1) as f64 / n as f64 * std::f64::consts::PI;
        let d0 = along * a0.cos() + side * a0.sin();
        let d1 = along * a1.cos() + side * a1.sin();
        let (p0, p1) = (base + d0 * r, base + d1 * r);
        let (q0, q1) = (p0 + V3::Y * 4.8, p1 + V3::Y * 4.8);
        m.quad(p0, p1, q1, q0, col);
        m.tri(base + V3::Y * 4.8, q1, q0, col);
        m.tri(base, p0, p1, col);
    }
    // flat face
    let (a, b) = (base - along * r, base + along * r);
    m.quad(b, a, a + V3::Y * 4.8, b + V3::Y * 4.8, col);
    // printed marking on the flat face
    m.obox(base + V3::Y * 3.0 - side * 0.02, along * 1.6, V3::Y * 0.25, side * 0.01, [0.75, 0.75, 0.75]);
    base + V3::Y * 4.8
}

/// TO-220: 10 × 9 × 4.5 mm body with a metal tab standing up behind, legs bent into the holes.
fn to220(m: &mut M, pts: &[V3], mid: V3, along: V3, side: V3, heatsink: bool) -> V3 {
    let base = V3::new(mid.x, HEIGHT + 3.5, mid.z);
    let ends: Vec<V3> = (0..3).map(|k| base + along * ((k as f64 - 1.0) * 2.54)).collect();
    legs(m, pts, &ends);
    m.obox(base + V3::Y * 4.6, along * 5.0, V3::Y * 4.6, side * 2.25, BLACK);
    let tab = base + V3::Y * 9.2 - side * 1.6;
    m.obox(tab + V3::Y * 3.2, along * 5.0, V3::Y * 3.2, side * 0.65, METAL);
    m.cyl(tab + V3::Y * 3.5 - side * 0.7, tab + V3::Y * 3.5 + side * 0.7, 1.8, [0.2, 0.2, 0.2], 14);
    if heatsink {
        // finned aluminium heat sink behind the tab
        let hs = tab - side * 0.7;
        for k in 0..6 {
            let x = (k as f64 - 2.5) * 2.4;
            m.obox(hs + V3::Y * 8.0 + along * x - side * 6.0, along * 0.5, V3::Y * 10.0, side * 6.0, [0.12, 0.12, 0.13]);
        }
        m.obox(hs + V3::Y * 8.0 - side * 0.5, along * 7.0, V3::Y * 10.0, side * 0.5, [0.12, 0.12, 0.13]);
    }
    base + V3::Y * 9.5
}

/// DIP package across the channel: pins 1…n/2 in the first row, the rest back along the
/// second; pin-1 notch and dot.
fn dip(m: &mut M, pts: &[V3], n: usize) {
    let half = n / 2;
    let a = pts[0];
    let b = pts[half - 1];
    let c = pts[half];
    let dir = (b - a).normalize_or_zero();
    let dir = if dir.length() < 0.5 { V3::X } else { dir };
    let acr = (pts[n - 1] - a).normalize_or_zero();
    let len = (b - a).length() + 2.54 * 0.9;
    let wid = 6.35;
    let center = (a + b + c + pts[n - 1]) * 0.25;
    let y0 = HEIGHT + 0.5;
    let h = 3.3;
    let body = V3::new(center.x, y0 + h / 2.0, center.z);
    m.obox(body, dir * (len / 2.0), V3::Y * (h / 2.0), acr * (wid / 2.0), [0.09, 0.09, 0.10]);
    // gull-wing pins: from the body edge out and down into the hole
    for q in pts {
        let toward = if (*q - center).dot(acr) > 0.0 { 1.0 } else { -1.0 };
        let edge = V3::new(q.x, y0 + 1.0, q.z) - acr * (toward * (7.62 / 2.0 - wid / 2.0));
        m.obox(edge + acr * (toward * 0.4), dir * 0.6, V3::Y * 0.15, acr * 0.5, METAL);
        m.tube(&[edge + acr * (toward * 0.8), V3::new(q.x, y0 + 0.6, q.z), *q - V3::Y * 1.5], 0.22, METAL, 6);
    }
    // notch at the pin-1 end and dot near pin 1
    let end = body - dir * (len / 2.0);
    m.cyl(end + V3::Y * (h / 2.0 + 0.01) - dir * 0.01, end + V3::Y * (h / 2.0 + 0.02), 0.9, [0.03, 0.03, 0.03], 12);
    let dot = V3::new(a.x, y0 + h + 0.01, a.z) + dir * 0.6 + acr * 1.2;
    m.cyl(dot, dot + V3::Y * 0.01, 0.45, [0.25, 0.25, 0.26], 10);
}

/// 0.56" seven-segment display: 12.6 × 19 mm face, segments lit from `lamps`.
fn seven_seg(m: &mut M, pts: &[V3], color: LedColor, st: Option<&PartState>) -> V3 {
    let a = pts[0];
    let b = pts[4];
    let c = pts[5];
    let d = pts[9];
    let center = (a + b + c + d) * 0.25;
    let dir = (b - a).normalize_or_zero();
    let acr = (d - a).normalize_or_zero();
    for q in pts {
        m.cyl(*q - V3::Y * 1.5, *q + V3::Y * 1.5, 0.3, METAL, 6);
    }
    let y0 = HEIGHT + 1.5;
    let h = 8.0;
    let body = V3::new(center.x, y0 + h / 2.0, center.z);
    // the digit is read along `acr` (rows are 0.6" apart, the digit is 19 mm tall)
    m.obox(body, dir * 6.3, V3::Y * (h / 2.0), acr * 9.5, [0.12, 0.12, 0.13]);
    let face = body + V3::Y * (h / 2.0 + 0.02);
    let (off, on) = color.rgb();
    // segment centres in (x along dir, y along −acr) of the digit, mm
    let seg_geo: [(&str, f64, f64, bool); 7] = [("a", 0.0, 6.0, true), ("b", 3.0, 3.0, false), ("c", 3.0, -3.0, false), ("d", 0.0, -6.0, true), ("e", -3.0, -3.0, false), ("f", -3.0, 3.0, false), ("g", 0.0, 0.0, true)];
    let up = -acr;
    for (name, x, y, horiz) in seg_geo {
        let g = lamp(st, name);
        let col = lit([off[0] * 0.5 + 0.25, off[1] * 0.5 + 0.25, off[2] * 0.5 + 0.25], on, g);
        let ctr = face + dir * (x + y * 0.08) + up * y;
        let (u, v) = if horiz { (dir * 2.2, up * 0.45) } else { (dir * 0.45, up * 2.3) };
        m.obox(ctr, u, V3::Y * 0.02, v, col);
        if g > 0.0 {
            m.glass_sphere(ctr + V3::Y * 0.5, 1.8 + 1.2 * g as f64, [on[0], on[1], on[2], 0.10 + 0.12 * g]);
        }
    }
    let gdp = lamp(st, "dp");
    let dp = face + dir * 4.6 + up * -6.2;
    m.cyl(dp, dp + V3::Y * 0.02, 0.6, lit([0.4, 0.4, 0.4], on, gdp), 10);
    face
}

/// Parts standing next to the board with leads to the holes: motor, function generator,
/// oscilloscope.
fn lead_part(m: &mut M, p: &Part, e: &ExtPart, pts: &[V3], st: Option<&PartState>, dev: &bb_sim_dev::DevState, bodies: &[(u64, V3, V3)]) -> V3 {
    let (c, d) = bodies.iter().find(|b| b.0 == p.id).map(|b| (b.1, b.2)).unwrap_or((V3::new(0.0, 10.0, -60.0), lead_body_dims(e)));
    let toward = if c.z < 0.0 { 1.0 } else { -1.0 };
    let face = V3::new(c.x, c.y, c.z + toward * d.z / 2.0);
    let red: C = [0.80, 0.08, 0.06];
    let yellow: C = [0.95, 0.80, 0.10];
    let blue: C = [0.15, 0.35, 0.85];
    let (jacks, cols): (Vec<V3>, Vec<C>) = match e {
        ExtPart::Motor => {
            // can with end bell, shaft and a flag that shows the rotation
            let axis = V3::X;
            let r = 10.0;
            let a0 = c - axis * (d.x / 2.0);
            m.cyl(a0, a0 + axis * 25.0, r, [0.75, 0.76, 0.78], 28);
            m.cyl(a0 + axis * 25.0, a0 + axis * 30.0, r * 0.85, [0.85, 0.85, 0.85], 24);
            m.cyl(a0 - axis * 2.0, a0, r * 0.6, [0.9, 0.9, 0.9], 20);
            let shaft0 = a0 + axis * 30.0;
            m.cyl(shaft0, shaft0 + axis * 9.0, 1.0, METAL, 10);
            let ang = dev.angle;
            let flag = V3::Y * ang.cos() + V3::Z * ang.sin();
            m.obox(shaft0 + axis * 8.0 + flag * 4.5, axis * 0.6, flag * 4.5, flag.cross(axis) * 1.6, [0.95, 0.25, 0.15]);
            let tabs = vec![a0 - axis * 2.0 + V3::Y * 3.0 + V3::Z * 4.0, a0 - axis * 2.0 + V3::Y * 3.0 - V3::Z * 4.0];
            (tabs, vec![red, BLACK])
        }
        ExtPart::FunctionGen { gen } => {
            m.boxx(c - d * 0.5, c + d * 0.5, [0.20, 0.22, 0.25]);
            m.boxx(face + V3::new(-48.0, 8.0, -toward * 0.2), face + V3::new(10.0, 24.0, toward * 0.6), if gen.on { [0.04, 0.10, 0.16] } else { [0.03, 0.03, 0.03] });
            for k in 0..3 {
                let q = face + V3::new(20.0 + k as f64 * 11.0, 14.0, 0.0);
                m.cyl(q, q + V3::Z * toward * 5.0, 4.0, [0.85, 0.85, 0.85], 18);
            }
            // BNC output with red/black clip lead
            let bnc = face + V3::new(38.0, -12.0, 0.0);
            m.cyl(bnc, bnc + V3::Z * toward * 8.0, 4.5, METAL, 18);
            let j = bnc + V3::Z * toward * 8.0;
            (vec![j + V3::X * 1.5, j - V3::X * 1.5], vec![red, BLACK])
        }
        ExtPart::Scope { .. } => {
            // bench oscilloscope lying to the right, screen facing up
            m.boxx(c - d * 0.5, c + d * 0.5, [0.85, 0.86, 0.88]);
            let top = c.y + d.y / 2.0;
            m.boxx(V3::new(c.x - d.x * 0.42, top, c.z - d.z * 0.40), V3::new(c.x + d.x * 0.12, top + 0.3, c.z + d.z * 0.30), [0.02, 0.03, 0.04]);
            for k in 0..6 {
                let q = V3::new(c.x + d.x * 0.28, top, c.z - d.z * 0.3 + k as f64 * 14.0);
                m.cyl(q, q + V3::Y * 4.0, 3.5, [0.15, 0.15, 0.16], 16);
            }
            let jy = top + 2.0;
            let js = vec![V3::new(c.x - 30.0, jy, c.z + d.z / 2.0 - 8.0), V3::new(c.x + 0.0, jy, c.z + d.z / 2.0 - 8.0), V3::new(c.x + 30.0, jy, c.z + d.z / 2.0 - 8.0)];
            for (k, j) in js.iter().enumerate() {
                m.cyl(*j - V3::Y * 2.0, *j, 4.0, [yellow, blue, BLACK][k], 16);
            }
            (js, vec![yellow, blue, BLACK])
        }
        _ => (vec![], vec![]),
    };
    let scope = matches!(e, ExtPart::Scope { .. });
    for (k, q) in pts.iter().enumerate() {
        let (Some(j), Some(col)) = (jacks.get(k), cols.get(k)) else { continue };
        let tip = *q;
        if scope && k < 2 {
            // probe hook
            m.cone(tip - V3::Y * 1.0, tip + V3::Y * 4.0, 0.2, 0.6, METAL, 8, true);
            m.cyl(tip + V3::Y * 4.0, tip + V3::Y * 22.0, 2.2, [0.12, 0.12, 0.13], 12);
            m.cyl(tip + V3::Y * 20.0, tip + V3::Y * 21.0, 2.3, *col, 12);
        } else {
            m.cyl(tip - V3::Y * 1.0, tip + V3::Y * 1.0, 0.32, METAL, 6);
            m.obox(tip + V3::Y * 4.1, V3::X * 1.25, V3::Y * 3.5, V3::Z * 1.25, *col);
        }
        let start = if scope && k < 2 { tip + V3::Y * 22.0 } else { tip + V3::Y * 7.6 };
        let h = (start.y.max(j.y) + 15.0).min(70.0);
        let n = 20;
        let mut path = vec![];
        for s in 0..=n {
            let t = s as f64 / n as f64;
            let c1 = start + V3::Y * (h - start.y);
            let c2 = *j + V3::Y * (h - j.y) * 0.6;
            let mt = 1.0 - t;
            path.push(start * (mt * mt * mt) + c1 * (3.0 * mt * mt * t) + c2 * (3.0 * mt * t * t) + *j * (t * t * t));
        }
        m.tube(&path, 0.9, *col, 8);
    }
    let _ = st;
    c + V3::Y * (d.y / 2.0)
}

use super::bb_sim as bb_sim_dev;

/// Where to draw the oscilloscope screen and the function generator display (for 2D
/// overlays): (part id, centre of the screen, width, depth) in world units.
pub fn screens(bb: &Breadboard, bodies: &[(u64, V3, V3)]) -> Vec<(u64, V3, f64, f64)> {
    let mut v = vec![];
    for p in &bb.parts {
        let Some((_, c, d)) = bodies.iter().find(|b| b.0 == p.id) else { continue };
        match &p.kind {
            PartKind::Ext(ExtPart::Scope { .. }) => {
                let top = c.y + d.y / 2.0 + 0.4;
                let cx = c.x + d.x * (-0.42 + 0.12) / 2.0;
                let cz = c.z + d.z * (-0.40 + 0.30) / 2.0;
                v.push((p.id, V3::new(cx, top, cz), d.x * 0.54, d.z * 0.70));
            }
            PartKind::Ext(ExtPart::FunctionGen { .. }) => {
                let toward = if c.z < 0.0 { 1.0 } else { -1.0 };
                let face = V3::new(c.x, c.y, c.z + toward * d.z / 2.0);
                v.push((p.id, face + V3::new(-19.0, 16.0, toward * 0.8), 58.0, 16.0));
            }
            _ => {}
        }
    }
    v
}
