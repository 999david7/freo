//! Reproducible test geometry for the slicer (unit tests, integration tests, benchmarks):
//! closed, consistently oriented triangle meshes in printer coordinates (Z up, mm).

use crate::slicer::mesh::Mesh;
use glam::DVec3;

/// Axis-aligned box from `lo` to `lo + size`.
pub fn cuboid(lo: [f64; 3], size: [f64; 3]) -> Mesh {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = [x0 + size[0], y0 + size[1], z0 + size[2]];
    let v = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]].map(DVec3::from_array);
    let t = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    Mesh { v: v.to_vec(), t }
}

pub fn cube(s: f64) -> Mesh {
    cuboid([0.0, 0.0, 0.0], [s, s, s])
}

/// A solid over the rectangle `lo..lo+size` whose top is z = f(x, y) (> 0) and whose bottom
/// is the bed: dome and saddle test surfaces.
pub fn height_solid(lo: [f64; 2], size: [f64; 2], n: usize, f: impl Fn(f64, f64) -> f64) -> Mesh {
    let mut m = Mesh::default();
    let idx = |i: usize, j: usize, top: bool| ((j * (n + 1) + i) * 2 + usize::from(top)) as u32;
    for j in 0..=n {
        for i in 0..=n {
            let x = lo[0] + size[0] * i as f64 / n as f64;
            let y = lo[1] + size[1] * j as f64 / n as f64;
            m.v.push(DVec3::new(x, y, 0.0));
            m.v.push(DVec3::new(x, y, f(x, y)));
        }
    }
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1));
            // top (counter-clockwise seen from above)
            m.t.push([idx(a.0, a.1, true), idx(b.0, b.1, true), idx(c.0, c.1, true)]);
            m.t.push([idx(a.0, a.1, true), idx(c.0, c.1, true), idx(d.0, d.1, true)]);
            // bottom (clockwise seen from above)
            m.t.push([idx(a.0, a.1, false), idx(c.0, c.1, false), idx(b.0, b.1, false)]);
            m.t.push([idx(a.0, a.1, false), idx(d.0, d.1, false), idx(c.0, c.1, false)]);
        }
    }
    // sides
    let mut side = |p: (usize, usize), q: (usize, usize)| {
        m.t.push([idx(p.0, p.1, false), idx(q.0, q.1, false), idx(q.0, q.1, true)]);
        m.t.push([idx(p.0, p.1, false), idx(q.0, q.1, true), idx(p.0, p.1, true)]);
    };
    for i in 0..n {
        side((i, 0), (i + 1, 0));
        side((n, i), (n, i + 1));
        side((i + 1, n), (i, n));
        side((0, i + 1), (0, i));
    }
    m
}

/// Square block with a gentle spherical-cap-like dome on top (max slope ≈ atan(2A/R)).
pub fn dome(side: f64, base: f64, amp: f64) -> Mesh {
    let r = side / 2.0;
    height_solid([0.0, 0.0], [side, side], 48, move |x, y| {
        let (dx, dy) = (x - r, y - r);
        let q = ((dx * dx + dy * dy) / (r * r)).min(1.0);
        base + amp * (1.0 - q)
    })
}

/// Saddle z = base + amp·(dx² − dy²)/r².
pub fn saddle(side: f64, base: f64, amp: f64) -> Mesh {
    let r = side / 2.0;
    height_solid([0.0, 0.0], [side, side], 48, move |x, y| base + amp * ((x - r).powi(2) - (y - r).powi(2)) / (r * r))
}

/// Vertical cylinder (`n` sides) standing on the bed at `c`.
pub fn cylinder(c: [f64; 2], r: f64, h: f64, n: usize) -> Mesh {
    let mut m = Mesh::default();
    m.v.push(DVec3::new(c[0], c[1], 0.0));
    m.v.push(DVec3::new(c[0], c[1], h));
    for i in 0..n {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        let (x, y) = (c[0] + r * a.cos(), c[1] + r * a.sin());
        m.v.push(DVec3::new(x, y, 0.0));
        m.v.push(DVec3::new(x, y, h));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (b0, t0, b1, t1) = (2 + 2 * i as u32, 3 + 2 * i as u32, 2 + 2 * j as u32, 3 + 2 * j as u32);
        m.t.push([0, b1, b0]);
        m.t.push([1, t0, t1]);
        m.t.push([b0, b1, t1]);
        m.t.push([b0, t1, t0]);
    }
    m
}

/// Tube (a block with a round hole through it): `n`-gon hole of radius `r` in a square block.
pub fn block_with_hole(side: f64, r: f64, h: f64, n: usize) -> Mesh {
    let mut m = Mesh::default();
    let c = side / 2.0;
    // outer square corners and the hole, each vertex at z = 0 and z = h
    let outer: Vec<[f64; 2]> = (0..n).map(|i| {
        let a = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64;
        // project the hole direction onto the square
        let (dx, dy) = (a.cos(), a.sin());
        let k = c / dx.abs().max(dy.abs());
        [c + dx * k, c + dy * k]
    }).collect();
    let inner: Vec<[f64; 2]> = (0..n).map(|i| {
        let a = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64;
        [c + r * a.cos(), c + r * a.sin()]
    }).collect();
    for i in 0..n {
        for p in [outer[i], inner[i]] {
            m.v.push(DVec3::new(p[0], p[1], 0.0));
            m.v.push(DVec3::new(p[0], p[1], h));
        }
    }
    // vertex index: 4i + (0 outer bottom, 1 outer top, 2 inner bottom, 3 inner top)
    for i in 0..n {
        let j = (i + 1) % n;
        let (ob, ot, ib, it) = (4 * i as u32, 4 * i as u32 + 1, 4 * i as u32 + 2, 4 * i as u32 + 3);
        let (ob2, ot2, ib2, it2) = (4 * j as u32, 4 * j as u32 + 1, 4 * j as u32 + 2, 4 * j as u32 + 3);
        // outer side (normal out), inner side (normal into the hole)
        m.t.push([ob, ob2, ot2]);
        m.t.push([ob, ot2, ot]);
        m.t.push([ib, it2, ib2]);
        m.t.push([ib, it, it2]);
        // top ring (normal up), bottom ring (normal down)
        m.t.push([ot, ot2, it2]);
        m.t.push([ot, it2, it]);
        m.t.push([ob, ib2, ob2]);
        m.t.push([ob, ib, ib2]);
    }
    m
}

/// Cone with its apex up.
pub fn cone(c: [f64; 2], r: f64, h: f64, n: usize) -> Mesh {
    let mut m = Mesh::default();
    m.v.push(DVec3::new(c[0], c[1], h));
    m.v.push(DVec3::new(c[0], c[1], 0.0));
    for i in 0..n {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        m.v.push(DVec3::new(c[0] + r * a.cos(), c[1] + r * a.sin(), 0.0));
    }
    for i in 0..n {
        let (p, q) = (2 + i as u32, 2 + ((i + 1) % n) as u32);
        m.t.push([0, p, q]);
        m.t.push([1, q, p]);
    }
    m
}

/// Overhang coupon: a pillar with a horizontal cantilever slab sticking out at the top.
pub fn overhang_coupon() -> Mesh {
    let mut m = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 8.0]);
    m.append(&cuboid([0.0, 0.0, 8.0], [30.0, 10.0, 2.0]));
    m
}

/// Two separate blocks (disconnected components, sequential printing).
pub fn two_blocks(gap: f64) -> Mesh {
    let mut m = cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    m.append(&cuboid([10.0 + gap, 0.0, 0.0], [10.0, 10.0, 6.0]));
    m
}

/// Moves a mesh by (dx, dy, dz).
pub fn moved(m: &Mesh, d: [f64; 3]) -> Mesh {
    m.translated(DVec3::from_array(d))
}
