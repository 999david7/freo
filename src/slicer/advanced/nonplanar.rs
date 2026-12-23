//! Non-planar top surfaces (A01), hybrid planar/conformal partitioning (A11), conformal
//! ironing (B04) and the height-field stage of full non-planar printing (I01).
//!
//! Method (after Ahlers, Wasserfall, Hendrich, Zhang 2019, "3D Printing of Nonplanar Layers
//! for Smooth Surface Generation", IEEE CASE): the part's upper surface is rasterised into a
//! height field H(x, y). Connected regions whose slope stays below `np_max_angle` and that
//! contain sloped cells become conformal regions. In such a region the planar layers stop
//! `np_shells` layer heights below the surface; the last `np_shells` shells follow
//! z = H(x, y) − j·h instead. The lowest shell absorbs the stair step left by the planar
//! layers below it with a per-point bead height (the volume stays exact). Under the shells a
//! band of planar layers is printed solid so the shells rest on solid material.
//!
//! A region is printed after the planar layer that reaches its highest point. Before it is
//! accepted, a conservative collision test runs: at every sample point of every shell the
//! head envelope (machine::MachineCaps) is checked against the highest material that can be
//! there at that moment (the final surface, capped at the current layer height). Regions
//! that fail are not printed conformally; this is reported per region, never silently.
//!
//! Limits of this bounded implementation: only upper surfaces seen from above (height
//! fields); no folds or undercuts; walls inside a conformal region are replaced by the shell's
//! own perimeter; support material is not part of the collision test (support is never
//! taller than the part's surface above it).

use super::field::{components, mask_to_shapes, HeightField};
use super::ir::{densify, PathExt, Source};
use crate::slicer::config::{bead_area, Settings};
use crate::slicer::infill;
use crate::slicer::mesh::Mesh;
use crate::slicer::plan::{Layer, Path, Role};
use crate::slicer::poly::{self, Pt, Shapes};

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// regions that were candidates (gently sloped upper surfaces)
    pub candidates: usize,
    pub accepted: usize,
    /// conformal area printed (mm², projected)
    pub area: f64,
    /// steepest conformal slope printed (degrees)
    pub max_slope: f64,
    /// why regions stayed planar
    pub rejected: Vec<String>,
    /// planar paths clipped away and conformal paths added
    pub paths_added: usize,
}

struct Region {
    cells: Vec<usize>,
    #[allow(dead_code)]
    zmax: f64,
    zmin: f64,
    layer: usize,
    shapes: Shapes,
}

/// Replaces the top of gently sloped upper surfaces with conformal shells. `layers` must be
/// the planned planar layers of `mesh` (same coordinates).
pub fn apply(layers: &mut [Layer], mesh: &Mesh, s: &Settings) -> Report {
    let mut rep = Report::default();
    let (p, f, q) = (&s.printer, &s.filament, &s.process);
    let a = &q.adv;
    if layers.len() < 2 {
        return rep;
    }
    let h = q.layer_height;
    let k = a.np_shells.max(1) as usize;
    let tw = q.top_width;
    let ts = q.spacing(tw, h);
    let cell = (p.nozzle * 0.5).clamp(0.2, 0.5);
    let hf = HeightField::top(mesh, cell, 2_000_000);
    let g = hf.g.clone();
    let cos_max = a.np_max_angle.to_radians().cos();
    let cos_flat = 1.5f64.to_radians().cos();
    let eligible: Vec<bool> = (0..g.len()).map(|c| hf.z[c].is_finite() && hf.nz[c] >= cos_max).collect();
    let (id, n) = components(&g, &eligible);
    let mut regions: Vec<Region> = vec![];
    let mut cells_of: Vec<Vec<usize>> = vec![vec![]; n];
    for c in 0..g.len() {
        if id[c] != usize::MAX {
            cells_of[id[c]].push(c);
        }
    }
    let cell_area = g.cell * g.cell;
    let zs: Vec<f64> = layers.iter().map(|l| l.z).collect();
    for cells in cells_of {
        let sloped = cells.iter().filter(|&&c| hf.nz[c] < cos_flat).count();
        if (sloped as f64) * cell_area < 4.0 || (cells.len() as f64) * cell_area < tw * tw * 16.0 {
            continue;
        }
        rep.candidates += 1;
        let zmax = cells.iter().map(|&c| hf.z[c]).fold(f64::NEG_INFINITY, f64::max);
        let zmin = cells.iter().map(|&c| hf.z[c]).fold(f64::INFINITY, f64::min);
        let layer = zs.iter().position(|&z| z >= zmax - 1e-6).unwrap_or(zs.len() - 1);
        let mut mask = vec![false; g.len()];
        for &c in &cells {
            mask[c] = true;
        }
        let shapes = poly::open(&mask_to_shapes(&g, &mask), tw * 0.5);
        let centre = {
            let pts: Vec<Pt> = cells.iter().map(|&c| g.centre(c % g.nx, c / g.nx)).collect();
            let n = pts.len().max(1) as f64;
            [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n]
        };
        if shapes.is_empty() {
            rep.rejected.push(format!("Fläche bei ({:.1}, {:.1}) ist schmaler als eine Linie – bleibt planar.", centre[0], centre[1]));
            continue;
        }
        if zmax - zmin < h * 0.5 {
            continue; // nearly flat: planar layers already follow it
        }
        // conservative head collision test
        let in_region: std::collections::HashSet<usize> = cells.iter().cloned().collect();
        let z_layer = zs[layer];
        let r_cells = (p.caps.head_radius / g.cell).ceil() as isize;
        let stride = ((1.0 / g.cell).round() as usize).max(1);
        let mut worst: Option<(f64, Pt, f64)> = None;
        'outer: for (ci, &c) in cells.iter().enumerate() {
            if ci % stride != 0 {
                continue;
            }
            let (i, j) = ((c % g.nx) as isize, (c / g.nx) as isize);
            let pc = g.centre(i as usize, j as usize);
            for shell in 0..k {
                let zp = hf.z[c] - shell as f64 * h;
                for dj in -r_cells..=r_cells {
                    for di in -r_cells..=r_cells {
                        let (ii, jj) = (i + di, j + dj);
                        if ii < 0 || jj < 0 || ii >= g.nx as isize || jj >= g.ny as isize {
                            continue;
                        }
                        let qc = jj as usize * g.nx + ii as usize;
                        let hq = hf.z[qc];
                        if !hq.is_finite() {
                            continue;
                        }
                        let dep = if in_region.contains(&qc) { hq - (shell as f64 + 0.5) * h } else { hq.min(z_layer) };
                        let rise = dep - zp;
                        if rise <= 0.0 {
                            continue;
                        }
                        let qp = g.centre(ii as usize, jj as usize);
                        let d = poly::dist(pc, qp);
                        let excess = rise - p.caps.head_clearance(d);
                        if excess > 0.05 && worst.is_none_or(|w| excess > w.0) {
                            worst = Some((excess, pc, zp));
                            if excess > 1.0 {
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }
        if let Some((ex, at, z)) = worst {
            rep.rejected.push(format!(
                "Nicht-planare Fläche bei ({:.1}, {:.1}, Z {:.1}) bleibt planar: der Druckkopf würde {:.2} mm in bereits gedrucktes Material fahren (Düsenlänge {:.1} mm, Flanke {:.0}°).",
                at[0], at[1], z, ex, p.caps.nozzle_length, p.caps.flank_angle
            ));
            continue;
        }
        regions.push(Region { cells, zmax, zmin, layer, shapes });
    }
    if regions.is_empty() {
        return rep;
    }
    // per cell: which region, top of the highest planar layer kept there
    let mut region_of = vec![usize::MAX; g.len()];
    for (ri, r) in regions.iter().enumerate() {
        for &c in &r.cells {
            region_of[c] = ri;
        }
    }
    let mut zp = vec![0.0f64; g.len()];
    for (ri, r) in regions.iter().enumerate() {
        let _ = ri;
        for &c in &r.cells {
            let lim = hf.z[c] - k as f64 * h;
            let mut best = 0.0;
            for l in layers.iter() {
                if l.z <= lim + 0.5 * l.h + 1e-9 {
                    best = l.z;
                } else {
                    break;
                }
            }
            zp[c] = best;
        }
    }
    let solid_band = q.top_layers.clamp(1, 3) as f64;
    let zmin_all = regions.iter().map(|r| r.zmin).fold(f64::INFINITY, f64::min);
    let last = regions.iter().map(|r| r.layer).max().unwrap_or(0);
    let sw = q.solid_width;
    // ---- planar layers: clip the shell zone away, make the band under it solid ----
    for li in 0..=last.min(layers.len() - 1) {
        let (zi, hi) = (layers[li].z, layers[li].h);
        if zi < zmin_all - (k as f64 + solid_band + 1.0) * h {
            continue;
        }
        let mut remove = vec![false; g.len()];
        let mut solid = vec![false; g.len()];
        let mut any = false;
        for c in 0..g.len() {
            let ri = region_of[c];
            if ri == usize::MAX || li > regions[ri].layer {
                continue;
            }
            let hz = hf.z[c];
            if zi > hz - k as f64 * h + 0.5 * hi + 1e-9 {
                remove[c] = true;
                any = true;
            } else if zi > hz - (k as f64 + solid_band) * h {
                solid[c] = true;
                any = true;
            }
        }
        if !any {
            continue;
        }
        let rem = mask_to_shapes(&g, &remove);
        let sol = poly::diff(&mask_to_shapes(&g, &solid), &rem);
        let layer = &mut layers[li];
        let mut kept: Vec<Path> = Vec::with_capacity(layer.paths.len());
        for pth in layer.paths.drain(..) {
            if matches!(pth.role, Role::Skirt | Role::Brim | Role::Support | Role::SupportInterface) || !pth.ext.is_plain() || pth.spiral {
                kept.push(pth);
                continue;
            }
            let mut ring = pth.pts.clone();
            if pth.closed {
                ring.push(pth.pts[0]);
            }
            let mut pieces = if rem.is_empty() { vec![ring] } else { poly::clip_lines_rule(&[ring], &rem, true) };
            if pth.role == Role::SparseInfill && !sol.is_empty() {
                pieces = poly::clip_lines_rule(&pieces, &sol, true);
            }
            let untouched = pieces.len() == 1 && pieces[0].len() == pth.pts.len() + usize::from(pth.closed);
            if untouched {
                kept.push(pth);
                continue;
            }
            for pc in pieces {
                if poly::polyline_len(&pc) > pth.width * 0.5 && pc.len() >= 2 {
                    kept.push(Path { pts: pc, closed: false, ..pth.clone() });
                }
            }
        }
        // solid band under the shells
        if !sol.is_empty() && !layer.inner.is_empty() {
            let ss = q.spacing(sw, hi);
            let region = poly::offset(&poly::inter(&sol, &layer.inner), -ss * 0.5);
            let angle = q.infill_angle + if li % 2 == 1 { 90.0 } else { 0.0 };
            let v = speed(q.solid_speed, f.max_volumetric, sw, hi, p.max_speed);
            for l in infill::monotonic_order(infill::parallel_centred(&region, angle, ss), angle) {
                if l.len() >= 2 {
                    kept.push(Path { role: Role::InternalSolid, pts: l, closed: false, width: sw, height: hi, flow: 1.0, speed: v, accel: q.default_accel.min(p.max_accel), spiral: false, ext: PathExt::default() });
                }
            }
        }
        layer.paths = kept;
    }
    // ---- conformal shells ----
    let max_tan = a.np_max_angle.to_radians().tan();
    let zp_at = |pt: Pt| -> f64 {
        match g.index(pt) {
            Some((i, j)) if region_of[j * g.nx + i] != usize::MAX => zp[j * g.nx + i],
            _ => f64::NAN,
        }
    };
    for r in &regions {
        let centre = poly::offset(&r.shapes, -tw * 0.5);
        if centre.is_empty() {
            continue;
        }
        let mut out: Vec<Path> = vec![];
        for shell in (0..k).rev() {
            let role = if shell == 0 { Role::TopSurface } else { Role::InternalSolid };
            let v = speed(if shell == 0 { q.top_speed } else { q.solid_speed }, f.max_volumetric, tw, h, p.max_speed);
            let mut lines: Vec<(Vec<Pt>, bool)> = vec![];
            for sh in &centre {
                for c in sh {
                    if c.len() >= 3 {
                        lines.push((c.clone(), true));
                    }
                }
            }
            let inner = poly::offset(&centre, -ts);
            let angle = 45.0 + 90.0 * shell as f64;
            for l in infill::monotonic_order(infill::parallel_centred(&inner, angle, ts), angle) {
                lines.push((l, false));
            }
            for (pts, closed) in lines {
                let mut pth = Path { role, pts, closed, width: tw, height: h, flow: 1.0, speed: v, accel: q.top_accel.min(p.max_accel), spiral: false, ext: PathExt { source: Source::NonPlanar, ..Default::default() } };
                if closed {
                    super::ir::open_closed(&mut pth);
                }
                densify(&mut pth, 0.5);
                let bottom = shell + 1 == k;
                for piece in conform(&pth, &hf, shell as f64 * h, h, bottom, &zp_at, max_tan) {
                    rep.max_slope = rep.max_slope.max(max_seg_slope(&piece));
                    out.push(piece);
                }
            }
        }
        if a.np_ironing {
            let sp = q.ironing_spacing.max(0.05);
            let ir = poly::offset(&centre, -sp);
            for l in infill::parallel_centred(&ir, 135.0, sp) {
                let mut pth = Path { role: Role::Ironing, pts: l, closed: false, width: tw, height: h, flow: q.ironing_flow, speed: q.ironing_speed.min(p.max_speed), accel: q.top_accel.min(p.max_accel), spiral: false, ext: PathExt { source: Source::NonPlanar, ..Default::default() } };
                densify(&mut pth, 0.5);
                for piece in conform(&pth, &hf, 0.0, h, false, &zp_at, max_tan) {
                    out.push(piece);
                }
            }
        }
        rep.accepted += 1;
        rep.area += poly::area(&r.shapes);
        rep.paths_added += out.len();
        layers[r.layer].paths.extend(out);
    }
    rep
}

fn speed(v: f64, mvs: f64, w: f64, h: f64, vmax: f64) -> f64 {
    let a = bead_area(w, h);
    let mut s = v;
    if mvs > 0.0 && a > 0.0 {
        s = s.min(mvs / a);
    }
    s.min(vmax).max(1.0)
}

fn max_seg_slope(p: &Path) -> f64 {
    let mut m: f64 = 0.0;
    for i in 1..p.pts.len() {
        let l = poly::dist(p.pts[i - 1], p.pts[i]);
        if l > 1e-9 {
            m = m.max(((p.ext.z[i] - p.ext.z[i - 1]).abs() / l).atan().to_degrees());
        }
    }
    m
}

/// Lifts a densified planar path onto the surface (z = H − depth). The bottom shell's bead
/// height fills down to the planar layers. Splits where the surface is missing or a segment
/// would be steeper than allowed.
fn conform(pth: &Path, hf: &HeightField, depth: f64, h: f64, bottom: bool, zp_at: &dyn Fn(Pt) -> f64, max_tan: f64) -> Vec<Path> {
    let mut out = vec![];
    let mut cur: Option<Path> = None;
    let flush = |cur: &mut Option<Path>, out: &mut Vec<Path>| {
        if let Some(c) = cur.take() {
            if c.pts.len() >= 2 && poly::polyline_len(&c.pts) > c.width {
                out.push(c);
            }
        }
    };
    for (i, &pt) in pth.pts.iter().enumerate() {
        let hz = hf.sample(pt);
        if !hz.is_finite() {
            flush(&mut cur, &mut out);
            continue;
        }
        let z = hz - depth;
        let mut bh = h;
        if bottom {
            let base = zp_at(pt);
            bh = if base.is_finite() { (z - base).clamp(0.3 * h, 2.0 * h) } else { h };
        }
        let fl = pth.ext.flow.get(i).copied().unwrap_or(1.0);
        if let Some(c) = cur.as_mut() {
            let last = *c.pts.last().unwrap();
            let lz = *c.ext.z.last().unwrap();
            let d = poly::dist(last, pt);
            if d > 1e-9 && (z - lz).abs() / d > max_tan * 1.6 + 0.05 {
                flush(&mut cur, &mut out);
            }
        }
        let c = cur.get_or_insert_with(|| Path { pts: vec![], closed: false, ext: PathExt { source: Source::NonPlanar, tool: pth.ext.tool, ..Default::default() }, ..pth.clone() });
        c.pts.push(pt);
        c.ext.z.push(z);
        c.ext.h.push(bh);
        c.ext.flow.push(fl);
    }
    flush(&mut cur, &mut out);
    out
}
