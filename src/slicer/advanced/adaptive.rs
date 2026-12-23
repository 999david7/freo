//! Adaptive layer height (A03).
//!
//! Method (cusp height, after Dolenc & Mäkelä 1994, "Slicing procedures for layered
//! manufacturing techniques", Computer-Aided Design 26(2)): a facet with unit normal n printed
//! in layers of height h leaves a stair step ("cusp") of height c = h·|n_z|. For a cusp
//! tolerance c the facet allows h = c / |n_z|. The wanted height at a Z is the minimum over the
//! facets crossing it, clamped to the printer's range. Neighbouring layers differ by at most
//! `ratio` (both directions), so the transitions are printable and smooth.

use crate::slicer::mesh::Mesh;

/// Wanted layer height per Z bin of `step` mm (index = floor(z / step)).
pub fn wanted_heights(mesh: &Mesh, cusp: f64, hmin: f64, hmax: f64, step: f64) -> Vec<f64> {
    let (_, hi) = mesh.bbox();
    let n = ((hi.z / step).ceil() as usize + 2).max(1);
    let mut want = vec![hmax; n];
    for ti in 0..mesh.t.len() {
        let [a, b, c] = mesh.tri(ti);
        let nrm = (b - a).cross(c - a);
        let l = nrm.length();
        if l < 1e-14 {
            continue;
        }
        let nz = (nrm.z / l).abs();
        if nz < 1e-6 {
            continue; // vertical: no stair step
        }
        let h = (cusp / nz).clamp(hmin, hmax);
        let z0 = a.z.min(b.z).min(c.z).max(0.0);
        let z1 = a.z.max(b.z).max(c.z).max(0.0);
        let k0 = (z0 / step).floor() as usize;
        let k1 = ((z1 / step).floor() as usize).min(n - 1);
        for w in want.iter_mut().take(k1 + 1).skip(k0.min(n - 1)) {
            if h < *w {
                *w = h;
            }
        }
    }
    want
}

/// Layer (bottom, top) bounds from the first layer up to `top`.
pub fn bounds(mesh: &Mesh, first: f64, cusp: f64, hmin: f64, hmax: f64, ratio: f64) -> Vec<(f64, f64)> {
    let (_, hi) = mesh.bbox();
    let top = hi.z;
    if top <= 0.0 || first <= 0.0 || hmin <= 0.0 || hmax < hmin {
        return vec![];
    }
    let step = (hmin * 0.1).max(0.002);
    let want = wanted_heights(mesh, cusp, hmin, hmax, step);
    let ratio = ratio.max(1.0);
    let at = |z: f64| -> f64 {
        let k = ((z / step).floor().max(0.0) as usize).min(want.len() - 1);
        want[k]
    };
    // smallest wanted height over [z, z+h]
    let span_min = |z: f64, h: f64| -> f64 {
        let k0 = ((z / step).floor().max(0.0) as usize).min(want.len() - 1);
        let k1 = (((z + h) / step).ceil().max(0.0) as usize).min(want.len() - 1);
        want[k0..=k1].iter().cloned().fold(hmax, f64::min)
    };
    // forward: each layer as thick as every facet in it allows, no more than `ratio` thicker
    // than the layer below, and anticipating thin layers ahead (a layer may not be so thick
    // that the ratio rule cannot come down in time)
    let mut hs: Vec<f64> = vec![];
    let mut z = first;
    let mut prev = first.clamp(hmin, hmax);
    let mut guard = 0;
    while z + 0.5 * hmin < top && guard < 200_000 {
        guard += 1;
        let mut h = (prev * ratio).min(hmax);
        for _ in 0..4 {
            h = h.min(span_min(z, h)).max(hmin);
        }
        // look ahead: a thin spot at distance d needs ~d/h layers to ramp down
        let mut d = h;
        let mut cap = h;
        while d < hmax * 8.0 && z + d < top {
            let layers = (d / hmax).floor();
            cap = cap.min(at(z + d) * ratio.powf(layers + 1.0));
            d += step * 5.0;
        }
        h = h.min(cap).max(hmin);
        hs.push(h);
        z += h;
        prev = h;
    }
    // backward: no layer more than `ratio` thicker than the one above
    for _ in 0..8 {
        let mut changed = false;
        for k in (0..hs.len().saturating_sub(1)).rev() {
            if hs[k] > hs[k + 1] * ratio + 1e-12 {
                hs[k] = (hs[k + 1] * ratio).max(hmin);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = vec![(0.0, first)];
    let mut z = first;
    for h in hs {
        if z + 0.5 * h >= top - 1e-9 {
            break;
        }
        out.push((z, z + h));
        z += h;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    /// A cone (apex up): a constant slope everywhere.
    fn cone(r: f64, h: f64, n: usize) -> Mesh {
        let mut m = Mesh::default();
        m.v.push(DVec3::new(0.0, 0.0, h));
        m.v.push(DVec3::new(0.0, 0.0, 0.0));
        for i in 0..n {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            m.v.push(DVec3::new(r * a.cos(), r * a.sin(), 0.0));
        }
        for i in 0..n {
            let (p, q) = (2 + i as u32, 2 + ((i + 1) % n) as u32);
            m.t.push([0, p, q]);
            m.t.push([1, q, p]);
        }
        m
    }

    #[test]
    fn cusp_bounds_and_smoothness() {
        // vertical-ish sides: thick layers; a flat roof caps the height near the top
        let m = crate::slicer::advanced::fixtures::cube(10.0);
        let b = bounds(&m, 0.2, 0.05, 0.08, 0.3, 1.3);
        assert!((b[0].1 - 0.2).abs() < 1e-12);
        let hs: Vec<f64> = b.iter().map(|x| x.1 - x.0).collect();
        assert!(hs.iter().all(|h| *h >= 0.08 - 1e-9 && *h <= 0.3 + 1e-9));
        for w in hs.windows(2).skip(1) {
            assert!(w[1] <= w[0] * 1.3 + 1e-9 && w[0] <= w[1] * 1.3 + 1e-9, "{:?}", w);
        }
        // a 45° cone: cusp 0.1 → h = 0.1/cos45 = 0.141
        let c = cone(10.0, 10.0, 64);
        let b = bounds(&c, 0.2, 0.1, 0.08, 0.3, 1.5);
        let mid: Vec<f64> = b.iter().filter(|x| x.0 > 2.0 && x.1 < 8.0).map(|x| x.1 - x.0).collect();
        assert!(!mid.is_empty());
        for h in mid {
            assert!((h - 0.1 / std::f64::consts::FRAC_1_SQRT_2).abs() < 0.01, "{}", h);
        }
        // the stack reaches the top
        let top = b.last().unwrap().1;
        assert!((top - 10.0).abs() < 0.3, "{}", top);
    }
}
