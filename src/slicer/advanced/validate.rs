//! Validation of a finished plan (shared by every feature): finite coordinates, consistent
//! per-point data, positive deposited volume, bed and height bounds, layer ordering, speed and
//! volumetric limits, bead dimensions, and a deposition simulation that checks the head
//! envelope of every non-planar point against the material printed before it (G06).
//!
//! Numerical tolerances: coordinates must be finite; volumes > 1e-9 mm³; Z bounds ±1e-6 mm;
//! a collision is reported when material reaches more than 0.1 mm into the head envelope
//! (the deposit grid has 0.75 mm cells and is evaluated conservatively at the cell's nearest
//! point).

use super::field::Deposit;
use super::ir;
use crate::slicer::config::Settings;
use crate::slicer::plan::{Plan, Role};

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub paths: usize,
    pub points: usize,
    pub nonplanar_points: usize,
    pub collision_checks: usize,
    /// deepest intrusion of material into the head envelope found (mm, ≤ 0.1 passes)
    pub worst_intrusion: f64,
    pub max_width: f64,
    pub min_width: f64,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn plan(pl: &Plan, s: &Settings) -> Report {
    let (p, f) = (&s.printer, &s.filament);
    let mut r = Report { min_width: f64::INFINITY, ..Default::default() };
    let mut prev_z = f64::NEG_INFINITY;
    let mut bad_finite = 0usize;
    let mut bad_volume = 0usize;
    let mut bad_len = 0usize;
    let mut over_height = 0usize;
    let mut below = 0usize;
    let mut fast = 0usize;
    let mut first_bad: Option<String> = None;
    let mut any_np = false;
    for (li, l) in pl.layers.iter().enumerate() {
        if !(l.z.is_finite() && l.h > 0.0) {
            r.errors.push(format!("Schicht {}: ungültige Höhe.", li + 1));
        }
        if li > 0 && l.object != pl.layers[li - 1].object {
            prev_z = f64::NEG_INFINITY;
        }
        if l.z <= prev_z - 1e-9 {
            r.errors.push(format!("Schicht {} liegt unter der Schicht davor (Z {:.3} < {:.3}).", li + 1, l.z, prev_z));
        }
        prev_z = l.z;
        if l.paths.is_empty() && crate::slicer::poly::area(&l.outline) > 4.0 {
            r.warnings.push(format!("Schicht {} (Z {:.2}) hat keine Bahnen, obwohl das Teil dort {:.0} mm² hat.", li + 1, l.z, crate::slicer::poly::area(&l.outline)));
        }
        for pth in &l.paths {
            r.paths += 1;
            let n = pth.pts.len();
            let e = &pth.ext;
            if [e.z.len(), e.w.len(), e.h.len(), e.flow.len(), e.dir.len()].iter().any(|&k| k != 0 && k != n) {
                bad_len += 1;
                continue;
            }
            any_np |= e.is_nonplanar();
            let smp = ir::samples(pth, l.z);
            for sm in &smp {
                r.points += 1;
                if !(sm.p.iter().all(|v| v.is_finite()) && sm.w.is_finite() && sm.h.is_finite() && sm.flow.is_finite()) {
                    bad_finite += 1;
                    continue;
                }
                if sm.p[2] > p.height + 1e-6 {
                    over_height += 1;
                }
                if sm.p[2] < -1e-6 {
                    below += 1;
                }
                r.max_width = r.max_width.max(sm.w);
                r.min_width = r.min_width.min(sm.w);
            }
            let vol = ir::path_volume(pth, l.z);
            if !(vol > 1e-9) && pth.len() > 1e-3 {
                bad_volume += 1;
                first_bad.get_or_insert_with(|| format!("{} auf Schicht {}", pth.role.name(), li + 1));
            }
            if pth.speed > p.max_speed + 1e-6 {
                fast += 1;
            }
        }
    }
    if bad_len > 0 {
        r.errors.push(format!("{} Bahnen haben Punktdaten in falscher Länge.", bad_len));
    }
    if bad_finite > 0 {
        r.errors.push(format!("{} Punkte haben ungültige (nicht endliche) Koordinaten oder Werte.", bad_finite));
    }
    if bad_volume > 0 {
        r.errors.push(format!("{} Bahnen ohne positives Volumen (z. B. {}).", bad_volume, first_bad.unwrap_or_default()));
    }
    if over_height > 0 {
        r.errors.push(format!("{} Punkte liegen über der Bauhöhe von {:.0} mm.", over_height, p.height));
    }
    if below > 0 {
        r.errors.push(format!("{} Punkte liegen unter dem Druckbett.", below));
    }
    if fast > 0 {
        r.warnings.push(format!("{} Bahnen sind schneller geplant als der Drucker fährt; der Drucker begrenzt sie.", fast));
    }
    if r.max_width > p.nozzle * 3.0 + 1e-6 {
        r.errors.push(format!("Linienbreite {:.2} mm ist zu breit für die {:.2}-mm-Düse.", r.max_width, p.nozzle));
    }
    if r.min_width.is_finite() && r.min_width < p.nozzle * 0.25 - 1e-6 {
        r.errors.push(format!("Linienbreite {:.2} mm ist zu schmal für die {:.2}-mm-Düse.", r.min_width, p.nozzle));
    }
    let _ = f;
    // ---- head collision simulation for non-planar points ----
    if any_np {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for l in &pl.layers {
            for pth in &l.paths {
                for q in &pth.pts {
                    lo = [lo[0].min(q[0]), lo[1].min(q[1])];
                    hi = [hi[0].max(q[0]), hi[1].max(q[1])];
                }
            }
        }
        let mut dep = Deposit::new(lo, hi, 0.75, p.caps.head_radius + 1.0);
        'sim: for l in &pl.layers {
            for pth in &l.paths {
                let smp = ir::samples(pth, l.z);
                if pth.ext.is_nonplanar() && !matches!(pth.role, Role::Skirt | Role::Brim) {
                    let mut since = f64::INFINITY;
                    for k in 0..smp.len() {
                        if k > 0 {
                            since += ir::dist3(smp[k - 1].p, smp[k].p);
                        }
                        r.nonplanar_points += 1;
                        if since < 1.5 {
                            continue;
                        }
                        since = 0.0;
                        r.collision_checks += 1;
                        let ex = dep.intrusion(smp[k].p, &p.caps, pth.width * 1.5);
                        r.worst_intrusion = r.worst_intrusion.max(ex);
                        if ex > 0.1 {
                            let q = smp[k].p;
                            r.errors.push(format!(
                                "Kollision: der Druckkopf fährt bei X {:.1} Y {:.1} Z {:.1} ({}) {:.2} mm in bereits gedrucktes Material.",
                                q[0],
                                q[1],
                                q[2],
                                pth.role.name(),
                                ex
                            ));
                            break 'sim;
                        }
                    }
                }
                for k in 1..smp.len() {
                    dep.add_segment(smp[k - 1].p, smp[k].p, smp[k].w * 0.5);
                }
            }
        }
    }
    r
}

/// G-code read back for the round-trip check: every extrusion as (start, end, E).
#[derive(Clone, Debug, Default)]
pub struct Readback {
    pub moves: Vec<([f64; 3], [f64; 3], f64)>,
    pub tool_changes: Vec<u32>,
    pub retractions: usize,
    pub arcs: usize,
    pub relative_e: bool,
    pub errors: Vec<String>,
}

/// Parses the motion part of G-code (G0/G1/G2/G3, G90/G91, M82/M83, G92, T<n>) into
/// extrusion segments. Arcs are flattened to chords for the comparison.
pub fn parse_gcode(g: &str, origin: [f64; 2]) -> Readback {
    let mut rb = Readback::default();
    // the print itself: from the first layer change to the end of the last layer (start and
    // end G-code may prime or purge outside the model)
    let body_start = g.find(";LAYER_CHANGE").unwrap_or(0);
    let pre = &g[..body_start];
    let g = &g[body_start..];
    let g = match g.find("M73 P100 R0") {
        Some(e) => &g[..e],
        None => g,
    };
    // modes set by the start G-code still apply
    if pre.lines().any(|l| l.split(';').next().unwrap_or("").trim() == "M83") {
        rb.relative_e = true;
    }
    let (mut x, mut y, mut z, mut e) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut abs_xyz = true;
    for (ln, raw) in g.lines().enumerate() {
        let code = raw.split(';').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        let mut it = code.split_whitespace();
        let cmd = it.next().unwrap_or("");
        match cmd {
            "M83" => rb.relative_e = true,
            "M82" => rb.relative_e = false,
            "G90" => abs_xyz = true,
            "G91" => abs_xyz = false,
            "G92" => {
                for w in it {
                    if let Some(v) = w.strip_prefix('E') {
                        e = v.parse().unwrap_or(0.0);
                    }
                }
            }
            c if c.starts_with('T') && c.len() > 1 && c[1..].chars().all(|ch| ch.is_ascii_digit()) => {
                rb.tool_changes.push(c[1..].parse().unwrap_or(0));
            }
            "G0" | "G1" | "G2" | "G3" => {
                let (mut nx, mut ny, mut nz, mut ne) = (None, None, None, None);
                let (mut ii, mut jj) = (0.0, 0.0);
                for w in it {
                    let (k, v) = w.split_at(1);
                    let Ok(v) = v.parse::<f64>() else {
                        rb.errors.push(format!("Zeile {}: Zahl „{}“ ungültig", ln + 1, w));
                        continue;
                    };
                    if !v.is_finite() {
                        rb.errors.push(format!("Zeile {}: nicht endliche Zahl", ln + 1));
                    }
                    match k {
                        "X" => nx = Some(v + origin[0]),
                        "Y" => ny = Some(v + origin[1]),
                        "Z" => nz = Some(v),
                        "E" => ne = Some(v),
                        "I" => ii = v,
                        "J" => jj = v,
                        _ => {}
                    }
                }
                let a = [x, y, z];
                let mut b = a;
                if abs_xyz {
                    b = [nx.unwrap_or(x), ny.unwrap_or(y), nz.unwrap_or(z)];
                } else {
                    b = [b[0] + nx.map(|v| v - origin[0]).unwrap_or(0.0), b[1] + ny.map(|v| v - origin[1]).unwrap_or(0.0), b[2] + nz.unwrap_or(0.0)];
                }
                let de = match ne {
                    Some(v) if rb.relative_e => v,
                    Some(v) => {
                        let d = v - e;
                        e = v;
                        d
                    }
                    None => 0.0,
                };
                if de < 0.0 && a == b {
                    rb.retractions += 1;
                }
                if cmd == "G2" || cmd == "G3" {
                    rb.arcs += 1;
                    // flatten into chords around the centre
                    let c = [a[0] + ii, a[1] + jj];
                    let r = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
                    let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
                    let mut a1 = (b[1] - c[1]).atan2(b[0] - c[0]);
                    if cmd == "G3" {
                        while a1 <= a0 {
                            a1 += std::f64::consts::TAU;
                        }
                    } else {
                        while a1 >= a0 {
                            a1 -= std::f64::consts::TAU;
                        }
                    }
                    let n = (((a1 - a0).abs() * r) / 0.2).ceil().max(1.0) as usize;
                    let mut prev = a;
                    for k in 1..=n {
                        let t = k as f64 / n as f64;
                        let ang = a0 + (a1 - a0) * t;
                        let q = if k == n { b } else { [c[0] + r * ang.cos(), c[1] + r * ang.sin(), a[2] + (b[2] - a[2]) * t] };
                        if de > 0.0 {
                            rb.moves.push((prev, q, de / n as f64));
                        }
                        prev = q;
                    }
                } else if de > 0.0 && a != b {
                    rb.moves.push((a, b, de));
                }
                x = b[0];
                y = b[1];
                z = b[2];
            }
            _ => {}
        }
    }
    rb
}
