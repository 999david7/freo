//! Volumetric geometry (Geometry engine, §3): a signed distance field on a regular grid,
//! layer-wise hollowing by spherical erosion, and the detection of closed pockets for
//! insertion pauses (magnets, nuts, electronics; §4).
//!
//! SDF: distance from the kernel BVH's exact closest point, sign from its ray-parity inside
//! test; trilinear interpolation between samples. Accuracy is the cell size (it is a sampled
//! field); the test compares it with the analytic box distance.
//!
//! Hollowing works on slices instead of a meshed offset surface: the inner region of layer i
//! is the intersection over layers j within the wall thickness t of
//! offset(slice_j, −√(t² − (z_i − z_j)²)), i.e. the slices eroded by a ball of radius t, so a
//! wall is t thick in every direction, not only horizontally.

use super::mesh::Mesh;
use super::poly::{self, Shapes};
use crate::kernel::bvh::TriangleTree;
use glam::DVec3;

#[derive(Clone, Debug)]
pub struct Sdf {
    pub lo: DVec3,
    pub cell: f64,
    pub n: [usize; 3],
    /// negative inside
    pub d: Vec<f32>,
}

impl Sdf {
    /// Samples the field on a grid covering the mesh plus `margin`; at most `max_cells`.
    pub fn build(m: &Mesh, cell: f64, margin: f64, max_cells: usize) -> Result<Sdf, String> {
        if m.is_empty() {
            return Err("Leeres Netz.".into());
        }
        let (lo, hi) = m.bbox();
        let lo = lo - DVec3::splat(margin);
        let hi = hi + DVec3::splat(margin);
        let n = [((hi.x - lo.x) / cell).ceil() as usize + 1, ((hi.y - lo.y) / cell).ceil() as usize + 1, ((hi.z - lo.z) / cell).ceil() as usize + 1];
        let total = n[0] * n[1] * n[2];
        if total > max_cells {
            return Err(format!("Abstandsfeld: {} Zellen, höchstens {} – größere Zellen wählen.", total, max_cells));
        }
        let tree = TriangleTree::new((0..m.t.len()).map(|i| m.tri(i)).collect());
        let mut d = vec![0.0f32; total];
        let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 16);
        let chunk = total.div_ceil(threads);
        std::thread::scope(|sc| {
            for (ci, part) in d.chunks_mut(chunk).enumerate() {
                let tree = &tree;
                sc.spawn(move || {
                    for (k, out) in part.iter_mut().enumerate() {
                        let idx = ci * chunk + k;
                        let (i, j, l) = (idx % n[0], (idx / n[0]) % n[1], idx / (n[0] * n[1]));
                        let p = lo + DVec3::new(i as f64, j as f64, l as f64) * cell;
                        let dist = tree.closest(p).map(|c| c.2).unwrap_or(f64::INFINITY);
                        *out = if tree.contains(p) { -dist as f32 } else { dist as f32 };
                    }
                });
            }
        });
        Ok(Sdf { lo, cell, n, d })
    }

    fn at(&self, i: usize, j: usize, l: usize) -> f64 {
        self.d[(l * self.n[1] + j) * self.n[0] + i] as f64
    }

    /// Trilinear value at p (clamped to the grid).
    pub fn sample(&self, p: DVec3) -> f64 {
        let q = (p - self.lo) / self.cell;
        let c = |v: f64, n: usize| v.clamp(0.0, (n - 1) as f64 - 1e-9);
        let (x, y, z) = (c(q.x, self.n[0]), c(q.y, self.n[1]), c(q.z, self.n[2]));
        let (i, j, l) = (x.floor() as usize, y.floor() as usize, z.floor() as usize);
        let (i1, j1, l1) = ((i + 1).min(self.n[0] - 1), (j + 1).min(self.n[1] - 1), (l + 1).min(self.n[2] - 1));
        let (tx, ty, tz) = (x - i as f64, y - j as f64, z - l as f64);
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let c00 = lerp(self.at(i, j, l), self.at(i1, j, l), tx);
        let c10 = lerp(self.at(i, j1, l), self.at(i1, j1, l), tx);
        let c01 = lerp(self.at(i, j, l1), self.at(i1, j, l1), tx);
        let c11 = lerp(self.at(i, j1, l1), self.at(i1, j1, l1), tx);
        lerp(lerp(c00, c10, ty), lerp(c01, c11, ty), tz)
    }

    /// Volume of the region with d < 0 (cell counting).
    pub fn inside_volume(&self) -> f64 {
        self.d.iter().filter(|v| **v < 0.0).count() as f64 * self.cell.powi(3)
    }

    /// Largest inscribed sphere radius: thickest part of the solid (twice that is its max wall).
    pub fn max_depth(&self) -> f64 {
        -self.d.iter().cloned().fold(0.0f32, f32::min) as f64
    }
}

/// Hollows slices (layer centres `z`) to a shell of thickness `t`: the cavity of every layer.
pub fn hollow(slices: &[Shapes], z: &[f64], t: f64) -> Vec<Shapes> {
    let n = slices.len();
    let mut out = vec![vec![]; n];
    for i in 0..n {
        let mut acc: Option<Shapes> = None;
        // every layer within t below and above (outside the part counts as empty: the shell
        // closes at the bottom and the top)
        let mut j = i as isize;
        loop {
            if j < 0 {
                acc = Some(vec![]);
                break;
            }
            let dz = (z[i] - z[j as usize]).abs();
            if dz > t {
                break;
            }
            let r = (t * t - dz * dz).sqrt();
            let e = poly::offset(&slices[j as usize], -r);
            acc = Some(match acc {
                None => e,
                Some(a) => poly::inter(&a, &e),
            });
            j -= 1;
        }
        let mut j = i + 1;
        loop {
            if j >= n {
                if z[n - 1] - z[i] < t {
                    acc = Some(vec![]);
                }
                break;
            }
            let dz = z[j] - z[i];
            if dz > t {
                break;
            }
            let r = (t * t - dz * dz).sqrt();
            let e = poly::offset(&slices[j], -r);
            acc = Some(match acc {
                None => e,
                Some(a) => poly::inter(&a, &e),
            });
            j += 1;
        }
        out[i] = acc.unwrap_or_default();
    }
    out
}

/// A closed pocket: open on the layers below `close_layer`, covered from that layer on.
#[derive(Clone, Debug, PartialEq)]
pub struct Pocket {
    /// the layer that closes it: pause before this layer
    pub close_layer: usize,
    pub z_open: f64,
    pub z_close: f64,
    pub area: f64,
    pub centre: [f64; 2],
}

/// Holes in the part's outline that are covered by the next layer and were open for at
/// least `min_depth` mm: places to drop in a magnet, nut or board before they are closed.
pub fn pockets(outlines: &[Shapes], z: &[f64], h: &[f64], min_area: f64, min_depth: f64) -> Vec<Pocket> {
    let mut out = vec![];
    for i in 0..outlines.len().saturating_sub(1) {
        for sh in &outlines[i] {
            for hole in &sh[1..] {
                let hs: Shapes = vec![vec![hole.iter().rev().cloned().collect()]];
                let a = poly::area(&hs);
                if a < min_area {
                    continue;
                }
                // covered by the next layer?
                let covered = poly::area(&poly::inter(&hs, &outlines[i + 1]));
                if covered < 0.9 * a {
                    continue;
                }
                // how far down it is open
                let probe = poly::offset(&hs, -0.05);
                let mut k = i;
                while k > 0 && poly::area(&poly::inter(&probe, &outlines[k - 1])) < 0.1 * poly::area(&probe) {
                    k -= 1;
                }
                let z_open = z[k] - h[k] * 0.5;
                let z_close = z[i] + h[i] * 0.5;
                if z_close - z_open + 1e-9 < min_depth {
                    continue;
                }
                let n = hole.len() as f64;
                let centre = [hole.iter().map(|p| p[0]).sum::<f64>() / n, hole.iter().map(|p| p[1]).sum::<f64>() / n];
                out.push(Pocket { close_layer: i + 1, z_open, z_close, area: a, centre });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::fixtures;

    #[test]
    fn sdf_matches_the_box_distance() {
        let m = fixtures::cube(10.0);
        let f = Sdf::build(&m, 0.5, 2.0, 200_000).unwrap();
        let exact = |p: DVec3| {
            let q = (p - DVec3::splat(5.0)).abs() - DVec3::splat(5.0);
            q.max(DVec3::ZERO).length() + q.x.max(q.y).max(q.z).min(0.0)
        };
        let mut worst: f64 = 0.0;
        for p in [DVec3::new(5.0, 5.0, 5.0), DVec3::new(1.0, 2.0, 3.0), DVec3::new(-1.0, 5.0, 5.0), DVec3::new(11.0, 11.0, 5.0), DVec3::new(8.2, 4.1, 9.7)] {
            worst = worst.max((f.sample(p) - exact(p)).abs());
        }
        // trilinear on a 0.5 mm grid: at most about half a cell off near edges
        assert!(worst < 0.36, "{}", worst);
        assert!((f.max_depth() - 5.0).abs() < 1e-6);
        assert!((f.inside_volume() - 1000.0).abs() / 1000.0 < 0.2);
        assert!(Sdf::build(&m, 0.01, 0.0, 1000).is_err());
    }

    #[test]
    fn hollow_keeps_a_wall_all_round() {
        let side = poly::rect(0.0, 0.0, 20.0, 20.0);
        let z: Vec<f64> = (0..100).map(|i| 0.1 + 0.2 * i as f64).collect();
        let slices = vec![side.clone(); 100];
        let cav = hollow(&slices, &z, 2.0);
        // bottom and top 2 mm closed, middle 16 × 16 open
        assert!(cav[5].is_empty() && cav[95].is_empty());
        assert!((poly::area(&cav[50]) - 256.0).abs() < 1.0, "{}", poly::area(&cav[50]));
        // one layer just above the floor: eroded by the ball, not by a cylinder
        assert!(!cav[11].is_empty() && poly::area(&cav[11]) < poly::area(&cav[50]) + 1e-6);
    }

    #[test]
    fn pocket_for_a_magnet() {
        // a 20 × 20 block, 6 mm Ø pocket from the bed up to z = 3, closed above (to z = 6)
        let mut m = fixtures::block_with_hole(20.0, 3.0, 3.0, 48);
        m.append(&fixtures::cuboid([0.0, 0.0, 3.0], [20.0, 20.0, 3.0]));
        let mut s = crate::slicer::Settings::default();
        s.process.support = false;
        let pl = crate::slicer::plan::plan(&m, &s, &crate::slicer::Progress::default()).unwrap();
        let outlines: Vec<Shapes> = pl.layers.iter().map(|l| l.outline.clone()).collect();
        let z: Vec<f64> = pl.layers.iter().map(|l| l.z - l.h * 0.5).collect();
        let h: Vec<f64> = pl.layers.iter().map(|l| l.h).collect();
        let p = pockets(&outlines, &z, &h, 4.0, 1.0);
        assert_eq!(p.len(), 1, "{:?}", p);
        assert!((pl.layers[p[0].close_layer].z - 3.2).abs() < 0.11, "{}", pl.layers[p[0].close_layer].z);
        assert!((p[0].area - std::f64::consts::PI * 9.0).abs() < 0.5 && (p[0].centre[0] - 10.0).abs() < 0.1);
    }
}
