//! Indexed triangle meshes with half-edge connectivity: welding and cleaning, manifold and
//! closedness checks, boundary loops and components, consistent orientation, exact mass
//! properties (volume, centroid, inertia tensor), normals and discrete curvature, Laplacian /
//! Taubin smoothing, quadric-error decimation, Loop subdivision, hole filling and plane
//! sections.
//!
//! The mesh is the exchange format between the polygon model (`csg::CPolygon`), imported STL
//! and STEP tessellations, the slicer and the simulation meshers.

use super::csg::CPolygon;
use super::linalg::Matrix;
use super::math::*;
use super::triangulate::triangulate;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    pub pos: Vec<V3>,
    pub tris: Vec<[u32; 3]>,
}

/// One side of an edge, inside one triangle: runs from the previous half-edge's `to` vertex to
/// `to`.
#[derive(Clone, Copy, Debug)]
pub struct HalfEdge {
    pub to: u32,
    pub next: u32,
    pub prev: u32,
    /// the opposite half-edge, NONE on a boundary (or a non-manifold edge)
    pub twin: u32,
    pub face: u32,
}

/// Half-edge connectivity of a mesh: half-edge 3·f + k runs from tris[f][k] to tris[f][k+1].
#[derive(Clone, Debug, Default)]
pub struct Connectivity {
    pub he: Vec<HalfEdge>,
    /// one outgoing half-edge per vertex (a boundary one if there is any), NONE if unused
    pub out: Vec<u32>,
    /// edges used by more than two triangles, or twice in the same direction
    pub non_manifold: Vec<(u32, u32)>,
}

impl Connectivity {
    pub fn from(vertices: usize, tris: &[[u32; 3]]) -> Connectivity {
        let mut he = Vec::with_capacity(tris.len() * 3);
        for (f, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let base = 3 * f as u32;
                he.push(HalfEdge { to: t[(k + 1) % 3], next: base + ((k as u32 + 1) % 3), prev: base + ((k as u32 + 2) % 3), twin: NONE, face: f as u32 });
            }
        }
        let mut map: HashMap<(u32, u32), Vec<u32>> = HashMap::with_capacity(he.len());
        for (i, h) in he.iter().enumerate() {
            let from = he[h.prev as usize].to;
            map.entry((from, h.to)).or_default().push(i as u32);
        }
        let mut non_manifold = vec![];
        for (&(a, b), list) in &map {
            if list.len() > 1 {
                if a < b {
                    non_manifold.push((a, b));
                }
                continue;
            }
            if let Some(tw) = map.get(&(b, a)) {
                if tw.len() == 1 {
                    he[list[0] as usize].twin = tw[0];
                } else if a < b {
                    non_manifold.push((a, b));
                }
            }
        }
        non_manifold.sort();
        non_manifold.dedup();
        let mut out = vec![NONE; vertices];
        for (i, h) in he.iter().enumerate() {
            let from = he[h.prev as usize].to as usize;
            if out[from] == NONE || h.twin == NONE {
                out[from] = i as u32;
            }
        }
        Connectivity { he, out, non_manifold }
    }

    pub fn from_vertex(&self, h: u32) -> u32 {
        self.he[self.he[h as usize].prev as usize].to
    }

    /// The vertices around v (one ring), in order around the fan where it is manifold.
    pub fn ring(&self, v: u32) -> Vec<u32> {
        let start = self.out[v as usize];
        if start == NONE {
            return vec![];
        }
        let mut out = vec![];
        // walk clockwise from a boundary half-edge (or anywhere for interior vertices)
        let mut h = start;
        let mut guard = 0;
        loop {
            out.push(self.he[h as usize].to);
            // next outgoing half-edge around v: twin of prev
            let p = self.he[h as usize].prev;
            let tw = self.he[p as usize].twin;
            if tw == NONE {
                // boundary: also add the far end of the last face
                out.push(self.from_vertex(p));
                break;
            }
            h = tw;
            guard += 1;
            if h == start || guard > 1000 {
                break;
            }
        }
        out.dedup();
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        out
    }

    pub fn is_boundary_vertex(&self, v: u32) -> bool {
        let h = self.out[v as usize];
        h != NONE && self.he[h as usize].twin == NONE
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MassProps {
    pub volume: f64,
    pub area: f64,
    pub centroid: V3,
    /// inertia tensor about the centroid for unit density, rows of the symmetric matrix
    pub inertia: [[f64; 3]; 3],
}

impl MassProps {
    /// Principal moments (ascending) and axes.
    pub fn principal(&self) -> ([f64; 3], [V3; 3]) {
        let m = Matrix::from_rows(&self.inertia.iter().map(|r| r.to_vec()).collect::<Vec<_>>());
        let (vals, vecs) = m.sym_eigen();
        let ax = |k: usize| V3::new(vecs[(0, k)], vecs[(1, k)], vecs[(2, k)]);
        ([vals[0], vals[1], vals[2]], [ax(0), ax(1), ax(2)])
    }

    /// Radii of gyration about the principal axes.
    pub fn gyration(&self) -> [f64; 3] {
        let (m, _) = self.principal();
        m.map(|x| if self.volume > 0.0 { (x / self.volume).max(0.0).sqrt() } else { 0.0 })
    }
}

impl TriMesh {
    pub fn new(pos: Vec<V3>, tris: Vec<[u32; 3]>) -> TriMesh {
        TriMesh { pos, tris }
    }

    /// Triangles from convex polygons (fans), with vertices welded within `tol`.
    pub fn from_polygons(polys: &[CPolygon], tol: f64) -> TriMesh {
        let mut m = TriMesh::default();
        for p in polys {
            let base = m.pos.len() as u32;
            m.pos.extend(p.v.iter().map(|q| q.p));
            for i in 1..p.v.len().saturating_sub(1) {
                m.tris.push([base, base + i as u32, base + i as u32 + 1]);
            }
        }
        m.weld(tol);
        m.remove_degenerate();
        m
    }

    /// Back to polygons (one per triangle, flat normals).
    pub fn to_polygons(&self, tag: u32) -> Vec<CPolygon> {
        self.tris.iter().filter_map(|t| CPolygon::flat(&[self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]], tag)).collect()
    }

    pub fn tri(&self, f: usize) -> [V3; 3] {
        let t = self.tris[f];
        [self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]]
    }

    pub fn bbox(&self) -> BBox {
        let mut b = BBox::default();
        for p in &self.pos {
            b.add(*p);
        }
        b
    }

    pub fn connectivity(&self) -> Connectivity {
        Connectivity::from(self.pos.len(), &self.tris)
    }

    // -----------------------------------------------------------------------------------------
    // Cleaning
    // -----------------------------------------------------------------------------------------

    /// Merges vertices closer than tol (grid hashing; each vertex joins the first one found in
    /// its own or a neighbouring cell). Returns how many were merged.
    pub fn weld(&mut self, tol: f64) -> usize {
        let tol = tol.max(1e-300);
        let cell = |p: V3| ((p.x / tol).floor() as i64, (p.y / tol).floor() as i64, (p.z / tol).floor() as i64);
        let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
        let mut remap = vec![0u32; self.pos.len()];
        let mut kept: Vec<V3> = vec![];
        for (i, p) in self.pos.iter().enumerate() {
            let c = cell(*p);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(list) = grid.get(&(c.0 + dx, c.1 + dy, c.2 + dz)) {
                            for &k in list {
                                if (kept[k as usize] - *p).length() <= tol {
                                    found = Some(k);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
            remap[i] = match found {
                Some(k) => k,
                None => {
                    kept.push(*p);
                    let k = kept.len() as u32 - 1;
                    grid.entry(c).or_default().push(k);
                    k
                }
            };
        }
        let merged = self.pos.len() - kept.len();
        self.pos = kept;
        for t in &mut self.tris {
            for v in t.iter_mut() {
                *v = remap[*v as usize];
            }
        }
        merged
    }

    /// Drops triangles with repeated vertices or (nearly) zero area, and duplicates.
    pub fn remove_degenerate(&mut self) -> usize {
        let before = self.tris.len();
        let diag = self.bbox().diagonal().max(1e-300);
        let mut seen = HashSet::new();
        let pos = &self.pos;
        self.tris.retain(|t| {
            if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                return false;
            }
            let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
            if (b - a).cross(c - a).length() <= 1e-14 * diag * diag {
                return false;
            }
            let mut k = *t;
            k.sort();
            seen.insert(k)
        });
        before - self.tris.len()
    }

    /// Removes vertices no triangle uses.
    pub fn compact(&mut self) {
        let mut used = vec![NONE; self.pos.len()];
        let mut pos = vec![];
        for t in &mut self.tris {
            for v in t.iter_mut() {
                if used[*v as usize] == NONE {
                    used[*v as usize] = pos.len() as u32;
                    pos.push(self.pos[*v as usize]);
                }
                *v = used[*v as usize];
            }
        }
        self.pos = pos;
    }

    // -----------------------------------------------------------------------------------------
    // Topology
    // -----------------------------------------------------------------------------------------

    /// Every edge used by exactly two triangles in opposite directions.
    pub fn is_closed(&self) -> bool {
        let c = self.connectivity();
        c.non_manifold.is_empty() && c.he.iter().all(|h| h.twin != NONE)
    }

    pub fn is_manifold(&self) -> bool {
        let c = self.connectivity();
        if !c.non_manifold.is_empty() {
            return false;
        }
        // every vertex fan is a single disk or half-disk: count fans by walking
        let mut seen = vec![false; c.he.len()];
        let mut fans = vec![0u32; self.pos.len()];
        for start in 0..c.he.len() {
            if seen[start] {
                continue;
            }
            let v = c.from_vertex(start as u32) as usize;
            // walk around v in both directions from `start`
            let mut h = start as u32;
            loop {
                seen[h as usize] = true;
                let tw = c.he[c.he[h as usize].prev as usize].twin;
                if tw == NONE || tw == start as u32 {
                    break;
                }
                if seen[tw as usize] {
                    break;
                }
                h = tw;
            }
            let mut h = start as u32;
            loop {
                let tw = c.he[h as usize].twin;
                if tw == NONE {
                    break;
                }
                let n = c.he[tw as usize].next;
                if seen[n as usize] {
                    break;
                }
                seen[n as usize] = true;
                h = n;
            }
            fans[v] += 1;
        }
        fans.iter().all(|f| *f <= 1)
    }

    /// The boundary loops as vertex chains (each loop runs along its triangles' edges).
    pub fn boundary_loops(&self) -> Vec<Vec<u32>> {
        let c = self.connectivity();
        let mut next_of: HashMap<u32, Vec<u32>> = HashMap::new();
        for h in &c.he {
            if h.twin == NONE {
                // boundary edge from → to; the loop walks it backwards so holes run opposite
                // to their triangles (counter-clockwise around the hole seen from outside)
                let from = c.he[h.prev as usize].to;
                next_of.entry(h.to).or_default().push(from);
            }
        }
        let mut loops = vec![];
        let mut keys: Vec<u32> = next_of.keys().copied().collect();
        keys.sort();
        for start in keys {
            while next_of.get(&start).is_some_and(|v| !v.is_empty()) {
                let mut lp = vec![start];
                let mut cur = start;
                while let Some(list) = next_of.get_mut(&cur) {
                    let Some(nx) = list.pop() else { break };
                    if nx == start {
                        break;
                    }
                    lp.push(nx);
                    cur = nx;
                    if lp.len() > self.pos.len() {
                        break;
                    }
                }
                loops.push(lp);
            }
        }
        loops
    }

    /// Triangle sets connected through shared edges.
    pub fn components(&self) -> Vec<Vec<usize>> {
        let c = self.connectivity();
        let mut comp = vec![usize::MAX; self.tris.len()];
        let mut out = vec![];
        for s in 0..self.tris.len() {
            if comp[s] != usize::MAX {
                continue;
            }
            let id = out.len();
            let mut list = vec![];
            let mut stack = vec![s];
            comp[s] = id;
            while let Some(f) = stack.pop() {
                list.push(f);
                for k in 0..3 {
                    let tw = c.he[3 * f + k].twin;
                    if tw != NONE {
                        let g = c.he[tw as usize].face as usize;
                        if comp[g] == usize::MAX {
                            comp[g] = id;
                            stack.push(g);
                        }
                    }
                }
            }
            out.push(list);
        }
        out
    }

    /// V − E + F.
    pub fn euler(&self) -> i64 {
        let mut edges = HashSet::new();
        let mut used = HashSet::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                edges.insert((a.min(b), a.max(b)));
                used.insert(a);
            }
        }
        used.len() as i64 - edges.len() as i64 + self.tris.len() as i64
    }

    /// Genus of a closed connected manifold: (2 − χ) / 2.
    pub fn genus(&self) -> i64 {
        (2 - self.euler()) / 2
    }

    /// Makes neighbouring triangles agree in orientation (flood fill across edges), then turns
    /// each closed component outward (positive volume). Returns how many triangles flipped.
    pub fn orient(&mut self) -> usize {
        // undirected edge → triangles
        let mut edge_tris: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (f, t) in self.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                edge_tris.entry((a.min(b), a.max(b))).or_default().push(f);
            }
        }
        let has_dir = |t: &[u32; 3], a: u32, b: u32| (0..3).any(|k| t[k] == a && t[(k + 1) % 3] == b);
        let mut done = vec![false; self.tris.len()];
        let mut flipped = 0;
        for s in 0..self.tris.len() {
            if done[s] {
                continue;
            }
            done[s] = true;
            let mut comp = vec![s];
            let mut stack = vec![s];
            while let Some(f) = stack.pop() {
                let t = self.tris[f];
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    for &g in &edge_tris[&(a.min(b), a.max(b))] {
                        if done[g] {
                            continue;
                        }
                        // a consistent neighbour runs the shared edge b → a
                        if has_dir(&self.tris[g], a, b) {
                            self.tris[g].swap(1, 2);
                            flipped += 1;
                        }
                        done[g] = true;
                        comp.push(g);
                        stack.push(g);
                    }
                }
            }
            // outward: positive signed volume
            let vol: f64 = comp
                .iter()
                .map(|&f| {
                    let [a, b, c] = self.tri(f);
                    a.dot(b.cross(c))
                })
                .sum();
            if vol < 0.0 {
                for &f in &comp {
                    self.tris[f].swap(1, 2);
                }
                flipped += comp.len();
            }
        }
        flipped
    }

    // -----------------------------------------------------------------------------------------
    // Measures
    // -----------------------------------------------------------------------------------------

    pub fn area(&self) -> f64 {
        (0..self.tris.len())
            .map(|f| {
                let [a, b, c] = self.tri(f);
                (b - a).cross(c - a).length() * 0.5
            })
            .sum()
    }

    /// Signed volume (positive for an outward-oriented closed mesh).
    pub fn volume(&self) -> f64 {
        (0..self.tris.len())
            .map(|f| {
                let [a, b, c] = self.tri(f);
                a.dot(b.cross(c))
            })
            .sum::<f64>()
            / 6.0
    }

    /// Volume, centroid and inertia tensor of the enclosed solid (Eberly's polyhedral mass
    /// properties: exact for closed outward meshes).
    pub fn mass_props(&self) -> MassProps {
        fn sub(w0: f64, w1: f64, w2: f64) -> (f64, f64, f64, f64, f64, f64) {
            let t0 = w0 + w1;
            let f1 = t0 + w2;
            let t1 = w0 * w0;
            let t2 = t1 + w1 * t0;
            let f2 = t2 + w2 * f1;
            let f3 = w0 * t1 + w1 * t2 + w2 * f2;
            let g0 = f2 + w0 * (f1 + w0);
            let g1 = f2 + w1 * (f1 + w1);
            let g2 = f2 + w2 * (f1 + w2);
            (f1, f2, f3, g0, g1, g2)
        }
        // translate towards the bounding-box centre for accuracy far from the origin
        let shift = self.bbox().center();
        let mut i = [0.0f64; 10];
        for f in 0..self.tris.len() {
            let [p0, p1, p2] = self.tri(f).map(|p| p - shift);
            let (a1, b1, c1) = (p1.x - p0.x, p1.y - p0.y, p1.z - p0.z);
            let (a2, b2, c2) = (p2.x - p0.x, p2.y - p0.y, p2.z - p0.z);
            let d0 = b1 * c2 - b2 * c1;
            let d1 = a2 * c1 - a1 * c2;
            let d2 = a1 * b2 - a2 * b1;
            let (f1x, f2x, f3x, g0x, g1x, g2x) = sub(p0.x, p1.x, p2.x);
            let (_, f2y, f3y, g0y, g1y, g2y) = sub(p0.y, p1.y, p2.y);
            let (_, f2z, f3z, g0z, g1z, g2z) = sub(p0.z, p1.z, p2.z);
            i[0] += d0 * f1x;
            i[1] += d0 * f2x;
            i[2] += d1 * f2y;
            i[3] += d2 * f2z;
            i[4] += d0 * f3x;
            i[5] += d1 * f3y;
            i[6] += d2 * f3z;
            i[7] += d0 * (p0.y * g0x + p1.y * g1x + p2.y * g2x);
            i[8] += d1 * (p0.z * g0y + p1.z * g1y + p2.z * g2y);
            i[9] += d2 * (p0.x * g0z + p1.x * g1z + p2.x * g2z);
        }
        let mult = [1.0 / 6.0, 1.0 / 24.0, 1.0 / 24.0, 1.0 / 24.0, 1.0 / 60.0, 1.0 / 60.0, 1.0 / 60.0, 1.0 / 120.0, 1.0 / 120.0, 1.0 / 120.0];
        for k in 0..10 {
            i[k] *= mult[k];
        }
        let m = i[0];
        if m.abs() < 1e-300 {
            return MassProps { volume: 0.0, area: self.area(), centroid: shift, inertia: [[0.0; 3]; 3] };
        }
        let c = V3::new(i[1], i[2], i[3]) / m;
        let xx = i[5] + i[6] - m * (c.y * c.y + c.z * c.z);
        let yy = i[4] + i[6] - m * (c.z * c.z + c.x * c.x);
        let zz = i[4] + i[5] - m * (c.x * c.x + c.y * c.y);
        let xy = -(i[7] - m * c.x * c.y);
        let yz = -(i[8] - m * c.y * c.z);
        let xz = -(i[9] - m * c.z * c.x);
        MassProps { volume: m, area: self.area(), centroid: c + shift, inertia: [[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]] }
    }

    pub fn face_normals(&self) -> Vec<V3> {
        (0..self.tris.len())
            .map(|f| {
                let [a, b, c] = self.tri(f);
                safe_norm((b - a).cross(c - a), V3::Z)
            })
            .collect()
    }

    /// Angle-weighted vertex normals.
    pub fn vertex_normals(&self) -> Vec<V3> {
        let mut n = vec![V3::ZERO; self.pos.len()];
        for (f, t) in self.tris.iter().enumerate() {
            let p = self.tri(f);
            let fn_ = (p[1] - p[0]).cross(p[2] - p[0]);
            let fnn = safe_norm(fn_, V3::Z);
            for k in 0..3 {
                let (a, b) = (p[(k + 1) % 3] - p[k], p[(k + 2) % 3] - p[k]);
                let ang = a.angle_between(b);
                if ang.is_finite() {
                    n[t[k] as usize] += fnn * ang;
                }
            }
        }
        n.into_iter().map(|v| safe_norm(v, V3::Z)).collect()
    }

    /// Edges whose neighbouring faces meet at more than `angle` (radians), plus boundary edges.
    pub fn feature_edges(&self, angle: f64) -> Vec<(u32, u32)> {
        let c = self.connectivity();
        let fnm = self.face_normals();
        let cos = angle.cos();
        let mut out = vec![];
        for (i, h) in c.he.iter().enumerate() {
            let from = c.from_vertex(i as u32);
            if h.twin == NONE {
                out.push((from, h.to));
            } else if (i as u32) < h.twin {
                let g = c.he[h.twin as usize].face as usize;
                if fnm[h.face as usize].dot(fnm[g]) < cos {
                    out.push((from, h.to));
                }
            }
        }
        out
    }

    /// Discrete curvatures per vertex: Gaussian (angle defect over the mixed area) and mean
    /// (half the length of the cotangent Laplacian over the mixed area, signed by the normal).
    pub fn curvatures(&self) -> (Vec<f64>, Vec<f64>) {
        let n = self.pos.len();
        let mut angle_sum = vec![0.0; n];
        let mut area = vec![0.0; n];
        let mut lap = vec![V3::ZERO; n];
        for f in 0..self.tris.len() {
            let t = self.tris[f];
            let p = self.tri(f);
            let a = (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
            for k in 0..3 {
                let (i, j, l) = (k, (k + 1) % 3, (k + 2) % 3);
                let (u, v) = (p[j] - p[i], p[l] - p[i]);
                angle_sum[t[i] as usize] += u.angle_between(v);
                area[t[i] as usize] += a / 3.0;
                // cotangent of the angle at i weighs the opposite edge j–l
                let cot = u.dot(v) / u.cross(v).length().max(1e-300);
                let e = p[l] - p[j];
                lap[t[j] as usize] += e * (0.5 * cot);
                lap[t[l] as usize] -= e * (0.5 * cot);
            }
        }
        let c = self.connectivity();
        let normals = self.vertex_normals();
        let mut k_gauss = vec![0.0; n];
        let mut k_mean = vec![0.0; n];
        for v in 0..n {
            if area[v] <= 0.0 {
                continue;
            }
            let full = if c.out[v] != NONE && c.is_boundary_vertex(v as u32) { std::f64::consts::PI } else { std::f64::consts::TAU };
            k_gauss[v] = (full - angle_sum[v]) / area[v];
            // Δx = lap / A = −2 H n
            let hn = lap[v] / (2.0 * area[v]);
            k_mean[v] = hn.length() * if hn.dot(normals[v]) < 0.0 { 1.0 } else { -1.0 };
        }
        (k_gauss, k_mean)
    }

    // -----------------------------------------------------------------------------------------
    // Smoothing
    // -----------------------------------------------------------------------------------------

    fn neighbours(&self) -> Vec<Vec<u32>> {
        let mut nb: Vec<Vec<u32>> = vec![vec![]; self.pos.len()];
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                nb[a as usize].push(b);
                nb[b as usize].push(a);
            }
        }
        for l in &mut nb {
            l.sort_unstable();
            l.dedup();
        }
        nb
    }

    fn boundary_vertices(&self) -> Vec<bool> {
        let c = self.connectivity();
        let mut b = vec![false; self.pos.len()];
        for (i, h) in c.he.iter().enumerate() {
            if h.twin == NONE {
                b[h.to as usize] = true;
                b[c.from_vertex(i as u32) as usize] = true;
            }
        }
        b
    }

    /// Umbrella Laplacian smoothing: each vertex moves `lambda` of the way to the mean of its
    /// neighbours; boundary vertices stay unless `move_boundary`.
    pub fn smooth_laplacian(&mut self, lambda: f64, iterations: usize, move_boundary: bool) {
        let nb = self.neighbours();
        let fixed = if move_boundary { vec![false; self.pos.len()] } else { self.boundary_vertices() };
        for _ in 0..iterations {
            self.laplace_step(&nb, &fixed, lambda);
        }
    }

    fn laplace_step(&mut self, nb: &[Vec<u32>], fixed: &[bool], lambda: f64) {
        let old = self.pos.clone();
        for v in 0..self.pos.len() {
            if fixed[v] || nb[v].is_empty() {
                continue;
            }
            let m = nb[v].iter().fold(V3::ZERO, |s, &u| s + old[u as usize]) / nb[v].len() as f64;
            self.pos[v] = old[v] + (m - old[v]) * lambda;
        }
    }

    /// Taubin λ|μ smoothing: alternating shrink and inflate steps that smooth without the
    /// shrinkage of plain Laplacian smoothing.
    pub fn smooth_taubin(&mut self, lambda: f64, mu: f64, iterations: usize) {
        let nb = self.neighbours();
        let fixed = self.boundary_vertices();
        for _ in 0..iterations {
            self.laplace_step(&nb, &fixed, lambda);
            self.laplace_step(&nb, &fixed, mu);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Refinement
    // -----------------------------------------------------------------------------------------

    /// One step of Loop subdivision (smooth limit surface; boundaries follow the cubic
    /// B-spline rule).
    pub fn loop_subdivide(&self) -> TriMesh {
        let n = self.pos.len();
        // edges with their opposite vertices
        let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                edges.entry((a.min(b), a.max(b))).or_default().push(c);
            }
        }
        let mut pos = vec![V3::ZERO; n];
        let mut edge_vertex: HashMap<(u32, u32), u32> = HashMap::new();
        let mut boundary_nb: Vec<Vec<u32>> = vec![vec![]; n];
        let mut nb: Vec<Vec<u32>> = vec![vec![]; n];
        let mut keys: Vec<(u32, u32)> = edges.keys().copied().collect();
        keys.sort();
        for &(a, b) in &keys {
            nb[a as usize].push(b);
            nb[b as usize].push(a);
            let opp = &edges[&(a, b)];
            let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
            let p = if opp.len() == 2 {
                (pa + pb) * 0.375 + (self.pos[opp[0] as usize] + self.pos[opp[1] as usize]) * 0.125
            } else {
                boundary_nb[a as usize].push(b);
                boundary_nb[b as usize].push(a);
                (pa + pb) * 0.5
            };
            edge_vertex.insert((a, b), (n + edge_vertex.len()) as u32);
            pos.push(p);
        }
        for v in 0..n {
            let p = self.pos[v];
            pos[v] = if boundary_nb[v].len() == 2 {
                p * 0.75 + (self.pos[boundary_nb[v][0] as usize] + self.pos[boundary_nb[v][1] as usize]) * 0.125
            } else if !boundary_nb[v].is_empty() || nb[v].is_empty() {
                p // corner or non-manifold boundary vertex
            } else {
                let k = nb[v].len() as f64;
                let c = 0.375 + 0.25 * (std::f64::consts::TAU / k).cos();
                let beta = (0.625 - c * c) / k;
                p * (1.0 - k * beta) + nb[v].iter().fold(V3::ZERO, |s, &u| s + self.pos[u as usize]) * beta
            };
        }
        let ev = |a: u32, b: u32| edge_vertex[&(a.min(b), a.max(b))];
        let mut tris = Vec::with_capacity(self.tris.len() * 4);
        for t in &self.tris {
            let (a, b, c) = (t[0], t[1], t[2]);
            let (ab, bc, ca) = (ev(a, b), ev(b, c), ev(c, a));
            tris.push([a, ab, ca]);
            tris.push([b, bc, ab]);
            tris.push([c, ca, bc]);
            tris.push([ab, bc, ca]);
        }
        TriMesh { pos, tris }
    }

    /// Splits every edge longer than `max_len` at its midpoint (repeatedly), keeping the
    /// surface's shape.
    pub fn refine_edges(&mut self, max_len: f64) {
        for _ in 0..32 {
            let mut split: HashMap<(u32, u32), u32> = HashMap::new();
            for t in &self.tris {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    let key = (a.min(b), a.max(b));
                    if !split.contains_key(&key) && (self.pos[a as usize] - self.pos[b as usize]).length() > max_len {
                        self.pos.push((self.pos[a as usize] + self.pos[b as usize]) * 0.5);
                        split.insert(key, self.pos.len() as u32 - 1);
                    }
                }
            }
            if split.is_empty() {
                return;
            }
            let mut out = Vec::with_capacity(self.tris.len() * 2);
            for t in &self.tris {
                let m: Vec<Option<u32>> = (0..3).map(|k| split.get(&(t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]))).copied()).collect();
                match m.iter().filter(|x| x.is_some()).count() {
                    0 => out.push(*t),
                    3 => {
                        let (ab, bc, ca) = (m[0].unwrap(), m[1].unwrap(), m[2].unwrap());
                        out.push([t[0], ab, ca]);
                        out.push([t[1], bc, ab]);
                        out.push([t[2], ca, bc]);
                        out.push([ab, bc, ca]);
                    }
                    1 => {
                        let k = m.iter().position(|x| x.is_some()).unwrap();
                        let mid = m[k].unwrap();
                        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        out.push([a, mid, c]);
                        out.push([mid, b, c]);
                    }
                    _ => {
                        // two split edges: k is the unsplit one
                        let k = m.iter().position(|x| x.is_none()).unwrap();
                        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        let mbc = m[(k + 1) % 3].unwrap();
                        let mca = m[(k + 2) % 3].unwrap();
                        out.push([a, b, mbc]);
                        out.push([a, mbc, mca]);
                        out.push([mca, mbc, c]);
                    }
                }
            }
            self.tris = out;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Decimation
    // -----------------------------------------------------------------------------------------

    /// Quadric-error edge-collapse decimation (Garland–Heckbert) down to `target` triangles or
    /// until the next collapse would move the surface by more than `max_error`. Boundaries are
    /// kept in place by heavy boundary quadrics; collapses that would flip a triangle or
    /// pinch the topology are refused.
    pub fn decimate(&mut self, target: usize, max_error: f64) {
        let n = self.pos.len();
        let mut q = vec![[0.0f64; 10]; n];
        let add_plane = |q: &mut [f64; 10], nrm: V3, d: f64, w: f64| {
            let (a, b, c) = (nrm.x, nrm.y, nrm.z);
            let v = [a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d];
            for k in 0..10 {
                q[k] += v[k] * w;
            }
        };
        for f in 0..self.tris.len() {
            let [a, b, c] = self.tri(f);
            let nr = (b - a).cross(c - a);
            let area = nr.length() * 0.5;
            if area <= 0.0 {
                continue;
            }
            let nn = nr.normalize();
            let d = -nn.dot(a);
            for &v in &self.tris[f] {
                add_plane(&mut q[v as usize], nn, d, area);
            }
        }
        // boundary constraint planes through the edge, perpendicular to the face
        let conn = self.connectivity();
        for (i, h) in conn.he.iter().enumerate() {
            if h.twin != NONE {
                continue;
            }
            let a = conn.from_vertex(i as u32);
            let b = h.to;
            let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
            let [t0, t1, t2] = self.tri(h.face as usize);
            let fnrm = safe_norm((t1 - t0).cross(t2 - t0), V3::Z);
            let e = pb - pa;
            let pn = safe_norm(e.cross(fnrm), V3::X);
            let w = e.length_squared() * 1000.0;
            let d = -pn.dot(pa);
            add_plane(&mut q[a as usize], pn, d, w);
            add_plane(&mut q[b as usize], pn, d, w);
        }
        let eval = |q: &[f64; 10], p: V3| -> f64 {
            let (x, y, z) = (p.x, p.y, p.z);
            q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]
        };
        let optimum = |q: &[f64; 10], pa: V3, pb: V3| -> (V3, f64) {
            let a = Matrix::from_rows(&[vec![q[0], q[1], q[2]], vec![q[1], q[4], q[5]], vec![q[2], q[5], q[7]]]);
            let mut cands = vec![pa, pb, (pa + pb) * 0.5];
            let scale = (pa - pb).length().max(1e-12);
            if let Some(x) = a.solve(&[-q[3], -q[6], -q[8]]) {
                let p = V3::new(x[0], x[1], x[2]);
                // only trust the optimum near the edge
                if (p - (pa + pb) * 0.5).length() < 2.0 * scale {
                    cands.push(p);
                }
            }
            cands.into_iter().map(|p| (p, eval(q, p).max(0.0))).min_by(|x, y| x.1.partial_cmp(&y.1).unwrap()).unwrap()
        };
        // adjacency: vertex → triangles
        let mut vt: Vec<Vec<u32>> = vec![vec![]; n];
        for (f, t) in self.tris.iter().enumerate() {
            for &v in t {
                vt[v as usize].push(f as u32);
            }
        }
        let mut alive = vec![true; self.tris.len()];
        let mut alive_count = self.tris.len();
        let mut version = vec![0u32; n];
        #[derive(PartialEq)]
        struct Cand(f64, u32, u32, u32, u32, V3);
        impl Eq for Cand {}
        impl PartialOrd for Cand {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for Cand {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering {
                o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
            }
        }
        let mut heap = BinaryHeap::new();
        let push_edge = |heap: &mut BinaryHeap<Cand>, q: &Vec<[f64; 10]>, pos: &Vec<V3>, version: &Vec<u32>, a: u32, b: u32| {
            let mut qq = q[a as usize];
            for k in 0..10 {
                qq[k] += q[b as usize][k];
            }
            let (p, cost) = optimum(&qq, pos[a as usize], pos[b as usize]);
            heap.push(Cand(cost, a, b, version[a as usize], version[b as usize], p));
        };
        let mut seen = HashSet::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if seen.insert((a.min(b), a.max(b))) {
                    push_edge(&mut heap, &q, &self.pos, &version, a.min(b), a.max(b));
                }
            }
        }
        let tris_of = |vt: &Vec<Vec<u32>>, alive: &Vec<bool>, v: u32| -> Vec<u32> { vt[v as usize].iter().copied().filter(|&f| alive[f as usize]).collect() };
        while alive_count > target {
            let Some(Cand(cost, a, b, va, vb, p)) = heap.pop() else { break };
            if va != version[a as usize] || vb != version[b as usize] {
                continue;
            }
            if cost.sqrt() > max_error {
                // the cost is a squared distance times area: compare its root conservatively
                let ta = tris_of(&vt, &alive, a);
                let area_sum: f64 = ta.iter().map(|&f| {
                    let [x, y, z] = self.tri(f as usize);
                    (y - x).cross(z - x).length() * 0.5
                }).sum::<f64>().max(1e-300);
                if (cost / area_sum).sqrt() > max_error {
                    break;
                }
            }
            let ta = tris_of(&vt, &alive, a);
            let tb = tris_of(&vt, &alive, b);
            let shared: Vec<u32> = ta.iter().copied().filter(|f| tb.contains(f)).collect();
            if shared.is_empty() {
                continue;
            }
            // link condition: common neighbours of a and b are exactly the shared triangles'
            // third vertices
            let nbs = |ts: &[u32], v: u32| -> HashSet<u32> { ts.iter().flat_map(|&f| self.tris[f as usize]).filter(|&x| x != v).collect() };
            let na = nbs(&ta, a);
            let nb = nbs(&tb, b);
            let common: HashSet<u32> = na.intersection(&nb).copied().filter(|&x| x != a && x != b).collect();
            let opposite: HashSet<u32> = shared.iter().flat_map(|&f| self.tris[f as usize]).filter(|&x| x != a && x != b).collect();
            if common != opposite {
                continue;
            }
            // flip check on the triangles that survive
            let mut ok = true;
            for &f in ta.iter().chain(tb.iter()) {
                if shared.contains(&f) {
                    continue;
                }
                let t = self.tris[f as usize];
                let before = self.tri(f as usize);
                let after: Vec<V3> = t.iter().map(|&v| if v == a || v == b { p } else { self.pos[v as usize] }).collect();
                let n0 = (before[1] - before[0]).cross(before[2] - before[0]);
                let n1 = (after[1] - after[0]).cross(after[2] - after[0]);
                if n0.dot(n1) <= 0.0 || n1.length() < 1e-12 * n0.length() {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            // collapse b into a
            for &f in &shared {
                alive[f as usize] = false;
                alive_count -= 1;
            }
            for &f in &tb {
                if !alive[f as usize] {
                    continue;
                }
                for v in self.tris[f as usize].iter_mut() {
                    if *v == b {
                        *v = a;
                    }
                }
                vt[a as usize].push(f);
            }
            self.pos[a as usize] = p;
            let qb = q[b as usize];
            for k in 0..10 {
                q[a as usize][k] += qb[k];
            }
            version[a as usize] += 1;
            version[b as usize] += 1;
            vt[b as usize].clear();
            let mut nbrs: HashSet<u32> = HashSet::new();
            for &f in &vt[a as usize] {
                if alive[f as usize] {
                    for &v in &self.tris[f as usize] {
                        if v != a {
                            nbrs.insert(v);
                        }
                    }
                }
            }
            for v in nbrs {
                push_edge(&mut heap, &q, &self.pos, &version, a.min(v), a.max(v));
            }
        }
        let tris = std::mem::take(&mut self.tris);
        self.tris = tris.into_iter().zip(alive).filter(|x| x.1).map(|x| x.0).collect();
        self.compact();
    }

    // -----------------------------------------------------------------------------------------
    // Repair
    // -----------------------------------------------------------------------------------------

    /// Closes every boundary loop with triangles (triangulated in its best-fit plane, falling
    /// back to a fan). Returns how many holes were filled.
    pub fn fill_holes(&mut self, max_loop: usize) -> usize {
        let loops = self.boundary_loops();
        let mut filled = 0;
        for lp in loops {
            if lp.len() < 3 || lp.len() > max_loop {
                continue;
            }
            let pts: Vec<V3> = lp.iter().map(|&v| self.pos[v as usize]).collect();
            let Some((c, nrm, _)) = super::linalg::fit_plane(&pts) else { continue };
            let f = Frame::from_normal(c, nrm);
            let flat: Vec<V2> = pts.iter().map(|p| f.to_local(*p)).collect();
            let tris = triangulate(&flat, &[]);
            let new: Vec<[u32; 3]> = if tris.len() == lp.len() - 2 {
                tris.iter().map(|t| [lp[t[0]], lp[t[1]], lp[t[2]]]).collect()
            } else {
                // fan from the centroid
                self.pos.push(pts.iter().fold(V3::ZERO, |s, p| s + *p) / pts.len() as f64);
                let ci = self.pos.len() as u32 - 1;
                (0..lp.len()).map(|k| [lp[k], lp[(k + 1) % lp.len()], ci]).collect()
            };
            // orient the patch to agree with the boundary's triangles: the loop runs opposite
            // to its neighbours' edges, so the patch must contain the edges lp[k] → lp[k+1]
            let wants = |t: &[u32; 3]| (0..3).any(|k| (0..lp.len()).any(|j| t[k] == lp[j] && t[(k + 1) % 3] == lp[(j + 1) % lp.len()]));
            let agree = new.iter().filter(|t| wants(t)).count();
            let flip_all = agree == 0;
            for mut t in new {
                if flip_all {
                    t.swap(1, 2);
                }
                self.tris.push(t);
            }
            filled += 1;
        }
        filled
    }

    // -----------------------------------------------------------------------------------------
    // Sections
    // -----------------------------------------------------------------------------------------

    /// The polylines where the plane n·x = w cuts the mesh. Closed loops repeat their first
    /// point at the end. Vertices exactly on the plane count as above it, so every crossing
    /// lies strictly inside an edge and the chains join exactly.
    pub fn section(&self, n: V3, w: f64) -> Vec<Vec<V3>> {
        let d: Vec<f64> = self.pos.iter().map(|p| n.dot(*p) - w).collect();
        let above = |v: u32| d[v as usize] >= 0.0;
        let point = |a: u32, b: u32| {
            let (da, db) = (d[a as usize], d[b as usize]);
            let t = da / (da - db);
            self.pos[a as usize] + (self.pos[b as usize] - self.pos[a as usize]) * t
        };
        let key = |a: u32, b: u32| (a.min(b), a.max(b));
        // segments oriented so the material (triangle side) is consistent: from the edge where
        // the triangle goes from above to below, to the edge where it goes back
        let mut next: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        for t in &self.tris {
            let s: Vec<bool> = t.iter().map(|&v| above(v)).collect();
            let mut enter = None;
            let mut leave = None;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if s[k] && !s[(k + 1) % 3] {
                    enter = Some(key(a, b));
                } else if !s[k] && s[(k + 1) % 3] {
                    leave = Some(key(a, b));
                }
            }
            if let (Some(e), Some(l)) = (enter, leave) {
                next.insert(e, l);
            }
        }
        let mut used: HashSet<(u32, u32)> = HashSet::new();
        let mut out = vec![];
        // chains: start where no segment ends (open), then the remaining loops
        let ends: HashSet<(u32, u32)> = next.values().copied().collect();
        let mut starts: Vec<(u32, u32)> = next.keys().copied().filter(|k| !ends.contains(k)).collect();
        starts.sort();
        let mut rest: Vec<(u32, u32)> = next.keys().copied().collect();
        rest.sort();
        starts.extend(rest);
        for s in starts {
            if used.contains(&s) {
                continue;
            }
            let mut chain = vec![point(s.0, s.1)];
            let mut cur = s;
            used.insert(cur);
            while let Some(&nx) = next.get(&cur) {
                chain.push(point(nx.0, nx.1));
                if nx == s || used.contains(&nx) {
                    break;
                }
                used.insert(nx);
                cur = nx;
            }
            out.push(chain);
        }
        out
    }
}

/// A closed triangulated box (outward).
pub fn box_mesh(lo: V3, hi: V3) -> TriMesh {
    let p = |x: bool, y: bool, z: bool| V3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
    let pos = vec![p(false, false, false), p(true, false, false), p(true, true, false), p(false, true, false), p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)];
    let quads = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [2, 3, 7, 6], [1, 2, 6, 5], [0, 4, 7, 3]];
    let tris = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
    TriMesh { pos, tris }
}

/// A closed UV sphere (outward) with `seg` segments around and `rings` from pole to pole.
pub fn sphere_mesh(c: V3, r: f64, seg: usize, rings: usize) -> TriMesh {
    let mut pos = vec![c + V3::Z * r];
    for i in 1..rings {
        let lat = std::f64::consts::PI * i as f64 / rings as f64;
        for j in 0..seg {
            let lon = std::f64::consts::TAU * j as f64 / seg as f64;
            pos.push(c + V3::new(lat.sin() * lon.cos(), lat.sin() * lon.sin(), lat.cos()) * r);
        }
    }
    pos.push(c - V3::Z * r);
    let bottom = pos.len() as u32 - 1;
    let idx = |i: usize, j: usize| (1 + (i - 1) * seg + j % seg) as u32;
    let mut tris = vec![];
    for j in 0..seg {
        tris.push([0, idx(1, j), idx(1, j + 1)]);
        tris.push([bottom, idx(rings - 1, j + 1), idx(rings - 1, j)]);
    }
    for i in 1..rings - 1 {
        for j in 0..seg {
            tris.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
            tris.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    TriMesh { pos, tris }
}

/// A closed torus mesh (outward) about the z-axis.
pub fn torus_mesh(major: f64, minor: f64, nu: usize, nv: usize) -> TriMesh {
    let mut pos = vec![];
    for i in 0..nu {
        let u = std::f64::consts::TAU * i as f64 / nu as f64;
        for j in 0..nv {
            let v = std::f64::consts::TAU * j as f64 / nv as f64;
            pos.push(V3::new((major + minor * v.cos()) * u.cos(), (major + minor * v.cos()) * u.sin(), minor * v.sin()));
        }
    }
    let idx = |i: usize, j: usize| ((i % nu) * nv + j % nv) as u32;
    let mut tris = vec![];
    for i in 0..nu {
        for j in 0..nv {
            tris.push([idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)]);
            tris.push([idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    TriMesh { pos, tris }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn box_topology_and_mass() {
        let m = box_mesh(V3::ZERO, V3::new(2.0, 3.0, 4.0));
        assert!(m.is_closed() && m.is_manifold());
        assert_eq!(m.euler(), 2);
        assert_eq!(m.genus(), 0);
        let mp = m.mass_props();
        assert!((mp.volume - 24.0).abs() < 1e-12);
        assert!((mp.area - 52.0).abs() < 1e-12);
        assert!((mp.centroid - V3::new(1.0, 1.5, 2.0)).length() < 1e-12);
        // solid box: Ixx = m (b² + c²) / 12
        assert!((mp.inertia[0][0] - 24.0 * (9.0 + 16.0) / 12.0).abs() < 1e-9);
        assert!((mp.inertia[1][1] - 24.0 * (4.0 + 16.0) / 12.0).abs() < 1e-9);
        assert!(mp.inertia[0][1].abs() < 1e-9);
        let (pm, _) = mp.principal();
        assert!((pm[0] - 24.0 * 13.0 / 12.0).abs() < 1e-9);
    }

    #[test]
    fn mass_far_from_the_origin() {
        let mut m = box_mesh(V3::ZERO, V3::ONE);
        for p in &mut m.pos {
            *p += V3::splat(1e6);
        }
        let mp = m.mass_props();
        assert!((mp.volume - 1.0).abs() < 1e-6);
        assert!((mp.inertia[2][2] - 1.0 / 6.0).abs() < 1e-6);
    }

    #[test]
    fn sphere_and_torus() {
        let s = sphere_mesh(V3::new(1.0, 2.0, 3.0), 2.0, 64, 32);
        assert!(s.is_closed() && s.is_manifold());
        let mp = s.mass_props();
        let v = 4.0 / 3.0 * PI * 8.0;
        assert!((mp.volume - v).abs() < 0.01 * v);
        assert!((mp.centroid - V3::new(1.0, 2.0, 3.0)).length() < 1e-9);
        let (kg, km) = s.curvatures();
        let mid = 1 + 15 * 64;
        assert!((kg[mid] - 0.25).abs() < 0.02, "{}", kg[mid]);
        assert!((km[mid] - 0.5).abs() < 0.02, "{}", km[mid]);
        let t = torus_mesh(5.0, 1.0, 48, 24);
        assert!(t.is_closed() && t.is_manifold());
        assert_eq!(t.genus(), 1);
        let vol = 2.0 * PI * PI * 5.0;
        assert!((t.mass_props().volume - vol).abs() < 0.02 * vol);
    }

    #[test]
    fn welding_and_orientation() {
        let b = box_mesh(V3::ZERO, V3::ONE);
        // unshare every vertex, flip some triangles
        let mut soup = TriMesh::default();
        for (f, t) in b.tris.iter().enumerate() {
            let base = soup.pos.len() as u32;
            for &v in t {
                soup.pos.push(b.pos[v as usize] + V3::splat(1e-9 * (f % 3) as f64));
            }
            soup.tris.push(if f % 4 == 0 { [base, base + 2, base + 1] } else { [base, base + 1, base + 2] });
        }
        assert!(!soup.is_closed());
        soup.weld(1e-6);
        assert_eq!(soup.pos.len(), 8);
        let flipped = soup.orient();
        assert!(flipped > 0);
        assert!(soup.is_closed());
        assert!((soup.volume() - 1.0).abs() < 1e-6);
        // fully inverted mesh becomes outward
        let mut inv = b.clone();
        for t in &mut inv.tris {
            t.swap(1, 2);
        }
        inv.orient();
        assert!(inv.volume() > 0.0);
    }

    #[test]
    fn boundaries_and_holes() {
        let mut m = box_mesh(V3::ZERO, V3::ONE);
        m.tris.truncate(10); // remove the last face (two triangles)
        assert!(!m.is_closed());
        let loops = m.boundary_loops();
        assert_eq!(loops.len(), 1);
        assert_eq!(loops[0].len(), 4);
        assert_eq!(m.fill_holes(100), 1);
        assert!(m.is_closed());
        assert!((m.volume() - 1.0).abs() < 1e-12);
        let mut two = box_mesh(V3::ZERO, V3::ONE);
        let other = box_mesh(V3::splat(3.0), V3::splat(4.0));
        let off = two.pos.len() as u32;
        two.pos.extend(other.pos);
        two.tris.extend(other.tris.iter().map(|t| t.map(|v| v + off)));
        assert_eq!(two.components().len(), 2);
    }

    #[test]
    fn subdivision_and_smoothing() {
        let b = box_mesh(V3::splat(-1.0), V3::splat(1.0));
        let mut s = b.clone();
        for _ in 0..3 {
            s = s.loop_subdivide();
        }
        assert!(s.is_closed());
        assert_eq!(s.tris.len(), 12 * 64);
        // Loop subdivision shrinks towards a rounded shape inside the box
        assert!(s.volume() < 8.0 && s.volume() > 3.0, "{}", s.volume());
        let mut sph = sphere_mesh(V3::ZERO, 1.0, 32, 16);
        let v0 = sph.volume();
        let mut lap = sph.clone();
        lap.smooth_laplacian(0.5, 20, false);
        sph.smooth_taubin(0.5, -0.53, 20);
        // Taubin keeps the volume much better than plain Laplacian smoothing
        assert!((sph.volume() - v0).abs() < (lap.volume() - v0).abs());
        let mut r = box_mesh(V3::ZERO, V3::splat(4.0));
        r.refine_edges(1.0);
        assert!(r.is_closed());
        assert!((r.volume() - 64.0).abs() < 1e-9);
    }

    #[test]
    fn decimation_keeps_the_shape() {
        let mut s = sphere_mesh(V3::ZERO, 10.0, 64, 32);
        let before = s.tris.len();
        s.decimate(before / 8, f64::INFINITY);
        assert!(s.tris.len() <= before / 8 + 2, "{}", s.tris.len());
        assert!(s.is_closed() && s.is_manifold());
        for p in &s.pos {
            assert!((p.length() - 10.0).abs() < 0.6, "{}", p.length());
        }
        // a flat grid collapses to very few triangles without leaving its plane or boundary
        let mut g = TriMesh::default();
        let n = 10;
        for i in 0..=n {
            for j in 0..=n {
                g.pos.push(V3::new(i as f64, j as f64, 0.0));
            }
        }
        for i in 0..n {
            for j in 0..n {
                let a = (i * (n + 1) + j) as u32;
                let b = a + (n + 1) as u32;
                g.tris.push([a, b, b + 1]);
                g.tris.push([a, b + 1, a + 1]);
            }
        }
        g.decimate(2, 1e-6);
        assert!(g.tris.len() < 60, "{}", g.tris.len());
        assert!((g.area() - 100.0).abs() < 1e-9);
        assert!(g.pos.iter().all(|p| p.z.abs() < 1e-12));
    }

    #[test]
    fn plane_sections() {
        let s = sphere_mesh(V3::ZERO, 5.0, 48, 24);
        let cuts = s.section(V3::Z, 3.0);
        assert_eq!(cuts.len(), 1);
        let c = &cuts[0];
        assert!((c[0] - *c.last().unwrap()).length() < 1e-12, "closed loop");
        for p in c {
            assert!((p.z - 3.0).abs() < 1e-12);
            assert!(((p.x * p.x + p.y * p.y).sqrt() - 4.0).abs() < 0.05);
        }
        let t = torus_mesh(5.0, 1.0, 48, 24);
        assert_eq!(t.section(V3::Z, 0.0).len(), 2);
        assert_eq!(t.section(V3::X, 0.0).len(), 2);
        // a cut exactly through vertices still yields one closed loop
        let b = box_mesh(V3::ZERO, V3::ONE);
        let cuts = b.section(V3::Z, 1.0);
        assert!(cuts.len() <= 1);
        let cuts = b.section(V3::new(1.0, 1.0, 0.0).normalize(), 0.5f64.sqrt() * 1.0);
        assert_eq!(cuts.len(), 1);
    }

    #[test]
    fn features_and_normals() {
        let b = box_mesh(V3::ZERO, V3::ONE);
        let fe = b.feature_edges(0.5);
        assert_eq!(fe.len(), 12);
        let vn = b.vertex_normals();
        assert!((vn[6] - V3::ONE.normalize()).length() < 1e-12);
        let polys = b.to_polygons(7);
        let back = TriMesh::from_polygons(&polys, 1e-9);
        assert_eq!(back.pos.len(), 8);
        assert!(back.is_closed());
    }
}
