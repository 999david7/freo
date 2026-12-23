//! Warped layers: curved layers (A02, C09), conical layers (B01, I05) and belt printing (B09)
//! share one mechanism. The part is mapped into a "slicing space" in which the wanted layer
//! surfaces are horizontal planes, sliced and planned with the ordinary planar pipeline, and
//! every tool path is mapped back point by point.
//!
//! - Conical (Wüthrich et al. 2021, "A Novel Slicing Strategy to Print Overhangs without
//!   Support Material", Applied Sciences 11(18) 8760): layer surfaces z = c + r·tan(α)
//!   around an axis; z' = z − r·tan(α).
//! - Curved (Llewellyn-Jones, Allen, Trask 2016, "Curved Layer Fused Filament Fabrication
//!   Using Automated Toolpath Generation", 3D Printing and Additive Manufacturing 3(4)):
//!   layers interpolate between the flat bed and the (smoothed) top surface H(x, y):
//!   z' = z·Zref / H(x, y). Layers get thinner where the part is lower, never below half the
//!   nominal height; H is smoothed until its slope is within `warp_max_slope`.
//! - Belt: an affine shear into the machine frame of a gantry tilted by θ over the belt:
//!   X = x, Y = z / sin θ, Z = y − z / tan θ. Output stays in machine coordinates.
//!
//! The nonlinear maps need a fine mesh: edges are split until no edge is longer than the
//! refinement step (conforming red-green bisection, no cracks). After mapping back, the result
//! is validated: no point below the bed, every segment within the slope limit, and a
//! deposition simulation in print order checks the head envelope against everything printed
//! before. Any failure rejects the slice with the location; nothing is clipped silently.

use super::field::{Deposit, HeightField};
use super::ir::{densify, Source};
use super::settings::WarpMode;
use crate::slicer::config::Settings;
use crate::slicer::mesh::Mesh;
use crate::slicer::plan::Layer;
use glam::DVec3;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum Warp {
    Conical { tan: f64, c: [f64; 2], shift: f64 },
    Curved { hf: HeightField, zref: f64 },
    Belt { sin: f64, cos: f64, shift: f64 },
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub mode: String,
    pub refined_triangles: usize,
    pub max_slope: f64,
    pub min_z: f64,
    pub checked_points: usize,
    pub notes: Vec<String>,
}

impl Warp {
    /// Builds the warp of the settings for a placed mesh. Errors explain why it cannot run.
    pub fn build(mesh: &Mesh, s: &Settings) -> Result<Option<Warp>, String> {
        let a = &s.process.adv;
        let (lo, hi) = mesh.bbox();
        match a.warp {
            WarpMode::Planar => Ok(None),
            WarpMode::Conical => {
                let tan = a.cone_angle.to_radians().tan();
                let c = a.cone_center.unwrap_or([(lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0]);
                let shift = -mesh.v.iter().map(|p| p.z - ((p.x - c[0]).hypot(p.y - c[1])) * tan).fold(f64::INFINITY, f64::min).min(0.0);
                Ok(Some(Warp::Conical { tan, c, shift }))
            }
            WarpMode::Curved => {
                let base = HeightField::top(mesh, 0.5, 1_000_000);
                let mut hf = base.clone();
                let mut r = 0;
                while hf.max_slope_deg() > a.warp_max_slope && r < 40 {
                    r += 1;
                    hf = base.smoothed(r);
                }
                if hf.max_slope_deg() > a.warp_max_slope + 0.5 {
                    return Err(format!("Gekrümmte Schichten: die Oberseite ist auch geglättet steiler als {:.0}° – Teil drehen oder den Winkel erhöhen.", a.warp_max_slope));
                }
                let zref = hf.z.iter().cloned().filter(|v| v.is_finite()).fold(0.0, f64::max);
                if zref <= s.process.first_layer_height * 2.0 {
                    return Err("Gekrümmte Schichten: das Teil ist zu flach.".into());
                }
                // never thinner than half a layer
                for v in hf.z.iter_mut() {
                    if v.is_finite() {
                        *v = v.max(zref * 0.5);
                    }
                }
                Ok(Some(Warp::Curved { hf, zref }))
            }
            WarpMode::Belt => {
                let th = s.printer.caps.belt_angle.to_radians();
                if !(10f64.to_radians()..=80f64.to_radians()).contains(&th) {
                    return Err("Förderband: Brückenwinkel zwischen 10° und 80°.".into());
                }
                let (sin, cos) = th.sin_cos();
                let shift = -mesh.v.iter().map(|p| p.y - p.z * cos / sin).fold(f64::INFINITY, f64::min);
                Ok(Some(Warp::Belt { sin, cos, shift }))
            }
        }
    }
    /// Part point → slicing space.
    pub fn forward(&self, p: DVec3) -> DVec3 {
        match self {
            Warp::Conical { tan, c, shift } => DVec3::new(p.x, p.y, p.z - (p.x - c[0]).hypot(p.y - c[1]) * tan + shift),
            Warp::Curved { hf, zref } => {
                let h = hf.sample([p.x, p.y]);
                let h = if h.is_finite() && h > 1e-6 { h } else { *zref };
                DVec3::new(p.x, p.y, p.z * zref / h)
            }
            Warp::Belt { sin, cos, shift } => DVec3::new(p.x, p.z / sin, p.y - p.z * cos / sin + shift),
        }
    }
    /// Machine Z of a slicing-space point (conical and curved; belt output is already in
    /// machine coordinates).
    pub fn inverse_z(&self, x: f64, y: f64, zs: f64) -> f64 {
        match self {
            Warp::Conical { tan, c, shift } => zs - shift + (x - c[0]).hypot(y - c[1]) * tan,
            Warp::Curved { hf, zref } => {
                let h = hf.sample([x, y]);
                let h = if h.is_finite() && h > 1e-6 { h } else { *zref };
                zs * h / zref
            }
            Warp::Belt { .. } => zs,
        }
    }
    /// Local layer thickness factor ∂z/∂z'.
    pub fn thickness(&self, x: f64, y: f64) -> f64 {
        match self {
            Warp::Conical { .. } => 1.0,
            Warp::Curved { hf, zref } => {
                let h = hf.sample([x, y]);
                if h.is_finite() && h > 1e-6 {
                    h / zref
                } else {
                    1.0
                }
            }
            // perpendicular thickness of a belt layer
            Warp::Belt { sin, .. } => *sin,
        }
    }
    pub fn is_belt(&self) -> bool {
        matches!(self, Warp::Belt { .. })
    }
}

/// Splits every edge longer than `step` (conforming, no T-junctions) until none is left or the
/// triangle budget is reached. Returns the mesh and whether it fully converged.
pub fn refine(mesh: &Mesh, step: f64, budget: usize) -> (Mesh, bool) {
    let mut m = mesh.clone();
    for _ in 0..24 {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut new_v = m.v.clone();
        let key = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
        for t in &m.t {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if m.v[a as usize].distance(m.v[b as usize]) > step {
                    mid.entry(key(a, b)).or_insert_with(|| {
                        new_v.push((m.v[a as usize] + m.v[b as usize]) * 0.5);
                        (new_v.len() - 1) as u32
                    });
                }
            }
        }
        if mid.is_empty() {
            return (m, true);
        }
        let mut nt = Vec::with_capacity(m.t.len() * 2);
        for t in &m.t {
            let [a, b, c] = *t;
            let ab = mid.get(&key(a, b)).copied();
            let bc = mid.get(&key(b, c)).copied();
            let ca = mid.get(&key(c, a)).copied();
            match (ab, bc, ca) {
                (None, None, None) => nt.push([a, b, c]),
                (Some(x), None, None) => {
                    nt.push([a, x, c]);
                    nt.push([x, b, c]);
                }
                (None, Some(x), None) => {
                    nt.push([b, x, a]);
                    nt.push([x, c, a]);
                }
                (None, None, Some(x)) => {
                    nt.push([c, x, b]);
                    nt.push([x, a, b]);
                }
                (Some(x), Some(y), None) => {
                    nt.push([x, b, y]);
                    nt.push([a, x, y]);
                    nt.push([a, y, c]);
                }
                (None, Some(x), Some(y)) => {
                    nt.push([x, c, y]);
                    nt.push([b, x, y]);
                    nt.push([b, y, a]);
                }
                (Some(y), None, Some(x)) => {
                    nt.push([x, a, y]);
                    nt.push([c, x, y]);
                    nt.push([c, y, b]);
                }
                (Some(x), Some(y), Some(z)) => {
                    nt.push([a, x, z]);
                    nt.push([x, b, y]);
                    nt.push([z, y, c]);
                    nt.push([x, y, z]);
                }
            }
        }
        if nt.len() > budget {
            return (m, false);
        }
        m = Mesh { v: new_v, t: nt };
    }
    (m, false)
}

/// The mesh in slicing space (refined first for the nonlinear warps).
pub fn warp_mesh(mesh: &Mesh, w: &Warp, rep: &mut Report) -> Mesh {
    let src = if w.is_belt() {
        mesh.clone()
    } else {
        let (lo, hi) = mesh.bbox();
        let diag = (hi - lo).length();
        let step = (diag / 150.0).clamp(0.5, 2.0);
        let (m, ok) = refine(mesh, step, 3_000_000);
        if !ok {
            rep.notes.push(format!("Netz nur teilweise verfeinert ({} Dreiecke): die Schichtform weicht an langen Kanten bis zu einigen Zehntel mm ab.", m.t.len()));
        }
        m
    };
    rep.refined_triangles = src.t.len();
    Mesh { v: src.v.iter().map(|p| w.forward(*p)).collect(), t: src.t.clone() }
}

/// Maps planned layers back to machine space and validates them. Errors reject the slice.
pub fn unwarp(layers: &mut [Layer], w: &Warp, s: &Settings, rep: &mut Report) -> Result<(), String> {
    let caps = &s.printer.caps;
    let a = &s.process.adv;
    rep.min_z = f64::INFINITY;
    if let Warp::Belt { sin, .. } = w {
        rep.mode = "Förderband".into();
        // machine coordinates already; beads are thinner across the tilted layer
        for l in layers.iter_mut() {
            for p in l.paths.iter_mut() {
                p.height *= sin;
                p.ext.source = Source::Warped;
            }
        }
        rep.min_z = 0.0;
        return Ok(());
    }
    rep.mode = match w {
        Warp::Conical { .. } => "Konisch".into(),
        _ => "Gekrümmt".into(),
    };
    let max_tan = (a.warp_max_slope + 0.5).to_radians().tan();
    let mut too_steep = 0usize;
    let mut steep_at = None;
    for l in layers.iter_mut() {
        let lz = l.z;
        for p in l.paths.iter_mut() {
            p.spiral = false;
            densify(p, 0.5);
            let n = p.pts.len();
            let zs: Vec<f64> = (0..n).map(|i| w.inverse_z(p.pts[i][0], p.pts[i][1], if p.ext.z.len() == n { p.ext.z[i] } else { lz })).collect();
            let hs: Vec<f64> = (0..n).map(|i| p.height * w.thickness(p.pts[i][0], p.pts[i][1])).collect();
            for i in 1..n {
                let d = crate::slicer::poly::dist(p.pts[i - 1], p.pts[i]);
                if d > 1e-6 {
                    let sl = (zs[i] - zs[i - 1]).abs() / d;
                    rep.max_slope = rep.max_slope.max(sl.atan().to_degrees());
                    if sl > max_tan && d > 0.2 {
                        too_steep += 1;
                        steep_at.get_or_insert([p.pts[i][0], p.pts[i][1], zs[i]]);
                    }
                }
            }
            for &z in &zs {
                rep.min_z = rep.min_z.min(z);
            }
            p.ext.z = zs;
            if matches!(w, Warp::Curved { .. }) {
                p.ext.h = hs;
            }
            p.ext.source = Source::Warped;
        }
    }
    if too_steep > 0 {
        let at = steep_at.unwrap();
        return Err(format!(
            "{}e Schichten: {} Abschnitte sind steiler als {:.0}° (z. B. bei X {:.1} Y {:.1} Z {:.1}). Kegelwinkel verkleinern oder den Grenzwinkel prüfen.",
            rep.mode, too_steep, a.warp_max_slope, at[0], at[1], at[2]
        ));
    }
    if rep.min_z < s.process.first_layer_height * 0.4 - 1e-6 {
        return Err(format!("{}e Schichten: Bahnen reichen unter das Druckbett (Z {:.2} mm).", rep.mode, rep.min_z));
    }
    // deposition simulation: the head may not touch anything printed before
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for l in layers.iter() {
        for p in &l.paths {
            for q in &p.pts {
                lo = [lo[0].min(q[0]), lo[1].min(q[1])];
                hi = [hi[0].max(q[0]), hi[1].max(q[1])];
            }
        }
    }
    if !lo[0].is_finite() {
        return Ok(());
    }
    let mut dep = Deposit::new(lo, hi, 0.75, caps.head_radius + 1.0);
    for l in layers.iter() {
        for p in &l.paths {
            let smp = super::ir::samples(p, l.z);
            let mut since = f64::INFINITY;
            for k in 0..smp.len() {
                if k > 0 {
                    since += super::ir::dist3(smp[k - 1].p, smp[k].p);
                }
                if since >= 1.5 {
                    since = 0.0;
                    rep.checked_points += 1;
                    let ex = dep.intrusion(smp[k].p, caps, p.width * 1.5);
                    if ex > 0.1 {
                        let q = smp[k].p;
                        return Err(format!(
                            "{}e Schichten: Kollision des Druckkopfs bei X {:.1} Y {:.1} Z {:.1} ({:.2} mm in gedrucktes Material). Längere Düse, kleinerer Winkel oder Mehrachs-Maschine nötig.",
                            rep.mode, q[0], q[1], q[2], ex
                        ));
                    }
                }
            }
            for k in 1..smp.len() {
                dep.add_segment(smp[k - 1].p, smp[k].p, smp[k].w * 0.5);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refinement_is_conforming() {
        let m = crate::slicer::advanced::fixtures::cube(10.0);
        let (r, ok) = refine(&m, 2.0, 1_000_000);
        assert!(ok);
        // every edge appears exactly twice in opposite directions (closed 2-manifold)
        let mut e: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &r.t {
            for k in 0..3 {
                *e.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        for (&(a, b), &c) in &e {
            assert_eq!(c, 1);
            assert_eq!(e.get(&(b, a)), Some(&1), "open edge {} {}", a, b);
        }
        assert!((r.volume() - 1000.0).abs() < 1e-6);
        for t in &r.t {
            for k in 0..3 {
                assert!(r.v[t[k] as usize].distance(r.v[t[(k + 1) % 3] as usize]) <= 2.0 + 1e-9);
            }
        }
    }

    #[test]
    fn conical_round_trip() {
        let w = Warp::Conical { tan: (-15f64).to_radians().tan(), c: [5.0, 5.0], shift: 0.0 };
        for p in [DVec3::new(0.0, 0.0, 3.0), DVec3::new(9.0, 2.0, 7.5)] {
            let f = w.forward(p);
            assert!((w.inverse_z(f.x, f.y, f.z) - p.z).abs() < 1e-12);
        }
    }

    #[test]
    fn belt_shear_maps_layers_to_tilted_planes() {
        let (sin, cos) = 45f64.to_radians().sin_cos();
        let w = Warp::Belt { sin, cos, shift: 0.0 };
        // two points on one tilted layer plane (y − z/tanθ = const) have equal machine Z
        let a = w.forward(DVec3::new(0.0, 10.0, 0.0));
        let b = w.forward(DVec3::new(0.0, 15.0, 5.0));
        assert!((a.z - b.z).abs() < 1e-12);
        assert!((b.y - 5.0 / sin).abs() < 1e-12);
    }
}
