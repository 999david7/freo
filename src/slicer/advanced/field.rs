//! Spatial fields over the build plate: the part's top-surface height field (rasterised from
//! the mesh), the deposited-material height grid used for head collision simulation, and the
//! conversion of grid masks back into polygons.
//!
//! Tolerances: the height field is exact at cell centres up to floating point (barycentric
//! interpolation of the triangle plane); between centres it is bilinear, so its error is
//! bounded by the surface curvature times cell²/8. Cells are chosen ≤ 0.5 mm.

use crate::slicer::mesh::Mesh;
use crate::slicer::poly::{self, Pt, Shapes};

/// Regular grid over XY: cell (i, j) has its centre at origin + ((i + ½)·cell, (j + ½)·cell).
#[derive(Clone, Debug)]
pub struct Grid {
    pub origin: Pt,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
}

impl Grid {
    /// A grid covering `lo..hi` (plus a margin) with at most `max_cells` cells.
    pub fn cover(lo: Pt, hi: Pt, cell: f64, margin: f64, max_cells: usize) -> Grid {
        let (lo, hi) = ([lo[0] - margin, lo[1] - margin], [hi[0] + margin, hi[1] + margin]);
        let mut cell = cell.max(1e-3);
        loop {
            let nx = ((hi[0] - lo[0]) / cell).ceil().max(1.0) as usize;
            let ny = ((hi[1] - lo[1]) / cell).ceil().max(1.0) as usize;
            if nx * ny <= max_cells {
                return Grid { origin: lo, cell, nx, ny };
            }
            cell *= 1.25;
        }
    }
    pub fn centre(&self, i: usize, j: usize) -> Pt {
        [self.origin[0] + (i as f64 + 0.5) * self.cell, self.origin[1] + (j as f64 + 0.5) * self.cell]
    }
    /// Cell containing a point (None outside).
    pub fn index(&self, p: Pt) -> Option<(usize, usize)> {
        let fi = (p[0] - self.origin[0]) / self.cell;
        let fj = (p[1] - self.origin[1]) / self.cell;
        if fi < 0.0 || fj < 0.0 {
            return None;
        }
        let (i, j) = (fi as usize, fj as usize);
        (i < self.nx && j < self.ny).then_some((i, j))
    }
    pub fn len(&self) -> usize {
        self.nx * self.ny
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The part's upper surface seen from above: for every cell the highest point of the mesh and
/// the vertical component of the facet normal there (1 = flat, 0 = vertical).
#[derive(Clone, Debug)]
pub struct HeightField {
    pub g: Grid,
    /// top Z per cell, NaN where the part does not cover the cell
    pub z: Vec<f64>,
    /// |normal.z| of the facet that defines the top
    pub nz: Vec<f64>,
}

impl HeightField {
    /// Rasterises every upward-facing triangle into the grid keeping the highest Z
    /// (a z-buffer looking down). `cell` in mm; the grid never exceeds `max_cells`.
    pub fn top(mesh: &Mesh, cell: f64, max_cells: usize) -> HeightField {
        let (lo, hi) = mesh.bbox();
        let g = Grid::cover([lo.x, lo.y], [hi.x, hi.y], cell, 2.0 * cell, max_cells);
        let mut z = vec![f64::NAN; g.len()];
        let mut nz = vec![0.0; g.len()];
        for ti in 0..mesh.t.len() {
            let [a, b, c] = mesh.tri(ti);
            let n = (b - a).cross(c - a);
            let len = n.length();
            if len < 1e-14 || n.z <= 1e-9 {
                continue; // only faces seen from above
            }
            let nzv = n.z / len;
            let (x0, x1) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
            let (y0, y1) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            let i0 = (((x0 - g.origin[0]) / g.cell - 0.5).floor().max(0.0)) as usize;
            let i1 = (((x1 - g.origin[0]) / g.cell - 0.5).ceil().max(0.0) as usize).min(g.nx.saturating_sub(1));
            let j0 = (((y0 - g.origin[1]) / g.cell - 0.5).floor().max(0.0)) as usize;
            let j1 = (((y1 - g.origin[1]) / g.cell - 0.5).ceil().max(0.0) as usize).min(g.ny.saturating_sub(1));
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            if d.abs() < 1e-14 {
                continue;
            }
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let p = g.centre(i, j);
                    let l1 = ((b.y - c.y) * (p[0] - c.x) + (c.x - b.x) * (p[1] - c.y)) / d;
                    let l2 = ((c.y - a.y) * (p[0] - c.x) + (a.x - c.x) * (p[1] - c.y)) / d;
                    let l3 = 1.0 - l1 - l2;
                    let e = -1e-9;
                    if l1 < e || l2 < e || l3 < e {
                        continue;
                    }
                    let zz = l1 * a.z + l2 * b.z + l3 * c.z;
                    let k = j * g.nx + i;
                    if z[k].is_nan() || zz > z[k] {
                        z[k] = zz;
                        nz[k] = nzv;
                    }
                }
            }
        }
        HeightField { g, z, nz }
    }
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.z[j * self.g.nx + i]
    }
    /// Bilinear height at a point; cells without part are filled from the nearest valid
    /// neighbour of the 2×2 stencil. NaN when the whole stencil is empty.
    pub fn sample(&self, p: Pt) -> f64 {
        let g = &self.g;
        let fx = (p[0] - g.origin[0]) / g.cell - 0.5;
        let fy = (p[1] - g.origin[1]) / g.cell - 0.5;
        let i0 = fx.floor().clamp(0.0, (g.nx - 1) as f64) as usize;
        let j0 = fy.floor().clamp(0.0, (g.ny - 1) as f64) as usize;
        let i1 = (i0 + 1).min(g.nx - 1);
        let j1 = (j0 + 1).min(g.ny - 1);
        let tx = (fx - i0 as f64).clamp(0.0, 1.0);
        let ty = (fy - j0 as f64).clamp(0.0, 1.0);
        let v = [self.at(i0, j0), self.at(i1, j0), self.at(i0, j1), self.at(i1, j1)];
        let wts = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
        let mut s = 0.0;
        let mut ws = 0.0;
        for k in 0..4 {
            if v[k].is_finite() {
                s += v[k] * wts[k];
                ws += wts[k];
            }
        }
        if ws > 1e-12 {
            s / ws
        } else {
            let fin: Vec<f64> = v.iter().cloned().filter(|x| x.is_finite()).collect();
            fin.first().copied().unwrap_or(f64::NAN)
        }
    }
    /// Box-blurred copy (radius in cells), keeping empty cells empty. Used to limit the
    /// slope of curved layers.
    pub fn smoothed(&self, r: usize) -> HeightField {
        if r == 0 {
            return self.clone();
        }
        let (nx, ny) = (self.g.nx, self.g.ny);
        let mut out = self.clone();
        for j in 0..ny {
            for i in 0..nx {
                if !self.at(i, j).is_finite() {
                    continue;
                }
                let mut s = 0.0;
                let mut n = 0.0;
                for jj in j.saturating_sub(r)..=(j + r).min(ny - 1) {
                    for ii in i.saturating_sub(r)..=(i + r).min(nx - 1) {
                        let v = self.at(ii, jj);
                        if v.is_finite() {
                            s += v;
                            n += 1.0;
                        }
                    }
                }
                out.z[j * nx + i] = s / n;
            }
        }
        out
    }
    /// Steepest slope of the field (degrees) between valid neighbouring cells.
    pub fn max_slope_deg(&self) -> f64 {
        let (nx, ny) = (self.g.nx, self.g.ny);
        let mut m: f64 = 0.0;
        for j in 0..ny {
            for i in 0..nx {
                let a = self.at(i, j);
                if !a.is_finite() {
                    continue;
                }
                if i + 1 < nx && self.at(i + 1, j).is_finite() {
                    m = m.max((self.at(i + 1, j) - a).abs() / self.g.cell);
                }
                if j + 1 < ny && self.at(i, j + 1).is_finite() {
                    m = m.max((self.at(i, j + 1) - a).abs() / self.g.cell);
                }
            }
        }
        m.atan().to_degrees()
    }
}

/// Polygons covering the cells where `mask` is true (row runs merged into rectangles, then a
/// union). Exact on the grid; callers smooth with `poly::open`/`close` where needed.
pub fn mask_to_shapes(g: &Grid, mask: &[bool]) -> Shapes {
    let mut rects: Shapes = vec![];
    for j in 0..g.ny {
        let mut i = 0;
        while i < g.nx {
            if mask[j * g.nx + i] {
                let st = i;
                while i < g.nx && mask[j * g.nx + i] {
                    i += 1;
                }
                let x0 = g.origin[0] + st as f64 * g.cell;
                let x1 = g.origin[0] + i as f64 * g.cell;
                let y0 = g.origin[1] + j as f64 * g.cell;
                rects.extend(poly::rect(x0, y0, x1, y0 + g.cell));
            } else {
                i += 1;
            }
        }
    }
    if rects.is_empty() {
        return vec![];
    }
    // one non-zero overlay merges the touching rectangles (a union with an empty clip would
    // return them unchanged)
    let loops: Vec<poly::Contour> = rects.into_iter().map(|mut sh| sh.swap_remove(0)).collect();
    let acc = poly::from_loops(&loops);
    poly::simplify(&acc, g.cell * 0.05)
}

/// 4-connected components of a mask: component id per cell (usize::MAX = not in mask).
pub fn components(g: &Grid, mask: &[bool]) -> (Vec<usize>, usize) {
    let mut id = vec![usize::MAX; g.len()];
    let mut n = 0;
    let mut stack = vec![];
    for s in 0..g.len() {
        if !mask[s] || id[s] != usize::MAX {
            continue;
        }
        id[s] = n;
        stack.push(s);
        while let Some(k) = stack.pop() {
            let (i, j) = (k % g.nx, k / g.nx);
            let mut nb = [usize::MAX; 4];
            if i > 0 {
                nb[0] = k - 1;
            }
            if i + 1 < g.nx {
                nb[1] = k + 1;
            }
            if j > 0 {
                nb[2] = k - g.nx;
            }
            if j + 1 < g.ny {
                nb[3] = k + g.nx;
            }
            for q in nb {
                if q != usize::MAX && mask[q] && id[q] == usize::MAX {
                    id[q] = n;
                    stack.push(q);
                }
            }
        }
        n += 1;
    }
    (id, n)
}

/// Highest deposited material per cell while a print is simulated in order: the nozzle may
/// not dip into what is already there (G06, H07).
#[derive(Clone, Debug)]
pub struct Deposit {
    pub g: Grid,
    pub z: Vec<f32>,
}

/// A predicted collision of the head with deposited material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collision {
    pub at: [f64; 3],
    /// how far material reaches into the head envelope (mm)
    pub depth: f64,
}

impl Deposit {
    pub fn new(lo: Pt, hi: Pt, cell: f64, margin: f64) -> Deposit {
        let g = Grid::cover(lo, hi, cell, margin, 4_000_000);
        let n = g.len();
        Deposit { g, z: vec![0.0; n] }
    }
    /// Material deposited along a segment (bead top at the segment's Z).
    pub fn add_segment(&mut self, a: [f64; 3], b: [f64; 3], half_width: f64) {
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (l / (self.g.cell * 0.5)).ceil().max(1.0) as usize;
        let r = (half_width / self.g.cell).ceil() as isize;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let z = (a[2] + (b[2] - a[2]) * t) as f32;
            let Some((i, j)) = self.g.index(p) else { continue };
            for dj in -r..=r {
                for di in -r..=r {
                    let (ii, jj) = (i as isize + di, j as isize + dj);
                    if ii < 0 || jj < 0 || ii >= self.g.nx as isize || jj >= self.g.ny as isize {
                        continue;
                    }
                    let c = self.g.centre(ii as usize, jj as usize);
                    if (c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2) > (half_width + self.g.cell * 0.5).powi(2) {
                        continue;
                    }
                    let k = jj as usize * self.g.nx + ii as usize;
                    if z > self.z[k] {
                        self.z[k] = z;
                    }
                }
            }
        }
    }
    /// Deepest intrusion of deposited material into the head envelope with the nozzle tip at
    /// `p`, ignoring material within `skip` of the tip (the bead being laid).
    pub fn intrusion(&self, p: [f64; 3], caps: &super::machine::MachineCaps, skip: f64) -> f64 {
        let rr = caps.head_radius;
        let r = (rr / self.g.cell).ceil() as isize;
        let Some((i, j)) = self.g.index([p[0], p[1]]) else { return 0.0 };
        let mut worst = 0.0f64;
        for dj in -r..=r {
            for di in -r..=r {
                let (ii, jj) = (i as isize + di, j as isize + dj);
                if ii < 0 || jj < 0 || ii >= self.g.nx as isize || jj >= self.g.ny as isize {
                    continue;
                }
                let k = jj as usize * self.g.nx + ii as usize;
                let zq = self.z[k] as f64;
                let rise = zq - p[2];
                if rise <= worst {
                    continue;
                }
                let c = self.g.centre(ii as usize, jj as usize);
                // nearest point of the cell to the nozzle axis (conservative)
                let d = ((c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2)).sqrt() - self.g.cell * 0.5;
                if d <= skip.max(caps.tip_radius + self.g.cell) {
                    continue;
                }
                let allowed = caps.head_clearance(d.max(0.0));
                if rise - allowed > worst {
                    worst = rise - allowed;
                }
            }
        }
        worst
    }
    /// Highest material along a straight XY line (safe travel height).
    pub fn max_along(&self, a: Pt, b: Pt, radius: f64) -> f64 {
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (l / self.g.cell).ceil().max(1.0) as usize;
        let r = (radius / self.g.cell).ceil() as isize;
        let mut m = 0.0f64;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let Some((i, j)) = self.g.index(p) else { continue };
            for dj in -r..=r {
                for di in -r..=r {
                    let (ii, jj) = (i as isize + di, j as isize + dj);
                    if ii < 0 || jj < 0 || ii >= self.g.nx as isize || jj >= self.g.ny as isize {
                        continue;
                    }
                    m = m.max(self.z[jj as usize * self.g.nx + ii as usize] as f64);
                }
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_field_of_a_cube() {
        let m = crate::slicer::advanced::fixtures::cube(10.0);
        let hf = HeightField::top(&m, 0.5, 1_000_000);
        let z = hf.sample([5.0, 5.0]);
        assert!((z - 10.0).abs() < 1e-9, "{}", z);
        assert!(hf.sample([-3.0, -3.0]).is_nan() || hf.sample([-3.0, -3.0]) <= 10.0);
        let mask: Vec<bool> = hf.z.iter().map(|v| v.is_finite()).collect();
        let s = mask_to_shapes(&hf.g, &mask);
        assert!((poly::area(&s) - 100.0).abs() < 12.0, "{}", poly::area(&s));
        let (_, n) = components(&hf.g, &mask);
        assert_eq!(n, 1);
    }

    #[test]
    fn deposit_detects_head_contact() {
        let caps = super::super::machine::MachineCaps::default();
        let mut d = Deposit::new([0.0, 0.0], [50.0, 50.0], 0.5, 5.0);
        // a 6 mm high wall at x = 25
        d.add_segment([25.0, 0.0, 6.0], [25.0, 50.0, 6.0], 0.25);
        // nozzle 1 mm off the bed right next to it: the block (3 mm nozzle) hits
        assert!(d.intrusion([22.0, 25.0, 1.0], &caps, 0.3) > 1.0);
        // far away: nothing
        assert_eq!(d.intrusion([2.0, 25.0, 1.0], &caps, 0.3), 0.0);
        // above the wall: nothing
        assert_eq!(d.intrusion([22.0, 25.0, 6.2], &caps, 0.3), 0.0);
        assert!((d.max_along([0.0, 10.0], [50.0, 10.0], 0.5) - 6.0).abs() < 1e-6);
    }
}

