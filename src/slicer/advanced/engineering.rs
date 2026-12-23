//! Engineering estimates on the planned deposition: mass and centre of gravity (G08), a
//! lumped thermal model per layer (G02) with an interlayer bonding index (G05), a warping
//! estimate (G03), interpretable print-failure risk indicators (G12), the target-mass solver
//! (G09) and orientation search (G07, B08).
//!
//! These are documented estimates, not validated predictions:
//! - thermal: the freshly printed layer is a thin plate cooling by convection,
//!   T(t) = T_env + (T_nozzle − T_env)·exp(−t/τ), τ = ρ·c_p·h / h_conv,
//!   h_conv = 10 + 90·fan W/(m²·K) (natural convection to forced air). Conduction into the
//!   layer below and the bed is neglected, so the result overestimates cooling of thick
//!   sections; uncertainty is reported as a factor of two on τ.
//! - bonding index: (T_interface − Tg) / (T_nozzle − Tg), clamped to 0..1. It ranks layers;
//!   it is not a strength value and is never shown as one.
//! - warping: thermal strain ε = CTE·(Tg − T_bed) over the longest first-layer dimension L
//!   gives the free shrinkage ε·L; the curl that results depends on adhesion and stiffness and
//!   is reported as a range of 0.25–1 × ε·L.

use super::ir;
use super::materials;
use crate::slicer::config::{bead_area, Settings};
use crate::slicer::mesh::Mesh;
use crate::slicer::plan::{self, Plan, Progress};
use crate::slicer::poly;
use glam::{DMat3, DVec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    pub name: String,
    pub value: String,
    /// 0 = fine, 1 = watch, 2 = likely problem
    pub level: u8,
    pub advice: String,
}

#[derive(Clone, Debug, Default)]
pub struct Estimates {
    /// deposited plastic, mm³ (after the flow ratio)
    pub volume: f64,
    pub mass_g: f64,
    /// centre of gravity of the deposited plastic (mm, printer coordinates)
    pub cog: [f64; 3],
    /// rough print time without acceleration (s)
    pub time_s: f64,
    pub layer_time: Vec<f64>,
    /// estimated surface temperature of a layer when the next one is laid on it (°C)
    pub interface_temp: Vec<f64>,
    /// bonding index per interface (0..1, ranking only)
    pub bond_index: Vec<f64>,
    pub weak_interfaces: usize,
    /// free thermal shrinkage of the first layer and the curl range estimate (mm)
    pub warp_shrink: Option<f64>,
    pub warp_range: Option<(f64, f64)>,
    pub risks: Vec<Risk>,
    pub assumptions: Vec<String>,
}

pub fn estimate(pl: &Plan, s: &Settings) -> Estimates {
    let (p, f, q) = (&s.printer, &s.filament, &s.process);
    let mp = materials::props(f.material);
    let mut e = Estimates::default();
    let mut m = [0.0f64; 3];
    let mut peak_flow: f64 = 0.0;
    for l in &pl.layers {
        let mut t = 0.0;
        for pth in &l.paths {
            let smp = ir::samples(pth, l.z);
            for w in smp.windows(2) {
                let v = ir::segment_volume(&w[0], &w[1]) * f.flow_ratio;
                e.volume += v;
                for k in 0..3 {
                    m[k] += v * 0.5 * (w[0].p[k] + w[1].p[k]);
                }
                let len = ir::dist3(w[0].p, w[1].p);
                if pth.speed > 0.0 {
                    t += len / pth.speed;
                }
            }
            peak_flow = peak_flow.max(bead_area(pth.width, pth.height) * pth.flow * pth.speed);
        }
        e.layer_time.push(t);
        e.time_s += t;
    }
    if e.volume > 0.0 {
        e.cog = [m[0] / e.volume, m[1] / e.volume, m[2] / e.volume];
    }
    e.mass_g = e.volume / 1000.0 * f.density;
    // ---- thermal ----
    let t_env = if f.chamber_temp > 0.0 { f.chamber_temp } else { 25.0 };
    let rho = f.density * 1000.0; // kg/m³
    let fan = (f.fan_min + f.fan_max) * 0.5;
    let h_conv = 10.0 + 90.0 * fan;
    for (i, l) in pl.layers.iter().enumerate() {
        if i + 1 >= pl.layers.len() {
            break;
        }
        let tau = rho * mp.cp * (l.h * 1e-3) / h_conv;
        let dt = e.layer_time.get(i + 1).copied().unwrap_or(0.0) * 0.5 + e.layer_time[i] * 0.5;
        let ti = t_env + (f.nozzle_temp - t_env) * (-dt / tau.max(1e-6)).exp();
        e.interface_temp.push(ti);
        let bi = match mp.tg {
            Some(tg) if f.nozzle_temp > tg => ((ti - tg) / (f.nozzle_temp - tg)).clamp(0.0, 1.0),
            _ => f64::NAN,
        };
        e.bond_index.push(bi);
    }
    if let Some(tg) = mp.tg {
        e.weak_interfaces = e.interface_temp.iter().filter(|&&t| t < tg).count();
    }
    e.assumptions.push(format!("Wärmemodell: dünne Platte mit Konvektion, h = {:.0} W/(m²K), Umgebung {:.0} °C; Wärmeleitung nach unten vernachlässigt (Unsicherheit ×2 auf die Zeitkonstante).", h_conv, t_env));
    // ---- warping ----
    if let (Some(tg), Some(cte)) = (mp.tg, mp.cte) {
        if let Some(l0) = pl.layers.first() {
            if let Some((lo, hi)) = poly::bbox(&l0.outline) {
                let len = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt();
                let dt = (tg - f.bed_temp.max(t_env)).max(0.0);
                let shrink = cte * dt * len;
                e.warp_shrink = Some(shrink);
                e.warp_range = Some((0.25 * shrink, shrink));
            }
        }
        e.assumptions.push("Verzug: freie Wärmeschrumpfung der ersten Schicht von Tg auf Betttemperatur; die Wölbung liegt erfahrungsgemäß bei 25–100 % davon.".into());
    } else {
        e.assumptions.push(format!("Verzug: für {} fehlen verlässliche Werkstoffdaten (Tg/Wärmeausdehnung) – keine Schätzung.", f.material.code()));
    }
    // ---- risks ----
    let mut risks = vec![];
    let r = &pl.support;
    if r.floating > 0 && !q.support {
        risks.push(Risk { name: "Frei schwebende Bereiche".into(), value: format!("{} ab Z {:.1} mm", r.floating, r.first_floating_z.unwrap_or(0.0)), level: 2, advice: "Stützen einschalten oder Teil drehen.".into() });
    }
    if r.needs_support() && !q.support {
        risks.push(Risk { name: "Überhänge ohne Stützen".into(), value: format!("{:.0} mm²", r.overhang_area), level: if r.overhang_area > 200.0 { 2 } else { 1 }, advice: "Stützen, Bogen-Überhänge oder eine andere Ausrichtung.".into() });
    }
    if let (Some(l0), Some(lt)) = (pl.layers.first(), pl.layers.last()) {
        if let Some((lo, hi)) = poly::bbox(&l0.outline) {
            let footprint = (hi[0] - lo[0]).min(hi[1] - lo[1]).max(0.1);
            let ratio = lt.z / footprint;
            risks.push(Risk {
                name: "Schlankheit (Höhe / kleinste Standbreite)".into(),
                value: format!("{:.1}", ratio),
                level: if ratio > 8.0 { 2 } else if ratio > 4.0 { 1 } else { 0 },
                advice: "Hohe, schmale Teile kippen oder schwingen: Rand (Brim) oder flacher legen.".into(),
            });
        }
    }
    if f.max_volumetric > 0.0 {
        let k = peak_flow / f.max_volumetric;
        risks.push(Risk {
            name: "Volumenstrom-Auslastung".into(),
            value: format!("{:.0} %", k.min(9.99) * 100.0),
            level: if k > 1.0 { 1 } else { 0 },
            advice: "Über 100 % begrenzt der Slicer die Geschwindigkeit automatisch.".into(),
        });
    }
    if let Some((_, w)) = e.warp_range {
        risks.push(Risk {
            name: "Verzug (Schätzung)".into(),
            value: format!("bis {:.2} mm", w),
            level: if w > 0.5 { 2 } else if w > 0.2 { 1 } else { 0 },
            advice: "Rand, beheizter Bauraum oder höhere Betttemperatur.".into(),
        });
    }
    if e.weak_interfaces > 0 {
        risks.push(Risk {
            name: "Kalte Schichtgrenzen (Schätzung)".into(),
            value: format!("{} von {}", e.weak_interfaces, e.interface_temp.len()),
            level: if e.weak_interfaces * 4 > e.interface_temp.len() { 1 } else { 0 },
            advice: "Lange Schichtzeiten: weniger Lüfter oder mehrere Teile gleichzeitig drucken.".into(),
        });
    }
    let short = e.layer_time.iter().filter(|&&t| t > 0.0 && t < f.slow_down_layer_time).count();
    if short > 0 {
        risks.push(Risk { name: "Sehr kurze Schichten".into(), value: format!("{}", short), level: 1, advice: "Werden automatisch verlangsamt (Mindest-Schichtzeit).".into() });
    }
    let _ = p;
    e.risks = risks;
    e
}

/// Result of the target-mass solver (G09).
#[derive(Clone, Debug, PartialEq)]
pub struct MassSolve {
    pub density: f64,
    pub mass: f64,
    pub iterations: usize,
    /// the target lies within what the walls and the density range allow
    pub feasible: bool,
}

fn mass_of(mesh: &Mesh, s: &Settings, prog: &Progress) -> Result<f64, String> {
    let pl = plan::plan_core(mesh, s, prog, None)?;
    let mut v = 0.0;
    for l in &pl.layers {
        for p in &l.paths {
            v += ir::path_volume(p, l.z);
        }
    }
    Ok(v * s.filament.flow_ratio / 1000.0 * s.filament.density)
}

/// Finds the sparse infill density whose part weighs `target_mass` (secant on the slicer
/// itself, at most six slices). Reports the residual and infeasible targets.
pub fn solve_target_mass(mesh: &Mesh, s: &Settings, prog: &Progress) -> Result<MassSolve, String> {
    let target = s.process.adv.target_mass;
    let mut lo_s = s.clone();
    lo_s.process.adv.target_mass = 0.0;
    let mut hi_s = lo_s.clone();
    lo_s.process.infill_density = 0.05;
    hi_s.process.infill_density = 0.95;
    let (d0, d1) = (0.05, 0.95);
    let m0 = mass_of(mesh, &lo_s, prog)?;
    let m1 = mass_of(mesh, &hi_s, prog)?;
    if target <= m0 {
        return Ok(MassSolve { density: d0, mass: m0, iterations: 2, feasible: (target - m0).abs() < 0.02 * target });
    }
    if target >= m1 {
        return Ok(MassSolve { density: d1, mass: m1, iterations: 2, feasible: (target - m1).abs() < 0.02 * target });
    }
    let (mut a, mut ma, mut b, mut mb) = (d0, m0, d1, m1);
    let mut best = (d0, m0);
    let mut it = 2;
    for _ in 0..4 {
        let d = (a + (target - ma) * (b - a) / (mb - ma).max(1e-9)).clamp(0.01, 0.99);
        let mut t = lo_s.clone();
        t.process.infill_density = d;
        let md = mass_of(mesh, &t, prog)?;
        it += 1;
        if (md - target).abs() < (best.1 - target).abs() {
            best = (d, md);
        }
        if (md - target).abs() < 0.005 * target {
            break;
        }
        if md < target {
            a = d;
            ma = md;
        } else {
            b = d;
            mb = md;
        }
    }
    Ok(MassSolve { density: best.0, mass: best.1, iterations: it, feasible: true })
}

/// One candidate orientation with its scores (lower total is better).
#[derive(Clone, Debug)]
pub struct Orientation {
    pub rotation: DMat3,
    /// facets that need support (mm², overhang steeper than the threshold, not on the bed)
    pub overhang: f64,
    pub height: f64,
    /// facets resting on the bed (mm²)
    pub contact: f64,
    /// gently sloped upper facets that show stair steps (mm²)
    pub staircase: f64,
    pub score: f64,
}

/// Weights of the orientation search.
#[derive(Clone, Copy, Debug)]
pub struct OrientWeights {
    pub support: f64,
    pub time: f64,
    pub surface: f64,
    pub stability: f64,
}

impl Default for OrientWeights {
    fn default() -> Self {
        OrientWeights { support: 1.0, time: 0.5, surface: 0.2, stability: 0.3 }
    }
}

/// Scores lay-flat faces and the 24 axis-aligned rotations, best first (G07). The first
/// entry with `overhang` ≈ 0 is a support-free orientation (B08); if none has, support-free
/// printing is not possible with these orientations and planar layers.
pub fn orientations(mesh: &Mesh, threshold_deg: f64, w: OrientWeights) -> Vec<Orientation> {
    let mut rots: Vec<DMat3> = vec![];
    for (n, _) in mesh.flat_faces().into_iter().take(12) {
        rots.push(crate::slicer::mesh::lay_flat_rotation(n));
    }
    let axes = [DVec3::X, DVec3::Y, DVec3::Z, -DVec3::X, -DVec3::Y, -DVec3::Z];
    for d in axes {
        let base = crate::slicer::mesh::lay_flat_rotation(d);
        for k in 0..4 {
            rots.push(DMat3::from_rotation_z(k as f64 * std::f64::consts::FRAC_PI_2) * base);
        }
    }
    let cos_t = (90.0 - threshold_deg).to_radians().cos();
    let mut out = vec![];
    for r in rots {
        let m = mesh.transformed(r);
        let (lo, hi) = m.bbox();
        let mut over = 0.0;
        let mut contact = 0.0;
        let mut stair = 0.0;
        for i in 0..m.t.len() {
            let [a, b, c] = m.tri(i);
            let cr = (b - a).cross(c - a);
            let area = cr.length() * 0.5;
            if area < 1e-12 {
                continue;
            }
            let n = cr / (2.0 * area);
            let zmin = a.z.min(b.z).min(c.z);
            let on_bed = (a.z - lo.z).abs() < 1e-3 && (b.z - lo.z).abs() < 1e-3 && (c.z - lo.z).abs() < 1e-3;
            if on_bed && n.z < -0.999 {
                contact += area;
            } else if n.z < -cos_t && zmin > lo.z + 1e-3 {
                over += area * (-n.z);
            } else if n.z > 0.0 && n.z < 0.996 && n.z > 0.9 {
                stair += area;
            }
        }
        let height = hi.z - lo.z;
        let diag = (hi - lo).length().max(1.0);
        let score = w.support * over / diag + w.time * height + w.surface * stair / diag - w.stability * contact.sqrt();
        out.push(Orientation { rotation: r, overhang: over, height, contact, staircase: stair, score });
    }
    out.sort_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_needs_no_support_flat() {
        let m = crate::slicer::advanced::fixtures::cube(10.0);
        let o = orientations(&m, 30.0, OrientWeights::default());
        assert!(o[0].overhang < 1e-6);
        assert!((o[0].height - 10.0).abs() < 1e-6);
        assert!(o[0].contact > 99.0);
    }
}
