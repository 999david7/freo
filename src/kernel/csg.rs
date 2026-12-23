//! Solids as closed sets of convex planar polygons, combined with BSP-tree CSG
//! (after Evan Wallace's csg.js), using an index arena instead of pointers.

use super::math::*;

#[derive(Clone, Copy, Debug)]
pub struct CVertex {
    pub p: V3,
    pub n: V3,
}

impl CVertex {
    #[inline]
    pub fn lerp(&self, o: &CVertex, t: f64) -> CVertex {
        CVertex { p: self.p + (o.p - self.p) * t, n: self.n + (o.n - self.n) * t }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CPlane {
    pub n: V3,
    pub w: f64,
}

pub const EPS: f64 = 1e-5;

impl CPlane {
    pub fn flip(&mut self) {
        self.n = -self.n;
        self.w = -self.w;
    }

    pub fn newell(pts: &[V3]) -> Option<CPlane> {
        let k = pts.len();
        if k < 3 {
            return None;
        }
        let mut n = V3::ZERO;
        let mut c = V3::ZERO;
        for i in 0..k {
            let a = pts[i];
            let b = pts[(i + 1) % k];
            n.x += (a.y - b.y) * (a.z + b.z);
            n.y += (a.z - b.z) * (a.x + b.x);
            n.z += (a.x - b.x) * (a.y + b.y);
            c += a;
        }
        let l = n.length();
        if l < 1e-14 {
            return None;
        }
        n /= l;
        c /= k as f64;
        Some(CPlane { n, w: n.dot(c) })
    }
}

#[derive(Clone, Debug)]
pub struct CPolygon {
    pub v: Vec<CVertex>,
    pub plane: CPlane,
    pub tag: u32,
}

impl CPolygon {
    pub fn new(v: Vec<CVertex>, tag: u32) -> Option<CPolygon> {
        let pts: Vec<V3> = v.iter().map(|q| q.p).collect();
        let plane = CPlane::newell(&pts)?;
        Some(CPolygon { v, plane, tag })
    }

    pub fn flat(points: &[V3], tag: u32) -> Option<CPolygon> {
        let plane = CPlane::newell(points)?;
        Some(CPolygon { v: points.iter().map(|&p| CVertex { p, n: plane.n }).collect(), plane, tag })
    }

    pub fn flip(&mut self) {
        self.v.reverse();
        for q in &mut self.v {
            q.n = -q.n;
        }
        self.plane.flip();
    }

    pub fn flipped(&self) -> CPolygon {
        let mut c = self.clone();
        c.flip();
        c
    }

    pub fn transformed(&self, x: &Xform) -> CPolygon {
        let mut c = self.clone();
        for q in &mut c.v {
            q.p = x.point(q.p);
            q.n = safe_norm(x.vector(q.n), q.n);
        }
        let n = safe_norm(x.vector(self.plane.n), self.plane.n);
        c.plane = CPlane { n, w: n.dot(c.v[0].p) };
        if x.is_mirror() {
            c.v.reverse();
        }
        c
    }

    /// `*dst = self.transformed(x)`, reusing `dst`'s vertex storage.
    pub fn transform_into(&self, x: &Xform, dst: &mut CPolygon) {
        dst.v.clear();
        dst.v.extend(self.v.iter().map(|q| {
            let mut q = *q;
            q.p = x.point(q.p);
            q.n = safe_norm(x.vector(q.n), q.n);
            q
        }));
        let n = safe_norm(x.vector(self.plane.n), self.plane.n);
        dst.plane = CPlane { n, w: n.dot(dst.v[0].p) };
        dst.tag = self.tag;
        if x.is_mirror() {
            dst.v.reverse();
        }
    }

    pub fn centroid(&self) -> V3 {
        self.v.iter().fold(V3::ZERO, |s, q| s + q.p) / self.v.len().max(1) as f64
    }
}

const COPLANAR: u8 = 0;
thread_local! {
    /// Splits still allowed on this thread (`with_split_budget`); u64::MAX = no limit.
    static SPLIT_BUDGET: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    static SPLIT_EXHAUSTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with at most `budget` polygon splits on this thread. Returns None when the budget
/// ran out: badly conditioned input can make BSP operations split without end (and use all
/// memory); with a budget they stop early instead and the caller refuses the operation.
pub fn with_split_budget<T>(budget: u64, f: impl FnOnce() -> T) -> Option<T> {
    let prev = SPLIT_BUDGET.with(|b| b.replace(budget));
    let prev_ex = SPLIT_EXHAUSTED.with(|e| e.replace(false));
    let out = f();
    let exhausted = SPLIT_EXHAUSTED.with(|e| e.replace(prev_ex));
    SPLIT_BUDGET.with(|b| b.set(prev));
    (!exhausted).then_some(out)
}

fn exhausted() -> bool {
    SPLIT_EXHAUSTED.with(|e| e.get())
}

/// Polygon count from which a BSP subtree is built on its own thread, and how many levels deep.
const PAR_MIN: usize = 3000;
const PAR_DEPTH: u32 = 4;

const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

fn split(plane: &CPlane, poly: CPolygon, cf: &mut Vec<CPolygon>, cb: &mut Vec<CPolygon>, f: &mut Vec<CPolygon>, b: &mut Vec<CPolygon>) {
    // Most polygons lie wholly on one side: classify without allocating, and keep the
    // per-vertex classes (on the stack for ordinary polygons) only for the ones that are cut.
    let mut ptype = 0u8;
    let side = |q: &CVertex| {
        let t = plane.n.dot(q.p) - plane.w;
        if t < -EPS {
            BACK
        } else if t > EPS {
            FRONT
        } else {
            COPLANAR
        }
    };
    for q in &poly.v {
        ptype |= side(q);
    }
    let mut stack = [0u8; 16];
    let heap: Vec<u8>;
    let types: &[u8] = if ptype != SPANNING {
        &[]
    } else if poly.v.len() <= 16 {
        for (i, q) in poly.v.iter().enumerate() {
            stack[i] = side(q);
        }
        &stack[..poly.v.len()]
    } else {
        heap = poly.v.iter().map(side).collect();
        &heap
    };
    match ptype {
        COPLANAR => {
            if plane.n.dot(poly.plane.n) > 0.0 {
                cf.push(poly)
            } else {
                cb.push(poly)
            }
        }
        FRONT => f.push(poly),
        BACK => b.push(poly),
        _ if SPLIT_BUDGET.with(|bg| {
            let left = bg.get();
            if left == u64::MAX {
                return false;
            }
            if left == 0 {
                SPLIT_EXHAUSTED.with(|e| e.set(true));
                return true;
            }
            bg.set(left - 1);
            false
        }) =>
        {
            // out of budget: stop cutting (the result is discarded by `with_split_budget`)
            f.push(poly)
        }
        _ => {
            let n = poly.v.len();
            let mut fv = Vec::with_capacity(n + 1);
            let mut bv = Vec::with_capacity(n + 1);
            for i in 0..n {
                let j = (i + 1) % n;
                let (ti, tj) = (types[i], types[j]);
                let (vi, vj) = (poly.v[i], poly.v[j]);
                if ti != BACK {
                    fv.push(vi);
                }
                if ti != FRONT {
                    bv.push(vi);
                }
                if (ti | tj) == SPANNING {
                    let denom = plane.n.dot(vj.p - vi.p);
                    let t = if denom == 0.0 { 0.0 } else { (plane.w - plane.n.dot(vi.p)) / denom };
                    let nv = vi.lerp(&vj, t);
                    fv.push(nv);
                    bv.push(nv);
                }
            }
            if fv.len() >= 3 {
                f.push(CPolygon { v: fv, plane: poly.plane, tag: poly.tag });
            }
            if bv.len() >= 3 {
                b.push(CPolygon { v: bv, plane: poly.plane, tag: poly.tag });
            }
        }
    }
}

#[derive(Default)]
struct Node {
    plane: Option<CPlane>,
    front: Option<usize>,
    back: Option<usize>,
    polys: Vec<CPolygon>,
}

pub struct Bsp {
    nodes: Vec<Node>,
}

impl Bsp {
    pub fn new(polys: Vec<CPolygon>) -> Bsp {
        // A large tree builds its front and back halves on separate threads. The tree is the
        // same as the one `build` makes (each node splits the same list by the same plane);
        // only the order of the nodes in the arena differs. Under a split budget the
        // thread-local budget must see every split, so that case stays on this thread.
        if polys.len() >= PAR_MIN && SPLIT_BUDGET.with(|b| b.get()) == u64::MAX {
            return Self::new_par(polys, PAR_DEPTH);
        }
        let mut b = Bsp { nodes: vec![Node::default()] };
        b.build(polys);
        b
    }

    fn new_par(polys: Vec<CPolygon>, depth: u32) -> Bsp {
        if depth == 0 || polys.len() < PAR_MIN {
            let mut b = Bsp { nodes: vec![Node::default()] };
            b.build(polys);
            return b;
        }
        let pl = polys[0].plane;
        let (mut f, mut b, mut cf, mut cb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut it = polys.into_iter();
        // the polygon that defines the plane always stays in its node, even when its vertices are
        // off its own plane (bad input), so the tree always terminates
        cf.extend(it.next());
        for p in it {
            split(&pl, p, &mut cf, &mut cb, &mut f, &mut b);
        }
        cf.extend(cb);
        let mut root = Node { plane: Some(pl), front: None, back: None, polys: cf };
        let (front, back) = std::thread::scope(|s| {
            let front = (!f.is_empty()).then(|| s.spawn(move || Self::new_par(f, depth - 1)));
            let back = (!b.is_empty()).then(|| Self::new_par(b, depth - 1));
            (front.map(|h| h.join().expect("BSP worker")), back)
        });
        let mut nodes = vec![];
        let graft = |sub: Bsp, nodes: &mut Vec<Node>| -> usize {
            let off = nodes.len() + 1;
            nodes.extend(sub.nodes.into_iter().map(|mut n| {
                n.front = n.front.map(|i| i + off);
                n.back = n.back.map(|i| i + off);
                n
            }));
            off
        };
        if let Some(t) = front {
            root.front = Some(graft(t, &mut nodes));
        }
        if let Some(t) = back {
            root.back = Some(graft(t, &mut nodes));
        }
        let mut all = Vec::with_capacity(nodes.len() + 1);
        all.push(root);
        all.extend(nodes);
        Bsp { nodes: all }
    }

    pub fn build(&mut self, polys: Vec<CPolygon>) {
        let mut stack = vec![(0usize, polys)];
        while let Some((ni, ps)) = stack.pop() {
            if ps.is_empty() || exhausted() {
                continue;
            }
            let fresh = self.nodes[ni].plane.is_none();
            if fresh {
                self.nodes[ni].plane = Some(ps[0].plane);
            }
            let pl = self.nodes[ni].plane.unwrap();
            let (mut f, mut b, mut cf, mut cb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut it = ps.into_iter();
            if fresh {
                // the polygon that defines the plane always stays in its node, even when its
                // vertices are off its own plane (bad input): every node consumes a polygon, so
                // the tree always terminates instead of growing without bound
                cf.extend(it.next());
            }
            for p in it {
                split(&pl, p, &mut cf, &mut cb, &mut f, &mut b);
            }
            self.nodes[ni].polys.extend(cf);
            self.nodes[ni].polys.extend(cb);
            if !f.is_empty() {
                let fi = match self.nodes[ni].front {
                    Some(i) => i,
                    None => {
                        self.nodes.push(Node::default());
                        let i = self.nodes.len() - 1;
                        self.nodes[ni].front = Some(i);
                        i
                    }
                };
                stack.push((fi, f));
            }
            if !b.is_empty() {
                let bi = match self.nodes[ni].back {
                    Some(i) => i,
                    None => {
                        self.nodes.push(Node::default());
                        let i = self.nodes.len() - 1;
                        self.nodes[ni].back = Some(i);
                        i
                    }
                };
                stack.push((bi, b));
            }
        }
    }

    pub fn invert(&mut self) {
        for n in &mut self.nodes {
            for p in &mut n.polys {
                p.flip();
            }
            if let Some(pl) = &mut n.plane {
                pl.flip();
            }
            std::mem::swap(&mut n.front, &mut n.back);
        }
    }

    pub fn clip_polygons(&self, polys: Vec<CPolygon>) -> Vec<CPolygon> {
        let mut result = Vec::new();
        let mut stack = vec![(0usize, polys)];
        while let Some((ni, ps)) = stack.pop() {
            if exhausted() {
                break;
            }
            let node = &self.nodes[ni];
            let Some(pl) = node.plane else {
                result.extend(ps);
                continue;
            };
            let (mut f, mut b, mut cf, mut cb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for p in ps {
                split(&pl, p, &mut cf, &mut cb, &mut f, &mut b);
            }
            f.extend(cf);
            b.extend(cb);
            if !f.is_empty() {
                match node.front {
                    Some(fi) => stack.push((fi, f)),
                    None => result.extend(f),
                }
            }
            if !b.is_empty() {
                if let Some(bi) = node.back {
                    stack.push((bi, b));
                }
            }
        }
        result
    }

    pub fn clip_to(&mut self, other: &Bsp) {
        for i in 0..self.nodes.len() {
            let ps = std::mem::take(&mut self.nodes[i].polys);
            self.nodes[i].polys = other.clip_polygons(ps);
        }
    }

    pub fn all_polygons(&self) -> Vec<CPolygon> {
        self.nodes.iter().flat_map(|n| n.polys.iter().cloned()).collect()
    }
}

pub fn bbox(polys: &[CPolygon]) -> BBox {
    let mut b = BBox::default();
    for p in polys {
        for q in &p.v {
            b.add(q.p);
        }
    }
    b
}

pub fn union(a: &[CPolygon], b: &[CPolygon]) -> Vec<CPolygon> {
    if a.is_empty() {
        return b.to_vec();
    }
    if b.is_empty() {
        return a.to_vec();
    }
    if !bbox(a).intersects(&bbox(b), 1e-6) {
        return [a, b].concat();
    }
    let mut aa = Bsp::new(a.to_vec());
    let mut bb = Bsp::new(b.to_vec());
    aa.clip_to(&bb);
    bb.clip_to(&aa);
    bb.invert();
    bb.clip_to(&aa);
    bb.invert();
    aa.build(bb.all_polygons());
    aa.all_polygons()
}

pub fn subtract(a: &[CPolygon], b: &[CPolygon]) -> Vec<CPolygon> {
    if a.is_empty() || b.is_empty() {
        return a.to_vec();
    }
    if !bbox(a).intersects(&bbox(b), 1e-6) {
        return a.to_vec();
    }
    let mut aa = Bsp::new(a.to_vec());
    let mut bb = Bsp::new(b.to_vec());
    aa.invert();
    aa.clip_to(&bb);
    bb.clip_to(&aa);
    bb.invert();
    bb.clip_to(&aa);
    bb.invert();
    aa.build(bb.all_polygons());
    aa.invert();
    aa.all_polygons()
}

/// Splits `a` into the polygons whose bounding box touches `bx` and the ones that lie clear of it.
fn near_far(a: &[CPolygon], bx: &BBox) -> (Vec<CPolygon>, Vec<CPolygon>) {
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for p in a {
        let mut pb = BBox::default();
        for q in &p.v {
            pb.add(q.p);
        }
        if pb.intersects(bx, 1e-6) {
            near.push(p.clone())
        } else {
            far.push(p.clone())
        }
    }
    (near, far)
}

fn area(p: &CPolygon) -> f64 {
    let mut n = V3::ZERO;
    for i in 1..p.v.len().saturating_sub(1) {
        n += (p.v[i].p - p.v[0].p).cross(p.v[i + 1].p - p.v[0].p);
    }
    n.length() * 0.5
}

/// Joins `a` and `b` along an edge they share (b runs it the other way) if the joined polygon is
/// still convex; collinear vertices of the result are dropped.
fn join_convex(a: &CPolygon, b: &CPolygon) -> Option<CPolygon> {
    let (na, nb) = (a.v.len(), b.v.len());
    let same = |p: V3, q: V3| (p - q).length_squared() < 1e-20;
    for i in 0..na {
        let (p0, p1) = (a.v[i].p, a.v[(i + 1) % na].p);
        for j in 0..nb {
            if !(same(b.v[j].p, p1) && same(b.v[(j + 1) % nb].p, p0)) {
                continue;
            }
            // a from p1 round to p0, then b from p0 round to p1 (without repeating the shared ends)
            let mut v: Vec<CVertex> = (0..na).map(|k| a.v[(i + 1 + k) % na]).collect();
            v.extend((0..nb.saturating_sub(2)).map(|k| b.v[(j + 2 + k) % nb]));
            // drop collinear vertices
            let n = a.plane.n;
            let mut changed = true;
            while changed && v.len() > 3 {
                changed = false;
                for k in 0..v.len() {
                    let (pa, pb, pc) = (v[(k + v.len() - 1) % v.len()].p, v[k].p, v[(k + 1) % v.len()].p);
                    let cr = (pb - pa).cross(pc - pb);
                    if cr.length() <= 1e-9 * (pb - pa).length().max(1e-9) * (pc - pb).length().max(1e-9) + 1e-14 {
                        v.remove(k);
                        changed = true;
                        break;
                    }
                }
            }
            // convex: every corner turns the same way as the polygon's normal
            let ok = (0..v.len()).all(|k| {
                let (pa, pb, pc) = (v[(k + v.len() - 1) % v.len()].p, v[k].p, v[(k + 1) % v.len()].p);
                (pb - pa).cross(pc - pb).dot(n) > -1e-12
            });
            if !ok || v.len() < 3 {
                return None;
            }
            return Some(CPolygon { v, plane: a.plane, tag: a.tag });
        }
    }
    None
}

/// Joins the pieces of one split polygon back into as few convex polygons as possible.
fn rejoin(mut parts: Vec<CPolygon>) -> Vec<CPolygon> {
    if parts.len() < 2 || parts.len() > 4000 {
        return parts;
    }
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                if let Some(u) = join_convex(&parts[i], &parts[j]) {
                    parts[i] = u;
                    parts.swap_remove(j);
                    merged = true;
                    break 'outer;
                }
            }
        }
    }
    parts
}

/// Clips each polygon by `tree` on its own: a polygon that comes through whole (it was only split
/// by planes that pass by it, nothing was removed) is kept as the original, unsplit polygon.
fn clip_whole(tree: &Bsp, polys: Vec<CPolygon>) -> Vec<CPolygon> {
    let mut out = Vec::with_capacity(polys.len());
    for p in polys {
        let a0 = area(&p);
        let parts = tree.clip_polygons(vec![p.clone()]);
        let a1: f64 = parts.iter().map(area).sum();
        if parts.len() > 1 && (a1 - a0).abs() <= 1e-9 * a0.max(1e-12) {
            out.push(p)
        } else {
            out.extend(rejoin(parts))
        }
    }
    out
}

/// `Bsp::clip_to` with `clip_whole`.
/// The tool's polygons outside the solid `aa`, with coplanar faces resolved as by
/// `clip_to, invert, clip_to, invert` on the tool's tree, but on the tool's original polygons:
/// building a tree of a non-convex tool would split its faces by its own planes. A polygon that
/// survives whole is kept as it was.
fn clip_tool_whole(aa: &Bsp, polys: &[CPolygon]) -> Vec<CPolygon> {
    let mut out = Vec::with_capacity(polys.len());
    for p in polys {
        let a0 = area(p);
        let mut ps = aa.clip_polygons(vec![p.clone()]);
        if ps.is_empty() {
            continue;
        }
        for q in &mut ps {
            q.flip();
        }
        let mut ps = aa.clip_polygons(ps);
        for q in &mut ps {
            q.flip();
        }
        let a1: f64 = ps.iter().map(area).sum();
        if ps.len() > 1 && (a1 - a0).abs() <= 1e-9 * a0.max(1e-12) {
            out.push(p.clone())
        } else {
            out.extend(rejoin(ps))
        }
    }
    out
}

#[allow(dead_code)]
fn clip_to_whole(t: &mut Bsp, other: &Bsp) {
    for i in 0..t.nodes.len() {
        let ps = std::mem::take(&mut t.nodes[i].polys);
        t.nodes[i].polys = clip_whole(other, ps);
    }
}

/// Runs `x` here and `y` on a worker when the solid is large enough to be worth a thread (and
/// no split budget is counting on this thread); otherwise one after the other.
fn par_pair<X: Send, Y: Send>(x: impl FnOnce() -> X + Send, y: impl FnOnce() -> Y + Send, size: usize) -> (X, Y) {
    if size < PAR_MIN || SPLIT_BUDGET.with(|b| b.get()) != u64::MAX {
        let rx = x();
        return (rx, y());
    }
    std::thread::scope(|s| {
        let h = s.spawn(y);
        let rx = x();
        (rx, h.join().expect("CSG worker"))
    })
}

/// `subtract` for a small tool on a large solid (rounds, chamfers). The result is the same as
/// `subtract`, but the solid's polygons are only cut where the tool is: the polygons away from
/// the tool are kept whole, and the solid's BSP tree is used only to decide which parts of the
/// tool lie inside it, not to cut up the solid itself. This keeps the polygon count (and the time
/// of every later operation) from growing with each edge.
pub fn subtract_local(a: &[CPolygon], b: &[CPolygon]) -> Vec<CPolygon> {
    if a.is_empty() || b.is_empty() {
        return a.to_vec();
    }
    let bx = bbox(b);
    if !bbox(a).intersects(&bx, 1e-6) {
        return a.to_vec();
    }
    let (near, mut out) = near_far(a, &bx);
    let bb = Bsp::new(b.to_vec());
    // the solid's tree (on a worker while the solid's surface is clipped here)
    let (kept, mut aa) = par_pair(
        || clip_whole(&bb, near.into_iter().map(|p| p.flipped()).collect()),
        || {
            let mut aa = Bsp::new(a.to_vec());
            aa.invert();
            aa
        },
        a.len(),
    );
    // the solid's surface outside the tool (clipped as the inverted solid, like `subtract`)
    out.extend(kept.into_iter().map(|p| p.flipped()));
    // the tool's surface inside the solid, decided by the whole solid's tree
    drop(bb);
    out.extend(tool_pieces(&mut aa, a, b, true));
    out
}

/// `union` for a small tool on a large solid (concave rounds and chamfers), see `subtract_local`.
pub fn union_local(a: &[CPolygon], b: &[CPolygon]) -> Vec<CPolygon> {
    if a.is_empty() {
        return b.to_vec();
    }
    if b.is_empty() {
        return a.to_vec();
    }
    let bx = bbox(b);
    if !bbox(a).intersects(&bx, 1e-6) {
        return [a, b].concat();
    }
    let (near, mut out) = near_far(a, &bx);
    let bb = Bsp::new(b.to_vec());
    let (kept, mut aa) = par_pair(|| clip_whole(&bb, near), || Bsp::new(a.to_vec()), a.len());
    out.extend(kept);
    drop(bb);
    out.extend(tool_pieces(&mut aa, a, b, false));
    out
}

/// Winding numbers of a polygon soup, fast: a tree of its triangles where far clusters count as
/// dipoles (Barnes–Hut, as in Barill et al., "Fast Winding Numbers for Soups", 2018). The
/// generalized winding number is about 1 inside and 0 outside a closed surface and stays
/// meaningful for surfaces with small holes and stray slivers, where a BSP tree is not.
struct Winding {
    tris: Vec<[V3; 3]>,
    nodes: Vec<WNode>,
}

struct WNode {
    /// area-weighted centre, sum of the area vectors (½ a×b), radius about the centre
    c: V3,
    n: V3,
    r: f64,
    range: (usize, usize),
    kids: Option<(usize, usize)>,
}

impl Winding {
    fn new(polys: &[CPolygon]) -> Winding {
        let mut tris = Vec::new();
        for p in polys {
            for k in 1..p.v.len().saturating_sub(1) {
                tris.push([p.v[0].p, p.v[k].p, p.v[k + 1].p]);
            }
        }
        let mut w = Winding { tris, nodes: Vec::new() };
        let n = w.tris.len();
        if n > 0 {
            w.build(0, n);
        }
        w
    }

    fn build(&mut self, s: usize, e: usize) -> usize {
        let (mut c, mut n, mut a_sum) = (V3::ZERO, V3::ZERO, 0.0);
        let (mut lo, mut hi) = (V3::splat(f64::INFINITY), V3::splat(f64::NEG_INFINITY));
        for t in &self.tris[s..e] {
            let av = (t[1] - t[0]).cross(t[2] - t[0]) * 0.5;
            let a = av.length();
            c += (t[0] + t[1] + t[2]) / 3.0 * a;
            a_sum += a;
            n += av;
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        let c = if a_sum > 0.0 { c / a_sum } else { (lo + hi) * 0.5 };
        let r = self.tris[s..e].iter().flat_map(|t| t.iter()).map(|p| (*p - c).length()).fold(0.0, f64::max);
        let id = self.nodes.len();
        self.nodes.push(WNode { c, n, r, range: (s, e), kids: None });
        if e - s > 8 {
            let ext = hi - lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            let key = |t: &[V3; 3]| (t[0][axis] + t[1][axis] + t[2][axis]) / 3.0;
            let m = (s + e) / 2;
            self.tris[s..e].select_nth_unstable_by(m - s, |a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal));
            let l = self.build(s, m);
            let r = self.build(m, e);
            self.nodes[id].kids = Some((l, r));
        }
        id
    }

    fn at(&self, q: V3) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let mut sum = 0.0;
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let nd = &self.nodes[i];
            let d = nd.c - q;
            let dist = d.length();
            if dist > 2.0 * nd.r && dist > 0.0 {
                sum += nd.n.dot(d) / (dist * dist * dist);
                continue;
            }
            match nd.kids {
                Some((l, r)) => {
                    stack.push(l);
                    stack.push(r);
                }
                None => {
                    for t in &self.tris[nd.range.0..nd.range.1] {
                        let (a, b, c) = (t[0] - q, t[1] - q, t[2] - q);
                        let (la, lb, lc) = (a.length(), b.length(), c.length());
                        let num = a.dot(b.cross(c));
                        let den = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
                        sum += 2.0 * num.atan2(den);
                    }
                }
            }
        }
        sum / (4.0 * std::f64::consts::PI)
    }
}

/// The pieces of the tool's surface a local boolean keeps: for a cut the pieces inside the
/// solid (turned over), for an added tool the pieces outside it. The solid's tree `aa` (inverted
/// for a cut) splits the tool and makes the first decision; the solid's winding number then
/// checks it. A solid with open slivers (imported meshes) makes the tree misjudge whole regions
/// – a cut left a rod of its tool standing outside the part, an added boss lost faces. Only
/// clear cases are overruled (winding below 0.2 or above 0.8); doubtful pieces stay as the tree
/// decided.
fn tool_pieces(aa: &mut Bsp, solid: &[CPolygon], b: &[CPolygon], cut: bool) -> Vec<CPolygon> {
    let kept = clip_tool_whole(aa, b);
    aa.invert();
    let dropped = clip_tool_whole(aa, b);
    aa.invert();
    let w = Winding::new(solid);
    let eps = (bbox(solid).diagonal() * 1e-6).max(1e-7);
    // winding on both sides of a piece: (clearly inside, clearly outside) the solid. A piece on
    // the solid's own surface (coplanar faces) has one side in and one out and stays as the tree
    // decided.
    let sides = |p: &CPolygon| {
        let c = p.v.iter().fold(V3::ZERO, |s, v| s + v.p) / p.v.len() as f64;
        let (a, b) = (w.at(c + p.plane.n * eps), w.at(c - p.plane.n * eps));
        (a > 0.8 && b > 0.8, a < 0.2 && b < 0.2)
    };
    let mut out = Vec::with_capacity(kept.len());
    for p in kept {
        let (inside, outside) = sides(&p);
        // a cut keeps pieces inside the solid, an added tool pieces outside it
        if !(if cut { outside } else { inside }) {
            out.push(p);
        }
    }
    for p in dropped {
        let (inside, outside) = sides(&p);
        if if cut { inside } else { outside } {
            out.push(p);
        }
    }
    if cut {
        out.into_iter().map(|p| p.flipped()).collect()
    } else {
        out
    }
}

pub fn intersect(a: &[CPolygon], b: &[CPolygon]) -> Vec<CPolygon> {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    if !bbox(a).intersects(&bbox(b), 1e-6) {
        return vec![];
    }
    let mut aa = Bsp::new(a.to_vec());
    let mut bb = Bsp::new(b.to_vec());
    aa.invert();
    bb.clip_to(&aa);
    bb.invert();
    aa.clip_to(&bb);
    bb.clip_to(&aa);
    aa.build(bb.all_polygons());
    aa.invert();
    aa.all_polygons()
}

pub fn signed_volume(polys: &[CPolygon]) -> f64 {
    let mut vol = 0.0;
    for p in polys {
        if p.v.len() < 3 {
            continue;
        }
        let a = p.v[0].p;
        for i in 1..p.v.len() - 1 {
            vol += a.dot(p.v[i].p.cross(p.v[i + 1].p));
        }
    }
    vol / 6.0
}

/// Orient a closed solid outward and make smooth vertex normals agree with their faces.
pub fn orient_outward(polys: Vec<CPolygon>) -> Vec<CPolygon> {
    let mut polys = if signed_volume(&polys) < 0.0 { polys.into_iter().map(|p| p.flipped()).collect() } else { polys };
    for p in &mut polys {
        let n = p.plane.n;
        for q in &mut p.v {
            if q.n.dot(n) < 0.0 {
                q.n = -q.n;
            }
        }
    }
    polys
}

pub fn dedupe(vs: Vec<CVertex>) -> Vec<CVertex> {
    let mut out: Vec<CVertex> = Vec::with_capacity(vs.len());
    for v in vs {
        if let Some(l) = out.last() {
            if (l.p - v.p).length() < 1e-9 {
                continue;
            }
        }
        out.push(v);
    }
    if out.len() > 1 && (out[0].p - out[out.len() - 1].p).length() < 1e-9 {
        out.pop();
    }
    out
}

/// Planar quad, or two triangles when non-planar.
pub fn quad(a: CVertex, b: CVertex, c: CVertex, d: CVertex, tag: u32) -> Vec<CPolygon> {
    let pts = [a.p, b.p, c.p, d.p];
    if let Some(pl) = CPlane::newell(&pts) {
        if pts.iter().all(|p| (pl.n.dot(*p) - pl.w).abs() < 1e-7) {
            let v = dedupe(vec![a, b, c, d]);
            if v.len() >= 3 {
                return vec![CPolygon { v, plane: pl, tag }];
            }
            return vec![];
        }
    }
    let mut out = Vec::new();
    for tri in [vec![a, b, c], vec![a, c, d]] {
        let t = dedupe(tri);
        if t.len() >= 3 {
            if let Some(p) = CPolygon::new(t, tag) {
                out.push(p);
            }
        }
    }
    out
}
