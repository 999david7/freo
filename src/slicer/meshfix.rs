//! Mesh analysis and repair for printing (Geometry engine, §3): welding, degenerate and
//! duplicate faces, boundary and non-manifold edges, inconsistent and inverted orientation,
//! hole filling, self-intersections and wall thickness (minimum feature size).
//!
//! Orientation is fixed by a breadth-first walk over manifold edges (neighbours must use a
//! shared edge in opposite directions), then each closed component is turned outward by the
//! sign of its volume. Holes are boundary loops filled by ear clipping in the loop's
//! best-fit plane (Newell normal), with a centroid fan as fallback for loops that do not
//! project to a simple polygon. Self-intersections use the kernel's BVH and its
//! triangle–triangle test; repair reports them but does not resolve them (that needs a
//! boolean union, `kernel::csg`, on closed shells).

use super::mesh::Mesh;
use crate::kernel::bvh::TriangleTree;
use glam::DVec3;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub triangles: usize,
    /// distinct vertex positions (after welding within `tol`)
    pub vertices: usize,
    pub degenerate: usize,
    pub duplicate: usize,
    /// edges used by one triangle only
    pub boundary_edges: usize,
    /// edges used by more than two triangles
    pub nonmanifold_edges: usize,
    /// manifold edges whose two triangles run the edge in the same direction
    pub flipped_edges: usize,
    pub components: usize,
    /// closed boundary loops (holes)
    pub holes: usize,
    pub volume: f64,
    pub self_intersections: usize,
}

impl Analysis {
    /// Closed, manifold, consistently oriented and outward: ready to slice.
    pub fn printable(&self) -> bool {
        self.boundary_edges == 0 && self.nonmanifold_edges == 0 && self.flipped_edges == 0 && self.degenerate == 0 && self.volume > 0.0
    }
    pub fn summary(&self) -> String {
        if self.printable() && self.self_intersections == 0 {
            return format!("Netz in Ordnung: {} Dreiecke, {} Teil(e), {:.1} mm³.", self.triangles, self.components, self.volume);
        }
        let mut v = vec![];
        let mut add = |n: usize, t: &str| {
            if n > 0 {
                v.push(format!("{} {}", n, t));
            }
        };
        add(self.holes, "Löcher");
        add(self.boundary_edges, "offene Kanten");
        add(self.nonmanifold_edges, "nicht-mannigfaltige Kanten");
        add(self.flipped_edges, "verdrehte Kanten");
        add(self.degenerate, "entartete Dreiecke");
        add(self.duplicate, "doppelte Dreiecke");
        add(self.self_intersections, "Selbstdurchdringungen");
        if self.volume <= 0.0 {
            v.push("Volumen nicht positiv (Normalen nach innen)".into());
        }
        format!("Netzfehler: {}.", v.join(", "))
    }
}

/// Merges vertices closer than `tol` (grid hashing with neighbour cells). Returns the welded
/// positions and the triangles in new indices.
pub fn weld(m: &Mesh, tol: f64) -> (Vec<DVec3>, Vec<[u32; 3]>) {
    let cell = tol.max(1e-12);
    let key = |p: DVec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
    let mut pos: Vec<DVec3> = vec![];
    let mut remap = vec![0u32; m.v.len()];
    for (i, &p) in m.v.iter().enumerate() {
        let k = key(p);
        let mut found = None;
        'n: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = grid.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                        for &j in list {
                            if (pos[j as usize] - p).length() <= tol {
                                found = Some(j);
                                break 'n;
                            }
                        }
                    }
                }
            }
        }
        let j = found.unwrap_or_else(|| {
            pos.push(p);
            let j = (pos.len() - 1) as u32;
            grid.entry(k).or_default().push(j);
            j
        });
        remap[i] = j;
    }
    let tris = m.t.iter().map(|t| [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]]).collect();
    (pos, tris)
}

fn area(p: &[DVec3], t: [u32; 3]) -> f64 {
    0.5 * (p[t[1] as usize] - p[t[0] as usize]).cross(p[t[2] as usize] - p[t[0] as usize]).length()
}

fn canon(t: [u32; 3]) -> [u32; 3] {
    let mut s = t;
    s.sort_unstable();
    s
}

/// Directed edge → triangles using it.
fn edge_map(tris: &[[u32; 3]]) -> HashMap<(u32, u32), Vec<usize>> {
    let mut e: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            e.entry((t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    e
}

/// Undirected edge → (triangle, direction a<b?) uses.
fn undirected(tris: &[[u32; 3]]) -> HashMap<(u32, u32), Vec<(usize, bool)>> {
    let mut e: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            e.entry((a.min(b), a.max(b))).or_default().push((i, a < b));
        }
    }
    e
}

fn components(n: usize, und: &HashMap<(u32, u32), Vec<(usize, bool)>>) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for uses in und.values() {
        for w in uses.windows(2) {
            let (a, b) = (find(&mut parent, w[0].0), find(&mut parent, w[1].0));
            if a != b {
                parent[b] = a;
            }
        }
    }
    (0..n).map(|i| find(&mut parent, i)).collect()
}

fn signed_volume(p: &[DVec3], tris: &[[u32; 3]]) -> f64 {
    tris.iter().map(|t| p[t[0] as usize].dot(p[t[1] as usize].cross(p[t[2] as usize])) / 6.0).sum()
}

/// Boundary loops: chains of directed edges a→b whose reverse b→a is not used. A vertex
/// shared by two holes splits them into separate simple loops (deterministic order).
fn boundary_loops(tris: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let e = edge_map(tris);
    let mut next: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
    for &(a, b) in e.keys() {
        if !e.contains_key(&(b, a)) {
            next.entry(a).or_default().push(b);
        }
    }
    for v in next.values_mut() {
        v.sort_unstable_by(|x, y| y.cmp(x));
    }
    let mut loops = vec![];
    let starts: Vec<u32> = next.keys().cloned().collect();
    for s in starts {
        while next.get(&s).is_some_and(|v| !v.is_empty()) {
            let mut path = vec![s];
            let mut cur = s;
            loop {
                let Some(n) = next.get_mut(&cur).and_then(|v| v.pop()) else {
                    path.clear();
                    break;
                };
                if let Some(k) = path.iter().position(|&p| p == n) {
                    // path[k..] closes a loop at n; keep tracing from n
                    let lp: Vec<u32> = path.split_off(k);
                    if lp.len() >= 3 {
                        loops.push(lp);
                    }
                    path.push(n);
                    cur = n;
                    if path.len() == 1 && next.get(&n).is_none_or(|v| v.is_empty()) {
                        break;
                    }
                    continue;
                }
                path.push(n);
                cur = n;
            }
        }
    }
    loops
}

pub fn analyze(m: &Mesh, tol: f64) -> Analysis {
    let (p, tris) = weld(m, tol);
    let mut a = Analysis { triangles: tris.len(), vertices: p.len(), ..Default::default() };
    let mut seen = std::collections::HashSet::new();
    for &t in &tris {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] || area(&p, t) < tol * tol {
            a.degenerate += 1;
        }
        if !seen.insert(canon(t)) {
            a.duplicate += 1;
        }
    }
    let und = undirected(&tris);
    for uses in und.values() {
        match uses.len() {
            1 => a.boundary_edges += 1,
            2 => {
                if uses[0].1 == uses[1].1 {
                    a.flipped_edges += 1;
                }
            }
            _ => a.nonmanifold_edges += 1,
        }
    }
    let comp = components(tris.len(), &und);
    let mut c = comp.clone();
    c.sort_unstable();
    c.dedup();
    a.components = c.len();
    // holes: connected groups of edges used by one triangle only (orientation does not matter)
    {
        let mut parent: HashMap<u32, u32> = HashMap::new();
        fn find(p: &mut HashMap<u32, u32>, x: u32) -> u32 {
            let mut r = x;
            while let Some(&q) = p.get(&r) {
                if q == r {
                    break;
                }
                r = q;
            }
            p.insert(x, r);
            r
        }
        for (&(a, b), uses) in und.iter() {
            if uses.len() == 1 {
                parent.entry(a).or_insert(a);
                parent.entry(b).or_insert(b);
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent.insert(rb, ra);
                }
            }
        }
        let keys: Vec<u32> = parent.keys().cloned().collect();
        let mut roots: Vec<u32> = keys.into_iter().map(|k| find(&mut parent, k)).collect();
        roots.sort_unstable();
        roots.dedup();
        a.holes = roots.len();
    }
    // with consistent orientation the directed loops separate holes that only touch at a
    // vertex (the count repair fills)
    if a.flipped_edges == 0 && a.nonmanifold_edges == 0 {
        a.holes = a.holes.max(boundary_loops(&tris).len());
    }
    a.volume = signed_volume(&p, &tris);
    let tree = TriangleTree::new(tris.iter().map(|t| [p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]]).collect());
    a.self_intersections = tree.self_intersections().len();
    a
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RepairReport {
    pub welded: usize,
    pub removed_degenerate: usize,
    pub removed_duplicate: usize,
    pub flipped: usize,
    pub inverted_components: usize,
    pub holes_filled: usize,
    pub fill_triangles: usize,
    pub before: Analysis,
    pub after: Analysis,
}

/// Ear clipping of a loop of points in its best-fit plane; triangles as loop indices with the
/// loop's own winding. None when the projection is not a simple polygon.
fn ear_clip(pts: &[DVec3]) -> Option<Vec<[usize; 3]>> {
    let n = pts.len();
    let mut nrm = DVec3::ZERO;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        nrm += DVec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    if nrm.length() < 1e-12 {
        return None;
    }
    let nrm = nrm.normalize();
    let u = nrm.any_orthonormal_vector();
    let v = nrm.cross(u);
    let q: Vec<[f64; 2]> = pts.iter().map(|p| [p.dot(u), p.dot(v)]).collect();
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = vec![];
    let mut guard = 0;
    while idx.len() > 3 {
        guard += 1;
        if guard > n * n + 10 {
            return None;
        }
        let m = idx.len();
        let mut cut = None;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            if cross(q[ia], q[ib], q[ic]) <= 1e-12 {
                continue;
            }
            let inside = idx.iter().any(|&j| j != ia && j != ib && j != ic && cross(q[ia], q[ib], q[j]) >= 0.0 && cross(q[ib], q[ic], q[j]) >= 0.0 && cross(q[ic], q[ia], q[j]) >= 0.0);
            if !inside {
                cut = Some(k);
                out.push([ia, ib, ic]);
                break;
            }
        }
        idx.remove(cut?);
    }
    out.push([idx[0], idx[1], idx[2]]);
    Some(out)
}

/// Repairs what can be repaired without changing the shape: welds, drops degenerate and
/// duplicate faces, makes orientation consistent and outward, fills holes.
pub fn repair(m: &Mesh, tol: f64) -> (Mesh, RepairReport) {
    let mut r = RepairReport { before: analyze(m, tol), ..Default::default() };
    let (p, tris) = weld(m, tol);
    r.welded = m.v.len().saturating_sub(p.len());
    let mut seen = std::collections::HashSet::new();
    let mut keep = vec![];
    for &t in &tris {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] || area(&p, t) < tol * tol {
            r.removed_degenerate += 1;
        } else if !seen.insert(canon(t)) {
            r.removed_duplicate += 1;
        } else {
            keep.push(t);
        }
    }
    let mut tris = keep;
    // consistent orientation per component (BFS over manifold edges)
    let und = undirected(&tris);
    let mut adj: Vec<Vec<usize>> = vec![vec![]; tris.len()];
    for uses in und.values() {
        if uses.len() == 2 {
            adj[uses[0].0].push(uses[1].0);
            adj[uses[1].0].push(uses[0].0);
        }
    }
    let mut done = vec![false; tris.len()];
    let dir_of = |t: [u32; 3], a: u32, b: u32| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b);
    for s in 0..tris.len() {
        if done[s] {
            continue;
        }
        done[s] = true;
        let mut queue = VecDeque::from([s]);
        let mut members = vec![s];
        while let Some(i) = queue.pop_front() {
            for &j in &adj[i].clone() {
                if done[j] {
                    continue;
                }
                // the shared edge must run opposite ways in i and j
                let ti = tris[i];
                let tj = tris[j];
                let shared: Vec<u32> = ti.iter().cloned().filter(|v| tj.contains(v)).collect();
                if shared.len() == 2 {
                    let (a, b) = (shared[0], shared[1]);
                    let same = (dir_of(ti, a, b) && dir_of(tj, a, b)) || (dir_of(ti, b, a) && dir_of(tj, b, a));
                    if same {
                        tris[j] = [tj[0], tj[2], tj[1]];
                        r.flipped += 1;
                    }
                }
                done[j] = true;
                members.push(j);
                queue.push_back(j);
            }
        }
        let sub: Vec<[u32; 3]> = members.iter().map(|&i| tris[i]).collect();
        if signed_volume(&p, &sub) < 0.0 {
            for &i in &members {
                let t = tris[i];
                tris[i] = [t[0], t[2], t[1]];
            }
            r.inverted_components += 1;
        }
    }
    // holes
    for lp in boundary_loops(&tris) {
        let pts: Vec<DVec3> = lp.iter().map(|&i| p[i as usize]).collect();
        // fill faces must use each boundary edge a→b reversed: triangulate the reversed loop
        let rev: Vec<u32> = lp.iter().rev().cloned().collect();
        let rpts: Vec<DVec3> = pts.iter().rev().cloned().collect();
        match ear_clip(&rpts) {
            Some(f) => {
                for t in f {
                    tris.push([rev[t[0]], rev[t[1]], rev[t[2]]]);
                    r.fill_triangles += 1;
                }
            }
            None => {
                // fan from the centroid
                let c = pts.iter().fold(DVec3::ZERO, |s, q| s + *q) / pts.len() as f64;
                let mut pp = p.clone();
                pp.push(c);
                let ci = (pp.len() - 1) as u32;
                for k in 0..rev.len() {
                    tris.push([rev[k], rev[(k + 1) % rev.len()], ci]);
                    r.fill_triangles += 1;
                }
                let out = Mesh { v: pp, t: tris };
                return finish(out, r, tol);
            }
        }
        r.holes_filled += 1;
    }
    finish(Mesh { v: p, t: tris }, r, tol)
}

fn finish(m: Mesh, mut r: RepairReport, tol: f64) -> (Mesh, RepairReport) {
    // a centroid fan may leave further holes: one more round is enough for simple cases
    r.after = analyze(&m, tol);
    (m, r)
}

/// Wall thickness at each triangle: distance along the inward normal to the next surface.
#[derive(Clone, Debug, Default)]
pub struct Thickness {
    pub per_triangle: Vec<f64>,
    /// area (mm²) of surface where the wall is thinner than the limit
    pub thin_area: f64,
    pub min: f64,
}

pub fn thickness(m: &Mesh, limit: f64) -> Thickness {
    let tris: Vec<[DVec3; 3]> = (0..m.t.len()).map(|i| m.tri(i)).collect();
    let tree = TriangleTree::new(tris.clone());
    let mut out = Thickness { min: f64::INFINITY, ..Default::default() };
    for (i, t) in tris.iter().enumerate() {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        let a = 0.5 * n.length();
        if a < 1e-12 {
            out.per_triangle.push(f64::INFINITY);
            continue;
        }
        let c = (t[0] + t[1] + t[2]) / 3.0;
        let d = -n.normalize();
        let th = tree.ray_all(c, d, 1e-6).into_iter().filter(|h| h.tri != i).map(|h| h.t).fold(f64::INFINITY, f64::min);
        if th < limit {
            out.thin_area += a;
        }
        out.min = out.min.min(th);
        out.per_triangle.push(th);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::fixtures;

    #[test]
    fn closed_cube_is_printable() {
        let a = analyze(&fixtures::cube(10.0), 1e-6);
        assert!(a.printable(), "{:?}", a);
        assert_eq!((a.components, a.holes, a.self_intersections), (1, 0, 0));
        assert!((a.volume - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn unwelded_holed_flipped_mesh_is_repaired() {
        let mut m = fixtures::cube(10.0);
        // explode into an STL-like soup, drop the top two faces, flip one side face
        let mut soup = Mesh::default();
        for (i, t) in m.t.iter().enumerate() {
            if i == 2 || i == 3 {
                continue;
            }
            let mut t = *t;
            if i == 6 {
                t.swap(1, 2);
            }
            let b = soup.v.len() as u32;
            for k in 0..3 {
                soup.v.push(m.v[t[k] as usize]);
            }
            soup.t.push([b, b + 1, b + 2]);
        }
        m = soup;
        let a = analyze(&m, 1e-6);
        assert_eq!(a.holes, 1);
        assert!(a.flipped_edges > 0 && !a.printable());
        let (fixed, r) = repair(&m, 1e-6);
        assert_eq!(r.holes_filled, 1);
        assert!(r.flipped >= 1);
        assert!(r.after.printable(), "{:?}", r.after);
        assert!((r.after.volume - 1000.0).abs() < 1e-6, "{}", r.after.volume);
        assert_eq!(fixed.t.len(), 12);
    }

    #[test]
    fn inverted_mesh_is_turned_outward_and_duplicates_dropped() {
        let mut m = fixtures::cube(10.0);
        for t in m.t.iter_mut() {
            t.swap(1, 2);
        }
        m.t.push(m.t[0]);
        m.t.push([0, 0, 1]);
        let (_, r) = repair(&m, 1e-6);
        assert_eq!((r.removed_duplicate, r.removed_degenerate, r.inverted_components), (1, 1, 1));
        assert!(r.after.printable() && r.after.volume > 0.0);
    }

    #[test]
    fn self_intersections_and_thin_walls() {
        let mut m = fixtures::cube(10.0);
        m.append(&fixtures::cuboid([5.0, 5.0, 5.0], [10.0, 10.0, 10.0]));
        assert!(analyze(&m, 1e-6).self_intersections > 0);
        let plate = fixtures::cuboid([0.0, 0.0, 0.0], [20.0, 20.0, 0.3]);
        let t = thickness(&plate, 0.4);
        assert!((t.min - 0.3).abs() < 1e-9, "{}", t.min);
        assert!(t.thin_area > 799.0, "{}", t.thin_area);
        assert_eq!(thickness(&fixtures::cube(10.0), 0.4).thin_area, 0.0);
    }

    #[test]
    fn holes_touching_at_a_vertex_are_two_loops() {
        let mut m = fixtures::cube(10.0);
        // drop the top (4,5,6,7) and the back triangle (2,3,7): both holes meet at vertex 7
        m.t.retain(|t| *t != [4, 5, 6] && *t != [4, 6, 7] && *t != [2, 3, 7]);
        for _ in 0..3 {
            assert_eq!(analyze(&m, 1e-6).holes, 2);
            let (_, r) = repair(&m, 1e-6);
            assert_eq!(r.holes_filled, 2);
            assert!(r.after.printable() && (r.after.volume - 1000.0).abs() < 1e-6);
        }
    }

    #[test]
    fn concave_hole_is_ear_clipped() {
        // an L-shaped loop
        let pts: Vec<DVec3> = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]].iter().map(|q| DVec3::new(q[0], q[1], 0.0)).collect();
        let t = ear_clip(&pts).unwrap();
        assert_eq!(t.len(), 4);
        let area: f64 = t.iter().map(|f| 0.5 * (pts[f[1]] - pts[f[0]]).cross(pts[f[2]] - pts[f[0]]).z).sum();
        assert!((area - 3.0).abs() < 1e-12);
    }
}
