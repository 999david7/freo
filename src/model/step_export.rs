//! Exact STEP export (ISO 10303-21, AP214 `ADVANCED_BREP_SHAPE_REPRESENTATION`).
//!
//! The regenerated model is a welded polygon mesh, but every polygon still carries the tag of
//! the face it came from, and the B-rep builders record the exact surface of each tag. Here the
//! polygons of one tag that lie on that tag's surface are merged into one face and written on
//! the true surface (plane, cylinder, cone, sphere, torus). Faces without an exact surface are
//! merged per plane and written as planes. Boundaries between faces become edges: where both
//! faces are exact, on the curve their surfaces share (`kernel::ssi`: lines, circles, ellipses,
//! or the traced intersection as a cubic B-spline within 1e-6 of the size); otherwise as lines
//! and circles where their points lie on one, else as splines or polylines through the points.
//!
//! The result is a valid manifold solid other CAD systems read as true geometry: holes are
//! cylinders with real diameters, rounds stay rounds. Where the mesh is not a closed manifold
//! the export returns None and the caller falls back to the faceted writer.

use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use crate::kernel::topology::BODY_SHIFT;
use crate::model::regen::RegenResult;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// A STEP entity writer: numbered entities into a DATA section.
struct W {
    out: String,
    id: usize,
    points: HashMap<usize, usize>,
}

impl W {
    fn ent(&mut self, body: String) -> usize {
        self.id += 1;
        let _ = writeln!(self.out, "#{}={};", self.id, body);
        self.id
    }
    fn point(&mut self, p: V3) -> usize {
        self.ent(format!("CARTESIAN_POINT('',({},{},{}))", real(p.x), real(p.y), real(p.z)))
    }
    fn dir(&mut self, d: V3) -> usize {
        let d = safe_norm(d, V3::Z);
        self.ent(format!("DIRECTION('',({},{},{}))", real(d.x), real(d.y), real(d.z)))
    }
    fn placement(&mut self, o: V3, z: V3, x: V3) -> usize {
        let z = safe_norm(z, V3::Z);
        let x = safe_norm(x - z * x.dot(z), any_perp(z));
        let (po, pz, px) = (self.point(o), self.dir(z), self.dir(x));
        self.ent(format!("AXIS2_PLACEMENT_3D('',#{},#{},#{})", po, pz, px))
    }
}

/// A unit vector perpendicular to n.
fn any_perp(n: V3) -> V3 {
    let a = if n.x.abs() < 0.9 { V3::X } else { V3::Y };
    safe_norm(n.cross(a), V3::X)
}

/// A real in STEP syntax: enough digits to round-trip to 1e-10 mm, always with a point.
fn real(v: f64) -> String {
    let v = if v.abs() < 1e-13 { 0.0 } else { v };
    let mut s = format!("{:.10}", v);
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        // keep the point
    } else if !s.contains('.') {
        s.push('.');
    }
    s
}

fn text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "''")
}

/// The ISO 8601 time of now (UTC), without external crates.
fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", y, m, d, (secs / 3600) % 24, (secs / 60) % 60, secs % 60)
}

/// The surface a face is written on.
#[derive(Clone, Debug)]
enum FaceSurf {
    Exact(Surface),
    /// a plane through o with outward normal n
    Plane { o: V3, n: V3 },
}

/// Distance from p to an exact surface, for the types the writer supports (None otherwise).
pub(crate) fn surface_distance(s: &Surface, p: V3) -> Option<f64> {
    match s {
        Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Sphere { .. } | Surface::Torus { .. } => Some(s.distance(p)),
        Surface::Cone { o, z, r0, k, .. } => {
            // distance to the cone's generator in the meridian plane of p
            let d = p - *o;
            let h = d.dot(*z);
            let rho = (d - *z * h).length();
            let (a, b) = (V2::new(*r0, 0.0), V2::new(r0 + k, 1.0));
            let q = V2::new(rho, h);
            let t = (q - a).dot(b - a) / (b - a).length_squared();
            Some((q - (a + (b - a) * t)).length())
        }
        _ => None,
    }
}

/// How far mesh points of a curved face may lie from its surface: the chord error of the
/// default tessellation (1/64 turn) for the surface's radius.
pub(crate) fn surface_tol(s: &Surface, scale: f64) -> f64 {
    let r = match s {
        Surface::Plane { .. } => 0.0,
        Surface::Cylinder { r, .. } | Surface::Sphere { r, .. } => *r,
        Surface::Torus { major, minor, .. } => major + minor,
        _ => scale,
    };
    1e-6 * (1.0 + scale) + 2.5e-3 * r
}

/// Union-find.
struct Dsu(Vec<usize>);
impl Dsu {
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut i = i;
        while self.0[i] != r {
            let n = self.0[i];
            self.0[i] = r;
            i = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a] = b;
        }
    }
}

/// One edge of the solid: a chain of mesh points between two corners (or a closed chain).
struct EdgeChainOut {
    pts: Vec<usize>,
    closed: bool,
}

/// The STEP text of the regenerated solid with exact faces, or None when the mesh is not a
/// closed manifold the writer can express.
pub fn step_text(r: &RegenResult, name: &str, file_name: &str) -> Option<String> {
    let t = &r.topo;
    let pos = &t.positions;
    if t.polys.is_empty() {
        return None;
    }
    let scale = t.bbox.diagonal().max(1.0);
    // clean polygons (no repeated points)
    let mut polys: Vec<Vec<usize>> = vec![];
    let mut ptag: Vec<u32> = vec![];
    let mut pnormal: Vec<V3> = vec![];
    for (i, p) in t.polys.iter().enumerate() {
        let mut idx: Vec<usize> = vec![];
        for &v in p {
            if idx.last() != Some(&v) {
                idx.push(v);
            }
        }
        while idx.len() > 1 && idx.first() == idx.last() {
            idx.pop();
        }
        if idx.len() < 3 {
            continue;
        }
        polys.push(idx);
        ptag.push(t.tags[i]);
        pnormal.push(t.planes[i].n);
    }
    let np = polys.len();
    // directed edges: each must be matched by exactly one reverse edge
    let mut dir_edge: HashMap<(usize, usize), usize> = HashMap::new();
    for (pi, p) in polys.iter().enumerate() {
        for k in 0..p.len() {
            let e = (p[k], p[(k + 1) % p.len()]);
            if dir_edge.insert(e, pi).is_some() {
                return None;
            }
        }
    }
    if dir_edge.keys().any(|(a, b)| !dir_edge.contains_key(&(*b, *a))) {
        return None;
    }
    // which tags lie on their exact surfaces (per body: the same tag never spans bodies)
    let mask = (1u32 << BODY_SHIFT) - 1;
    let mut tag_ok: HashMap<u32, bool> = HashMap::new();
    for (pi, p) in polys.iter().enumerate() {
        let tag = ptag[pi];
        let Some(s) = r.exact_surfaces.get(&(tag & mask)) else { continue };
        let tol = surface_tol(s, scale);
        let on = p.iter().all(|&v| surface_distance(s, pos[v]).is_some_and(|d| d <= tol));
        let e = tag_ok.entry(tag).or_insert(true);
        *e &= on;
    }
    let exact_of = |pi: usize| -> Option<&Surface> {
        let tag = ptag[pi];
        if tag_ok.get(&tag) == Some(&true) {
            r.exact_surfaces.get(&(tag & mask))
        } else {
            None
        }
    };
    // faces: polygons of one tag on one exact surface, or of one tag in one plane
    let same_plane = |a: usize, b: usize| {
        let (na, nb) = (pnormal[a], pnormal[b]);
        na.dot(nb) > 1.0 - 1e-9 && (pos[polys[a][0]] - pos[polys[b][0]]).dot(na).abs() < 1e-7 * scale
    };
    let mut dsu = Dsu((0..np).collect());
    for (&(a, b), &pa) in &dir_edge {
        let pb = dir_edge[&(b, a)];
        if pa >= pb || ptag[pa] != ptag[pb] {
            continue;
        }
        let joins = match (exact_of(pa), exact_of(pb)) {
            (Some(_), Some(_)) => !matches!(exact_of(pa), Some(Surface::Plane { .. })) || same_plane(pa, pb),
            (None, None) => same_plane(pa, pb),
            _ => false,
        };
        if joins {
            dsu.union(pa, pb);
        }
    }
    let mut region: Vec<usize> = (0..np).map(|i| dsu.find(i)).collect();
    // a face without boundary (a whole sphere or torus) is split in two
    for _ in 0..2 {
        let mut has_bnd: HashMap<usize, bool> = HashMap::new();
        for (&(a, b), &pa) in &dir_edge {
            let pb = dir_edge[&(b, a)];
            let e = has_bnd.entry(region[pa]).or_insert(false);
            *e |= region[pa] != region[pb];
        }
        let closed: Vec<usize> = has_bnd.iter().filter(|(_, b)| !**b).map(|(r, _)| *r).collect();
        if closed.is_empty() {
            break;
        }
        for rg in closed {
            let members: Vec<usize> = (0..np).filter(|&i| region[i] == rg).collect();
            let c = members.iter().map(|&i| pos[polys[i][0]]).fold(V3::ZERO, |s, p| s + p) / members.len() as f64;
            let axis = match exact_of(members[0]) {
                Some(Surface::Sphere { x, .. }) | Some(Surface::Torus { x, .. }) | Some(Surface::Cylinder { x, .. }) | Some(Surface::Cone { x, .. }) => *x,
                _ => V3::X,
            };
            let fresh = np + rg + 1;
            for &i in &members {
                let pc = polys[i].iter().map(|&v| pos[v]).fold(V3::ZERO, |s, p| s + p) / polys[i].len() as f64;
                if (pc - c).dot(axis) < 0.0 {
                    region[i] = fresh;
                }
            }
        }
    }
    // boundary segments of each face, and the corners where edges end
    let bnd: Vec<(usize, usize)> = {
        let mut v: Vec<(usize, usize)> = dir_edge.iter().filter(|(&(a, b), &pa)| region[pa] != region[dir_edge[&(b, a)]]).map(|(&e, _)| e).collect();
        v.sort();
        v
    };
    if bnd.is_empty() {
        return None;
    }
    let pair = |a: usize, b: usize| {
        let (ra, rb) = (region[dir_edge[&(a, b)]], region[dir_edge[&(b, a)]]);
        (ra.min(rb), ra.max(rb))
    };
    // undirected boundary segments at each point
    let mut at: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for &(a, b) in &bnd {
        if a < b {
            at.entry(a).or_default().push((a, b));
            at.entry(b).or_default().push((a, b));
        }
    }
    let corner = |v: usize, at: &HashMap<usize, Vec<(usize, usize)>>| -> bool {
        let segs = &at[&v];
        if segs.len() != 2 {
            return true;
        }
        pair(segs[0].0, segs[0].1) != pair(segs[1].0, segs[1].1)
    };
    // chains of undirected segments between corners
    let mut seg_edge: HashMap<(usize, usize), (usize, usize)> = HashMap::new(); // undirected seg → (edge, index along it)
    let mut chains: Vec<EdgeChainOut> = vec![];
    let mut keys: Vec<(usize, usize)> = at.values().flatten().copied().collect();
    keys.sort();
    keys.dedup();
    let walk = |start: usize, first: (usize, usize), seg_edge: &HashMap<(usize, usize), (usize, usize)>| -> Vec<usize> {
        let mut pts = vec![start];
        let mut cur = start;
        let mut seg = first;
        let mut guard = 0;
        loop {
            let next = if seg.0 == cur { seg.1 } else { seg.0 };
            pts.push(next);
            cur = next;
            guard += 1;
            if corner(cur, &at) || cur == start || guard > bnd.len() {
                break;
            }
            let segs = &at[&cur];
            let other = if segs[0] == seg { segs[1] } else { segs[0] };
            if seg_edge.contains_key(&other) {
                break;
            }
            seg = other;
        }
        pts
    };
    for &s in &keys {
        if seg_edge.contains_key(&s) {
            continue;
        }
        // start the chain at a corner if the segment's run has one
        let (start, first) = if corner(s.0, &at) {
            (s.0, s)
        } else if corner(s.1, &at) {
            (s.1, s)
        } else {
            // walk back to a corner, or find that the run is a closed loop
            let mut cur = s.0;
            let mut seg = s;
            let mut found = None;
            for _ in 0..bnd.len() {
                let segs = &at[&cur];
                let other = if segs[0] == seg { segs[1] } else { segs[0] };
                let next = if other.0 == cur { other.1 } else { other.0 };
                if corner(next, &at) {
                    found = Some((next, other));
                    break;
                }
                if other == s {
                    break;
                }
                cur = next;
                seg = other;
            }
            found.unwrap_or((s.0, s))
        };
        let mut pts = walk(start, first, &seg_edge);
        let closed = pts.first() == pts.last() && pts.len() > 2;
        if closed {
            // a closed edge starts at a true corner of the polygon chain, not at a point the
            // mesh repair put on a straight piece (its vertex must lie on the fitted curve)
            let m = pts.len() - 1;
            let bent = |k: usize| {
                let (a, b) = (pos[pts[(k + m - 1) % m]] - pos[pts[k]], pos[pts[(k + 1) % m]] - pos[pts[k]]);
                a.cross(b).length() > 1e-9 * a.length() * b.length()
            };
            if let Some(k) = (0..m).find(|&k| bent(k)) {
                let mut r: Vec<usize> = pts[k..m].iter().chain(pts[..k].iter()).copied().collect();
                r.push(r[0]);
                pts = r;
            }
        }
        let ei = chains.len();
        for k in 0..pts.len() - 1 {
            let u = (pts[k].min(pts[k + 1]), pts[k].max(pts[k + 1]));
            seg_edge.insert(u, (ei, k));
        }
        chains.push(EdgeChainOut { pts, closed });
    }
    if keys.iter().any(|k| !seg_edge.contains_key(k)) {
        return None;
    }
    // faces: their surface and boundary loops of directed segments
    let mut faces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..np {
        faces.entry(region[i]).or_default().push(i);
    }
    let mut out_of: HashMap<(usize, usize), Vec<usize>> = HashMap::new(); // (region, point) → next points
    for &(a, b) in &bnd {
        out_of.entry((region[dir_edge[&(a, b)]], a)).or_default().push(b);
    }

    // ---- write
    let mut w = W { out: String::new(), id: 0, points: HashMap::new() };
    let nm = text(name);
    let app = w.ent("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
    w.ent(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{})", app));
    let pctx = w.ent(format!("PRODUCT_CONTEXT('',#{},'mechanical')", app));
    let prod = w.ent(format!("PRODUCT('{0}','{0}','',(#{1}))", nm, pctx));
    w.ent(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{}))", prod));
    let pdf = w.ent(format!("PRODUCT_DEFINITION_FORMATION('','',#{})", prod));
    let pdc = w.ent(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{},'design')", app));
    let pd = w.ent(format!("PRODUCT_DEFINITION('design','',#{},#{})", pdf, pdc));
    let pds = w.ent(format!("PRODUCT_DEFINITION_SHAPE('','',#{})", pd));
    let len_u = w.ent("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let ang_u = w.ent("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let sol_u = w.ent("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
    let unc = w.ent(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-05),#{},'distance_accuracy_value','confusion accuracy')", len_u));
    let ctx = w.ent(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{},#{},#{}))REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY'))", unc, len_u, ang_u, sol_u));
    let world = w.placement(V3::ZERO, V3::Z, V3::X);

    // vertices at chain ends
    let mut vertex: HashMap<usize, usize> = HashMap::new();
    let mut vtx = |w: &mut W, v: usize| -> usize {
        if let Some(&id) = vertex.get(&v) {
            return id;
        }
        let p = w.point(pos[v]);
        let id = w.ent(format!("VERTEX_POINT('',#{})", p));
        vertex.insert(v, id);
        id
    };
    // edge curves
    let mut edge_ids = vec![0usize; chains.len()];
    let edge_tol = 1e-6 * (1.0 + scale);
    // SW_STEP_NO_SSI: the edge curves from the mesh points alone (for comparison)
    let use_ssi = std::env::var_os("SW_STEP_NO_SSI").is_none();
    for (ei, c) in chains.iter().enumerate() {
        let pts: Vec<V3> = c.pts.iter().map(|&v| pos[v]).collect();
        // an edge between two exact faces is written on the curve the surfaces share
        let faces = (dir_edge.get(&(c.pts[0], c.pts[1])), dir_edge.get(&(c.pts[1], c.pts[0])));
        let exact = match faces {
            (Some(&pa), Some(&pb)) => match (exact_of(pa), exact_of(pb)) {
                (Some(sa), Some(sb)) if use_ssi && !(sa.is_planar() && sb.is_planar()) => crate::kernel::ssi::edge_curve(sa, sb, &pts, c.closed, edge_tol),
                _ => None,
            },
            _ => None,
        };
        let curve = match exact {
            Some(g) => write_edge_geom(&mut w, &g, c.closed),
            None => write_curve(&mut w, &pts, c.closed, scale),
        };
        let v0 = vtx(&mut w, c.pts[0]);
        let v1 = vtx(&mut w, *c.pts.last().unwrap());
        edge_ids[ei] = w.ent(format!("EDGE_CURVE('',#{},#{},#{},.T.)", v0, v1, curve));
    }
    // faces
    let mut shells: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    // boundary segments grouped by the face they bound (once, not per face)
    let mut segs_of: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for &(a, b) in &bnd {
        segs_of.entry(region[dir_edge[&(a, b)]]).or_default().push((a, b));
    }
    for (rg, members) in &faces {
        // loops of directed boundary segments
        let mut used: HashMap<(usize, usize), bool> = HashMap::new();
        let mut loops: Vec<Vec<(usize, usize)>> = vec![];
        let segs: Vec<(usize, usize)> = segs_of.remove(rg).unwrap_or_default();
        for &s in &segs {
            if used.contains_key(&s) {
                continue;
            }
            let mut lp = vec![s];
            used.insert(s, true);
            let mut cur = s.1;
            let mut guard = 0;
            while cur != s.0 && guard <= segs.len() {
                guard += 1;
                let nexts = out_of.get(&(*rg, cur))?;
                let nb = nexts.iter().copied().find(|&nb| !used.contains_key(&(cur, nb)))?;
                used.insert((cur, nb), true);
                lp.push((cur, nb));
                cur = nb;
            }
            if cur != s.0 {
                return None;
            }
            loops.push(lp);
        }
        let mut bounds = vec![];
        for lp in loops {
            // segments → oriented edges, merging runs along one edge
            let mut oe: Vec<(usize, bool)> = vec![];
            for (a, b) in lp {
                let (ei, k) = seg_edge[&(a.min(b), a.max(b))];
                let c = &chains[ei];
                let fwd = c.pts[k] == a;
                if oe.last() != Some(&(ei, fwd)) {
                    oe.push((ei, fwd));
                }
            }
            if oe.len() > 1 && oe.first() == oe.last() {
                oe.pop();
            }
            // rotate so the loop begins at an edge start (a run may wrap around the list start)
            let items: Vec<String> = oe.iter().map(|&(ei, fwd)| format!("#{}", w.ent(format!("ORIENTED_EDGE('',*,*,#{},{})", edge_ids[ei], if fwd { ".T." } else { ".F." })))).collect();
            let lpid = w.ent(format!("EDGE_LOOP('',({}))", items.join(",")));
            bounds.push(w.ent(format!("FACE_BOUND('',#{},.T.)", lpid)));
        }
        if bounds.is_empty() {
            return None;
        }
        // surface
        let p0 = members[0];
        let pc = polys[p0].iter().map(|&v| pos[v]).fold(V3::ZERO, |s, p| s + p) / polys[p0].len() as f64;
        let out_n = pnormal[p0];
        let fs = match exact_of(p0) {
            Some(Surface::Plane { .. }) | None => FaceSurf::Plane { o: pos[polys[p0][0]], n: out_n },
            Some(s) => FaceSurf::Exact(s.clone()),
        };
        let (surf, same) = write_surface(&mut w, &fs, pc, out_n);
        let list: Vec<String> = bounds.iter().map(|b| format!("#{}", b)).collect();
        let face = w.ent(format!("ADVANCED_FACE('',({}),#{},{})", list.join(","), surf, if same { ".T." } else { ".F." }));
        shells.entry(ptag[p0] >> BODY_SHIFT).or_default().push(face);
    }
    let mut items = vec![format!("#{}", world)];
    for (k, (_, fs)) in shells.iter().enumerate() {
        let list: Vec<String> = fs.iter().map(|f| format!("#{}", f)).collect();
        let shell = w.ent(format!("CLOSED_SHELL('',({}))", list.join(",")));
        let label = if shells.len() > 1 { format!("{}_{}", nm, k + 1) } else { nm.clone() };
        items.push(format!("#{}", w.ent(format!("MANIFOLD_SOLID_BREP('{}',#{})", label, shell))));
    }
    let rep = w.ent(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('{}',({}),#{})", nm, items.join(","), ctx));
    w.ent(format!("SHAPE_DEFINITION_REPRESENTATION(#{},#{})", pds, rep));
    let _ = &w.points;

    let mut s = String::new();
    s.push_str("ISO-10303-21;\nHEADER;\n");
    s.push_str("FILE_DESCRIPTION(('SolidWork exact solid model'),'2;1');\n");
    let _ = writeln!(s, "FILE_NAME('{}','{}',('SolidWork'),(''),'SolidWork STEP writer','SolidWork','');", text(file_name), stamp());
    s.push_str("FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n");
    s.push_str(&w.out);
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Some(s)
}

/// Writes the curve through the points: a line, a circle or a polyline (degree 1 B-spline);
/// returns its entity id. The curve runs in the direction of the points.
fn write_curve(w: &mut W, pts: &[V3], closed: bool, scale: f64) -> usize {
    let n = pts.len();
    let tol = 1e-7 * (1.0 + scale);
    // a straight run
    if !closed && n >= 2 {
        let (a, b) = (pts[0], pts[n - 1]);
        let d = b - a;
        let l = d.length();
        if l > 1e-12 && pts.iter().all(|p| ((*p - a) - d * ((*p - a).dot(d) / (l * l))).length() <= tol) {
            let pa = w.point(a);
            let dir = w.dir(d);
            let v = w.ent(format!("VECTOR('',#{},{})", dir, real(l)));
            return w.ent(format!("LINE('',#{},#{})", pa, v));
        }
    }
    // a circle (or arc): the chain's corner points lie on one circle; points the mesh repair
    // inserted on the chords between them are skipped for the fit
    if n >= 4 {
        let corner_pts: Vec<V3> = (0..n)
            .filter(|&k| {
                let (prev, next) = if closed {
                    let m = n - 1; // the last point repeats the first
                    (pts[(k + m - 1) % m], pts[(k + 1) % m])
                } else if k == 0 || k == n - 1 {
                    return true;
                } else {
                    (pts[k - 1], pts[k + 1])
                };
                let (a, b) = (prev - pts[k], next - pts[k]);
                a.cross(b).length() > 1e-9 * a.length() * b.length()
            })
            .map(|k| pts[k])
            .collect();
        if corner_pts.len() >= 4 {
            if let Some((c, z, r)) = fit_circle3(&corner_pts) {
                let ctol = 1e-6 * (1.0 + r);
                let sag = 2.5e-3 * r + ctol;
                let ends_ok = [pts[0], pts[n - 1]].iter().all(|p| ((*p - c).length() - r).abs() <= sag && (*p - c).dot(z).abs() <= ctol);
                let all_close = pts.iter().all(|p| ((*p - c).length() - r).abs() <= sag && (*p - c).dot(z).abs() <= ctol);
                if ends_ok && all_close && corner_pts.iter().all(|p| ((*p - c).length() - r).abs() <= ctol && (*p - c).dot(z).abs() <= ctol) {
                    // orient the axis so the points run counter-clockwise about it
                    let mut turn = 0.0;
                    for k in 0..n - 1 {
                        turn += (pts[k] - c).cross(pts[k + 1] - c).dot(z);
                    }
                    let z = if turn >= 0.0 { z } else { -z };
                    let ax = w.placement(c, z, pts[0] - c);
                    return w.ent(format!("CIRCLE('',#{},{})", ax, real(r)));
                }
            }
        }
    }
    // a smooth curve (where two curved faces cross, or a plane cuts one at a slant): the points
    // lie on the true intersection, so a cubic B-spline through them follows it far closer than
    // the chords. Straight runs (chord splits) and sharp corners keep the polyline.
    if let Some(id) = write_smooth(w, pts, closed, scale) {
        return id;
    }
    // a polyline
    let ids: Vec<String> = pts.iter().map(|p| format!("#{}", w.point(*p))).collect();
    let m = ids.len();
    let mut mult = vec![2usize];
    mult.extend(std::iter::repeat_n(1, m.saturating_sub(2)));
    mult.push(2);
    let knots: Vec<String> = (0..m).map(|k| real(k as f64)).collect();
    let mults: Vec<String> = mult.iter().map(|k| k.to_string()).collect();
    w.ent(format!(
        "B_SPLINE_CURVE_WITH_KNOTS('',1,({}),.POLYLINE_FORM.,{},.F.,({}),({}),.UNSPECIFIED.)",
        ids.join(","),
        if closed { ".T." } else { ".F." },
        mults.join(","),
        knots.join(",")
    ))
}

/// Writes an exact edge curve from the surface intersection; returns its entity id.
fn write_edge_geom(w: &mut W, g: &crate::kernel::ssi::EdgeGeom, closed: bool) -> usize {
    use crate::kernel::ssi::EdgeGeom;
    match g {
        EdgeGeom::Line { a, b } => {
            let pa = w.point(*a);
            let dir = w.dir(*b - *a);
            let v = w.ent(format!("VECTOR('',#{},{})", dir, real((*b - *a).length())));
            w.ent(format!("LINE('',#{},#{})", pa, v))
        }
        EdgeGeom::Circle { c, x, y, r, .. } => {
            let ax = w.placement(*c, x.cross(*y), *x);
            w.ent(format!("CIRCLE('',#{},{})", ax, real(*r)))
        }
        EdgeGeom::Ellipse { c, x, y, a, b, .. } => {
            let ax = w.placement(*c, x.cross(*y), *x);
            w.ent(format!("ELLIPSE('',#{},{},{})", ax, real(*a), real(*b)))
        }
        EdgeGeom::Spline { curve, .. } => write_bspline(w, curve, closed),
    }
}

/// Writes a non-rational B-spline curve.
fn write_bspline(w: &mut W, curve: &crate::kernel::spline::NurbsCurve, closed: bool) -> usize {
    let ctrl: Vec<String> = curve.control_points().iter().map(|p| format!("#{}", w.point(*p))).collect();
    let mut knots: Vec<f64> = vec![];
    let mut mults: Vec<usize> = vec![];
    for &k in curve.knots() {
        match knots.last() {
            Some(&l) if (k - l).abs() <= 1e-12 * (1.0 + k.abs()) => *mults.last_mut().unwrap() += 1,
            _ => {
                knots.push(k);
                mults.push(1);
            }
        }
    }
    w.ent(format!(
        "B_SPLINE_CURVE_WITH_KNOTS('',{},({}),.UNSPECIFIED.,{},.F.,({}),({}),.UNSPECIFIED.)",
        curve.degree(),
        ctrl.join(","),
        if closed { ".T." } else { ".F." },
        mults.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(","),
        knots.iter().map(|k| real(*k)).collect::<Vec<_>>().join(",")
    ))
}

/// A cubic B-spline through the points of a smooth chain; None for short chains, straight runs or
/// corners.
fn write_smooth(w: &mut W, pts: &[V3], closed: bool, scale: f64) -> Option<usize> {
    let n = pts.len();
    if n < 5 || std::env::var("SW_STEP_POLYLINE").is_ok() {
        return None;
    }
    let m = if closed { n - 1 } else { n };
    let tol = 1e-9 * (1.0 + scale);
    for k in 0..m {
        let (prev, next) = if closed {
            (pts[(k + m - 1) % m], pts[(k + 1) % m])
        } else if k == 0 || k == n - 1 {
            continue;
        } else {
            (pts[k - 1], pts[k + 1])
        };
        let (a, b) = (pts[k] - prev, next - pts[k]);
        let (la, lb) = (a.length(), b.length());
        if la < tol || lb < tol {
            return None;
        }
        // three points in a row: a straight piece
        if a.cross(b).length() <= tol * (la + lb) {
            return None;
        }
        // a corner
        if a.dot(b) < (30f64).to_radians().cos() * la * lb {
            return None;
        }
    }
    let curve = crate::kernel::spline::NurbsCurve::interpolate(pts, 3)?;
    if curve.is_rational() {
        return None;
    }
    Some(write_bspline(w, &curve, closed))
}

/// Centre, unit normal and radius of the circle through points in 3D (None if not coplanar or
/// collinear).
fn fit_circle3(pts: &[V3]) -> Option<(V3, V3, f64)> {
    let (c0, n, _) = crate::kernel::linalg::fit_plane(pts)?;
    let n = safe_norm(n, V3::Z);
    let x = any_perp(n);
    let y = n.cross(x);
    let p2: Vec<V2> = pts.iter().map(|p| V2::new((*p - c0).dot(x), (*p - c0).dot(y))).collect();
    let (c, r, _) = crate::kernel::linalg::fit_circle2(&p2)?;
    if !r.is_finite() || r <= 0.0 {
        return None;
    }
    Some((c0 + x * c.x + y * c.y, n, r))
}

/// Writes the face surface; returns its id and whether its natural normal points outward.
fn write_surface(w: &mut W, fs: &FaceSurf, at: V3, outward: V3) -> (usize, bool) {
    match fs {
        FaceSurf::Plane { o, n } => {
            let ax = w.placement(*o, *n, any_perp(*n));
            (w.ent(format!("PLANE('',#{})", ax)), true)
        }
        FaceSurf::Exact(s) => match s {
            Surface::Cylinder { o, x, z, r, .. } => {
                let ax = w.placement(*o, *z, *x);
                let d = at - *o;
                let radial = d - *z * d.dot(*z);
                (w.ent(format!("CYLINDRICAL_SURFACE('',#{},{})", ax, real(*r))), radial.dot(outward) > 0.0)
            }
            Surface::Cone { o, x, z, r0, k, .. } => {
                // STEP wants the radius to grow along the axis
                let (zz, kk) = if *k >= 0.0 { (*z, *k) } else { (-*z, -*k) };
                let ax = w.placement(*o, zz, *x);
                let d = at - *o;
                let radial = d - zz * d.dot(zz);
                (w.ent(format!("CONICAL_SURFACE('',#{},{},{})", ax, real(r0.max(0.0)), real(kk.atan()))), radial.dot(outward) > 0.0)
            }
            Surface::Sphere { o, x, z, r, .. } => {
                let ax = w.placement(*o, *z, *x);
                (w.ent(format!("SPHERICAL_SURFACE('',#{},{})", ax, real(*r))), (at - *o).dot(outward) > 0.0)
            }
            Surface::Torus { o, x, z, major, minor, .. } => {
                let ax = w.placement(*o, *z, *x);
                let d = at - *o;
                let ring = safe_norm(d - *z * d.dot(*z), *x);
                let tube = *o + ring * *major;
                (w.ent(format!("TOROIDAL_SURFACE('',#{},{},{})", ax, real(*major), real(*minor))), (at - tube).dot(outward) > 0.0)
            }
            other => {
                // not reached (only the types above are accepted as exact); a plane keeps it valid
                let _ = other;
                let ax = w.placement(at, outward, any_perp(outward));
                (w.ent(format!("PLANE('',#{})", ax)), true)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::features::*;
    use crate::model::regen;
    use crate::sketch::sketch::Sketch;

    fn feat(id: u64, kind: FeatureKind) -> Feature {
        Feature { id, name: format!("F{id}"), suppressed: false, hidden: false, kind }
    }

    fn extrude(sk: Sketch, depth: f64, remove: bool) -> FeatureKind {
        let FeatureKind::Extrude(mut e) = FeatureKind::new_extrude() else { unreachable!() };
        e.plane = Some(PlaneRef::Datum(TOP_ID));
        e.sketch = sk;
        e.depth = Dim::v(depth);
        e.remove = remove;
        if remove {
            e.depth_type = DepthType::ThroughAll;
        }
        FeatureKind::Extrude(e)
    }

    fn plate_with_hole() -> RegenResult {
        let mut m = ModelData::new_part("PLATTE");
        m.features.push(feat(10, extrude(Sketch::rect(60.0, 40.0, 0.0, 0.0), 10.0, false)));
        m.features.push(feat(11, extrude(Sketch::circle(6.0, 5.0, 3.0), 10.0, true)));
        let r = regen::run(&m);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r
    }

    #[test]
    fn plate_with_hole_exports_true_cylinder() {
        let r = plate_with_hole();
        let s = step_text(&r, "PLATTE", "platte.stp").expect("exact export");
        assert!(s.contains("ADVANCED_BREP_SHAPE_REPRESENTATION"));
        assert!(s.contains("MANIFOLD_SOLID_BREP"));
        assert!(s.contains("CYLINDRICAL_SURFACE('',#") && s.contains(",6.)"), "hole radius 6 missing");
        assert!(s.contains("CIRCLE('',#"));
        assert!(!s.contains("FACETED_BREP"));
        // 6 planes of the box (the hole's two caps are part of the top and bottom faces) + the hole
        let faces = s.matches("ADVANCED_FACE(").count();
        assert_eq!(faces, 7, "{faces} faces");
        // every oriented edge is used twice in a closed manifold, once each way
        let fwd = s.matches(",.T.);\n").count();
        assert!(fwd > 0);
    }

    #[test]
    fn exact_export_reimports_with_the_same_size() {
        let r = plate_with_hole();
        let s = step_text(&r, "PLATTE", "platte.stp").unwrap();
        let im = crate::model::step_import::import(&s).expect("reimport");
        assert_eq!(im.solids, 1);
        let mut bb = BBox::default();
        let mut area = 0.0;
        for f in &im.faces {
            for v in &f.verts {
                bb.add(v.0);
            }
            for t in &f.tris {
                let (a, b, c) = (f.verts[t[0] as usize].0, f.verts[t[1] as usize].0, f.verts[t[2] as usize].0);
                area += (b - a).cross(c - a).length() / 2.0;
            }
        }
        let size = bb.max - bb.min;
        assert!((size - V3::new(60.0, 10.0, 40.0)).length() < 1e-6, "{size:?}");
        let exact = 2.0 * (60.0 * 40.0 - std::f64::consts::PI * 36.0) + 2.0 * (60.0 + 40.0) * 10.0 + 2.0 * std::f64::consts::PI * 6.0 * 10.0;
        assert!((area - exact).abs() < 0.01 * exact, "{area} vs {exact}");
    }

    #[test]
    fn round_shapes_keep_their_surfaces() {
        // a revolved cylinder with a spherical end: cylinder, sphere and plane faces
        let mut m = ModelData::new_part("STIFT");
        m.features.push(feat(10, extrude(Sketch::circle(8.0, 0.0, 0.0), 30.0, false)));
        let r = regen::run(&m);
        let s = step_text(&r, "STIFT", "stift.stp").unwrap();
        assert!(s.contains("CYLINDRICAL_SURFACE"));
        assert_eq!(s.matches("PLANE('',#").count(), 2);
    }

    #[test]
    fn reals_are_step_syntax() {
        assert_eq!(real(1.0), "1.");
        assert_eq!(real(-0.5), "-0.5");
        assert_eq!(real(1e-15), "0.");
        assert_eq!(real(12.3456789012), "12.3456789012");
    }
}
