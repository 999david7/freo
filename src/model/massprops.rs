//! Mass properties on the true surfaces.
//!
//! The regenerated solid is a polygon mesh, so integrating over its facets misses the thin
//! slivers between a curved surface and its chords (≈ 0.1 % of a cylinder's volume at the
//! default tessellation). Faces whose polygons lie on a known exact surface (planes, cylinders,
//! cones, spheres, tori from the B-rep builders) are integrated on that surface instead: each
//! facet is mapped to the surface's (u, v) parameters and its patch integrated there. Planar
//! facets next to curved ones get the circular segment between their chord and the true arc
//! added (or removed), so the boundary stays closed and the divergence theorem stays exact.

use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use crate::kernel::quadrature::GaussRule;
use crate::kernel::topology::BODY_SHIFT;
use crate::model::regen::RegenResult;
use crate::model::step_export::{surface_distance, surface_tol};
use std::collections::HashMap;

/// Volume integrals of the solid about the world origin.
#[derive(Clone, Copy, Debug, Default)]
pub struct Integrals {
    pub volume: f64,
    /// ∫ x, ∫ y, ∫ z
    pub first: V3,
    /// ∫ x², y², z², xy, yz, zx
    pub second: [f64; 6],
    pub area: f64,
    /// polygons integrated on exact curved surfaces
    pub exact_polys: usize,
}

/// The fields whose fluxes give ∫1, ∫x, ∫y, ∫z, ∫x², ∫y², ∫z², ∫xy, ∫yz, ∫zx (q relative to the
/// reference point; n not normalised).
fn fields(q: V3, n: V3) -> [f64; 10] {
    let (x, y, z) = (q.x, q.y, q.z);
    [
        q.dot(n) / 3.0,
        x * x / 2.0 * n.x,
        y * y / 2.0 * n.y,
        z * z / 2.0 * n.z,
        x * x * x / 3.0 * n.x,
        y * y * y / 3.0 * n.y,
        z * z * z / 3.0 * n.z,
        x * x * y / 2.0 * n.x,
        y * y * z / 2.0 * n.y,
        z * z * x / 2.0 * n.z,
    ]
}

fn add(acc: &mut [f64; 11], v: [f64; 10], w: f64, area: f64) {
    for k in 0..10 {
        acc[k] += v[k] * w;
    }
    acc[10] += area;
}

/// Whether a surface is curved (planes are integrated on their facets, which are exact).
fn curved(s: &Surface) -> bool {
    matches!(s, Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. })
}

/// The integrals of the regenerated solid, on the exact surfaces where known; None when the
/// model has no exact curved faces (the facet formulas are then already exact).
pub fn exact_integrals(r: &RegenResult) -> Option<Integrals> {
    let t = &r.topo;
    let pos = &t.positions;
    let scale = t.bbox.diagonal().max(1.0);
    let mask = (1u32 << BODY_SHIFT) - 1;
    // tags whose every polygon lies on its exact curved surface
    let mut ok: HashMap<u32, bool> = HashMap::new();
    for (i, p) in t.polys.iter().enumerate() {
        let tag = t.tags[i];
        let Some(s) = r.exact_surfaces.get(&(tag & mask)) else { continue };
        if !curved(s) {
            continue;
        }
        let tol = surface_tol(s, scale);
        let on = p.iter().all(|&v| surface_distance(s, pos[v]).is_some_and(|d| d <= tol));
        *ok.entry(tag).or_insert(true) &= on;
    }
    let surf_of = |i: usize| -> Option<&Surface> {
        let tag = t.tags[i];
        if ok.get(&tag) == Some(&true) {
            r.exact_surfaces.get(&(tag & mask))
        } else {
            None
        }
    };
    if !(0..t.polys.len()).any(|i| surf_of(i).is_some()) {
        return None;
    }
    // directed edges → polygon, for the neighbours of planar facets
    let mut owner: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, p) in t.polys.iter().enumerate() {
        for k in 0..p.len() {
            owner.insert((p[k], p[(k + 1) % p.len()]), i);
        }
    }
    let c0 = (t.bbox.min + t.bbox.max) * 0.5;
    let g = GaussRule::cached(6);
    let mut acc = [0.0f64; 11];
    let mut exact_polys = 0;
    for (i, p) in t.polys.iter().enumerate() {
        if p.len() < 3 {
            continue;
        }
        let n_out = t.planes[i].n;
        match surf_of(i) {
            Some(s) => {
                exact_polys += 1;
                integrate_curved(s, p.iter().map(|&v| pos[v]).collect(), n_out, c0, &g, &mut acc);
            }
            None => {
                // the facet itself (fan triangles; degree ≤ 3 integrands, so the rule is exact)
                for k in 1..p.len() - 1 {
                    let (a, b, c) = (pos[p[0]], pos[p[k]], pos[p[k + 1]]);
                    let nn = (b - a).cross(c - a); // |nn| = 2·area
                    let area = nn.length() * 0.5;
                    if area < 1e-300 {
                        continue;
                    }
                    for (bary, w) in crate::kernel::quadrature::TRI7 {
                        let q = a * bary[0] + b * bary[1] + c * bary[2];
                        add(&mut acc, fields(q - c0, nn * 0.5), w, 0.0);
                    }
                    acc[10] += area;
                }
                // the circular segments between this facet's chords and the arcs of curved
                // neighbours
                for k in 0..p.len() {
                    let (a, b) = (p[k], p[(k + 1) % p.len()]);
                    let Some(&q) = owner.get(&(b, a)) else { continue };
                    let Some(sq) = surf_of(q) else { continue };
                    lune(sq, pos[a], pos[b], n_out, c0, &mut acc);
                }
            }
        }
    }
    let (v, f) = (acc[0], [acc[1], acc[2], acc[3]]);
    // shift from the reference point to the world origin
    let (rx, ry, rz) = (c0.x, c0.y, c0.z);
    let first = V3::new(f[0] + v * rx, f[1] + v * ry, f[2] + v * rz);
    let s = [acc[4], acc[5], acc[6], acc[7], acc[8], acc[9]];
    let second = [
        s[0] + 2.0 * rx * f[0] + v * rx * rx,
        s[1] + 2.0 * ry * f[1] + v * ry * ry,
        s[2] + 2.0 * rz * f[2] + v * rz * rz,
        s[3] + rx * f[1] + ry * f[0] + v * rx * ry,
        s[4] + ry * f[2] + rz * f[1] + v * ry * rz,
        s[5] + rz * f[0] + rx * f[2] + v * rz * rx,
    ];
    Some(Integrals { volume: v, first, second, area: acc[10], exact_polys })
}

/// Integrates the patch of an exact surface under one facet: the facet's corners mapped to
/// (u, v), the polygon there fanned into triangles, each integrated with a collapsed Gauss rule.
fn integrate_curved(s: &Surface, pts: Vec<V3>, n_out: V3, c0: V3, g: &GaussRule, acc: &mut [f64; 11]) {
    let pr: Vec<_> = pts.iter().map(|p| s.project(*p)).collect();
    let m = pts.len();
    // unwrap u (and a torus' v) around the first determined corner
    let first = pr.iter().position(|q| !q.u_free).unwrap_or(0);
    let near = pr[first].uv;
    let un = |a: f64, near: f64| a + ((near - a) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    let mut uv: Vec<Option<V2>> = pr
        .iter()
        .map(|q| {
            if q.u_free {
                None
            } else {
                let u = if s.periodic_u() { un(q.uv.x, near.x) } else { q.uv.x };
                let v = if s.periodic_v() { un(q.uv.y, near.y) } else { q.uv.y };
                Some(V2::new(u, v))
            }
        })
        .collect();
    // a pole corner spans the u of both neighbours
    let mut poly: Vec<V2> = vec![];
    for k in 0..m {
        match uv[k] {
            Some(q) => poly.push(q),
            None => {
                let prev = (1..m).map(|d| uv[(k + m - d) % m]).find_map(|x| x);
                let next = (1..m).map(|d| uv[(k + d) % m]).find_map(|x| x);
                let v = if s.periodic_v() { un(pr[k].uv.y, near.y) } else { pr[k].uv.y };
                if let Some(p) = prev {
                    poly.push(V2::new(p.x, v));
                }
                if let Some(n) = next {
                    poly.push(V2::new(n.x, v));
                }
            }
        }
    }
    uv.clear();
    if poly.len() < 3 {
        return;
    }
    // the outward side of Su × Sv, once per facet
    let cen = poly.iter().fold(V2::ZERO, |a, b| a + *b) / poly.len() as f64;
    let (su, sv) = s.derivs(cen.x, cen.y);
    let sign = if su.cross(sv).dot(n_out) >= 0.0 { 1.0 } else { -1.0 };
    for k in 1..poly.len() - 1 {
        let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
        let det = (b - a).perp_dot(c - a);
        if det.abs() < 1e-300 {
            continue;
        }
        for (x, wx) in g.mapped(0.0, 1.0) {
            for (y, wy) in g.mapped(0.0, 1.0) {
                let (xi, eta, jac) = (x, (1.0 - x) * y, 1.0 - x);
                let q = a + (b - a) * xi + (c - a) * eta;
                let (su, sv) = s.derivs(q.x, q.y);
                let nn = su.cross(sv) * sign;
                let w = wx * wy * jac * det.abs();
                let p = s.eval(q.x, q.y);
                add(acc, fields(p - c0, nn), w, nn.length() * w);
            }
        }
    }
}

/// The segment between the chord a → b of a planar facet (outward normal n, material to the
/// left of a → b seen along n) and the true arc where the curved neighbour meets the plane. The
/// chord may be part of a longer one (split by a boolean), so its ends need not lie on the arc:
/// the offset to the arc is taken at both ends and the middle (Simpson, exact for the parabola
/// that approximates the arc).
fn lune(s: &Surface, a: V3, b: V3, n: V3, c0: V3, acc: &mut [f64; 11]) {
    let chord = (b - a).length();
    if chord < 1e-12 {
        return;
    }
    let left = safe_norm(n.cross(b - a), n);
    // offset of the arc from point q of the chord, towards the material (left)
    let off = |q: V3| -> f64 {
        let uv = s.project(q).uv;
        let on = s.eval(uv.x, uv.y);
        let arc = on - n * (on - a).dot(n);
        (arc - q).dot(left)
    };
    let m = (a + b) * 0.5;
    let (ha, hm, hb) = (off(a), off(m), off(b));
    if ha.abs().max(hm.abs()).max(hb.abs()) < 1e-12 * (1.0 + chord) {
        return;
    }
    // area between chord and arc, counted where the arc lies outside the facet (material added)
    let area = -chord / 6.0 * (ha + 4.0 * hm + hb);
    // centroid: about 2/5 of the middle offset from the chord
    let cen = m + left * (0.4 * hm);
    add(acc, fields(cen - c0, n), area, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::features::*;
    use crate::model::regen;
    use crate::sketch::sketch::Sketch;
    use std::f64::consts::PI;

    fn extrude(id: u64, sk: Sketch, depth: f64, remove: bool) -> Feature {
        let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
        e.plane = Some(PlaneRef::Datum(TOP_ID));
        e.sketch = sk;
        e.depth = Dim::v(depth);
        e.remove = remove;
        if remove {
            e.depth_type = DepthType::ThroughAll;
        }
        Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind: FeatureKind::Extrude(e) }
    }

    #[test]
    fn cylinder_volume_is_exact() {
        let mut m = ModelData::new_part("Z");
        m.features.push(extrude(10, Sketch::circle(10.0, 3.0, -2.0), 20.0, false));
        let r = regen::run(&m);
        let i = exact_integrals(&r).unwrap();
        let v = PI * 100.0 * 20.0;
        assert!((i.volume - v).abs() < 1e-6 * v, "{} vs {v}", i.volume);
        let a = 2.0 * PI * 100.0 + 2.0 * PI * 10.0 * 20.0;
        assert!((i.area - a).abs() < 1e-6 * a, "{} vs {a}", i.area);
        // centroid: sketch (3, −2) on TOP → world (3, 10, 2)
        let c = i.first / i.volume;
        assert!((c - V3::new(3.0, 10.0, 2.0)).length() < 1e-6, "{c:?}");
        // Iyy about the axis (world Y) = m r²/2
        let cyy = i.second[0] + i.second[2] - i.volume * (c.x * c.x + c.z * c.z);
        assert!((cyy - v * 50.0).abs() < 1e-5 * v * 50.0, "{cyy}");
    }

    #[test]
    fn plate_with_hole_is_exact() {
        let mut m = ModelData::new_part("P");
        m.features.push(extrude(10, Sketch::rect(60.0, 40.0, 0.0, 0.0), 10.0, false));
        m.features.push(extrude(11, Sketch::circle(6.0, 5.0, 3.0), 10.0, true));
        let r = regen::run(&m);
        let i = exact_integrals(&r).unwrap();
        let v = (2400.0 - PI * 36.0) * 10.0;
        assert!((i.volume - v).abs() < 1e-6 * v, "{} vs {v}", i.volume);
        assert!(i.exact_polys > 0);
    }

    #[test]
    fn plain_boxes_need_no_correction() {
        let mut m = ModelData::new_part("B");
        m.features.push(extrude(10, Sketch::rect(10.0, 10.0, 0.0, 0.0), 10.0, false));
        assert!(exact_integrals(&regen::run(&m)).is_none());
    }
}
