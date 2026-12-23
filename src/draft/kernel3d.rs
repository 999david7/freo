//! SolidWork's solid kernel behind the 2D-Konstruktion's 3D commands: the CADCraft engine
//! keeps 3D solids as polyface meshes and asks this module for booleans (UNION, SUBTRACT,
//! INTERSECT, SLICE, INTERFERE, PRESSPULL), solids from profiles (EXTRUDE, REVOLVE, SWEEP,
//! LOFT), edge fillets and chamfers (FILLETEDGE, CHAMFEREDGE) and hidden-line views (FLATSHOT).

use cadcraft_engine::cmd::solid3d::{BoolOp, EdgePick, Kernel3d, Loop2, Mesh3, Poly3, Profile};
use cadcraft_geom::{Vec2 as G2, Vec3 as G3};
use glam::{DMat3, DQuat};

use crate::kernel::builders::{self, TagAllocator};
use crate::kernel::csg::{self, CPolygon};
use crate::kernel::math::{Frame, V2, V3};
use crate::kernel::topology::Topology;
use crate::sketch::sketch::{ProfileLoop, ProfileRegion};

/// Install the kernel in the engine (once).
pub fn install() {
    cadcraft_engine::cmd::solid3d::set_kernel(Kernel3d { boolean, extrude, revolve, sweep, loft, blend, hidden_lines });
}

fn v3(p: G3) -> V3 {
    V3::new(p.x, p.y, p.z)
}

fn g3(p: V3) -> G3 {
    G3::new(p.x, p.y, p.z)
}

fn v2(p: G2) -> V2 {
    V2::new(p.x, p.y)
}

fn g2(p: V2) -> G2 {
    G2::new(p.x, p.y)
}

/// The engine's polygons as CSG polygons (degenerate ones dropped).
pub fn cpolys(ps: &[Poly3]) -> Vec<CPolygon> {
    ps.iter().filter_map(|p| CPolygon::flat(&p.pts.iter().map(|q| v3(*q)).collect::<Vec<_>>(), p.tag)).collect()
}

/// A polygon soup welded into the engine's mesh: T-junctions repaired, the solid's edges.
pub fn mesh_of(polys: &[CPolygon]) -> Mesh3 {
    if polys.is_empty() {
        return Mesh3::default();
    }
    let t = Topology::new(polys);
    let idx = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
    Mesh3 {
        verts: t.positions.iter().map(|p| g3(*p)).collect(),
        faces: t.polys.iter().filter(|f| f.len() >= 3).map(|f| f.iter().map(|&i| idx(i)).collect()).collect(),
        edges: t.draw_edges.iter().map(|&(a, b)| (idx(a), idx(b))).collect(),
    }
}

fn solid(polys: Vec<CPolygon>, what: &str) -> Result<Mesh3, String> {
    if polys.is_empty() {
        return Err(format!("{what} gave no solid"));
    }
    let polys = csg::orient_outward(polys);
    if csg::signed_volume(&polys).abs() < 1e-12 {
        return Err(format!("{what} gave no volume"));
    }
    Ok(mesh_of(&polys))
}

fn lp(l: &Loop2) -> ProfileLoop {
    let n = l.pts.len();
    ProfileLoop { pts: l.pts.iter().map(|p| v2(*p)).collect(), seg_ent: (0..n).map(|i| l.ent.get(i).copied().unwrap_or(0)).collect(), seg_rad: vec![None; n] }
}

fn region(p: &Profile) -> ProfileRegion {
    ProfileRegion { outer: lp(&p.outer), holes: p.holes.iter().map(lp).collect() }
}

fn frame(p: &Profile) -> Frame {
    Frame { origin: v3(p.origin), x: v3(p.x), y: v3(p.y) }
}

fn boolean(op: BoolOp, a: &[Poly3], b: &[Poly3]) -> Result<Mesh3, String> {
    let (a, b) = (cpolys(a), cpolys(b));
    let r = match op {
        BoolOp::Union => csg::union(&a, &b),
        BoolOp::Subtract => csg::subtract(&a, &b),
        BoolOp::Intersect => csg::intersect(&a, &b),
    };
    // an empty result is a valid answer (the solids don't overlap)
    Ok(mesh_of(&r))
}

fn extrude(p: &Profile, h: f64, taper: f64) -> Result<Mesh3, String> {
    let mut tags = TagAllocator::default();
    let polys = builders::extrude(&[region(p)], &frame(p), 0.0, h, taper, &mut tags, 0);
    solid(polys, "the extrusion")
}

fn revolve(p: &Profile, ap: G2, ad: G2, angle: f64) -> Result<Mesh3, String> {
    let mut tags = TagAllocator::default();
    let polys = builders::revolve(&[region(p)], &frame(p), v2(ap), v2(ad), 0.0, angle, &mut tags, 0);
    solid(polys, "the revolution")
}

fn sweep(p: &Profile, path: &[G3], closed: bool) -> Result<Mesh3, String> {
    let mut tags = TagAllocator::default();
    let pts: Vec<V3> = path.iter().map(|q| v3(*q)).collect();
    let polys = builders::sweep(&[region(p)], &pts, closed, &frame(p), &mut tags, 0);
    solid(polys, "the sweep")
}

fn loft(secs: &[Profile]) -> Result<Mesh3, String> {
    if secs.len() < 2 {
        return Err("a loft needs two cross sections".into());
    }
    let mut tags = TagAllocator::default();
    let sections: Vec<Vec<V2>> = secs.iter().map(|s| s.outer.pts.iter().map(|p| v2(*p)).collect()).collect();
    let frames: Vec<Frame> = secs.iter().map(frame).collect();
    let polys = builders::blend(&sections, &frames, &mut tags, 0);
    solid(polys, "the loft")
}

fn blend(a: &[Poly3], picks: &[EdgePick], r: f64, chamfer: bool) -> Result<Mesh3, String> {
    let polys = cpolys(a);
    let t = Topology::new(&polys);
    if t.chains.is_empty() {
        return Err("the solid has no edges to blend".into());
    }
    let diag = t.bbox.diagonal().max(1e-9);
    let mut chosen: Vec<usize> = Vec::new();
    for pk in picks {
        let q = v3(pk.at);
        let near3 = (0..t.chains.len()).map(|i| (i, t.chains[i].distance_to(q))).min_by(|a, b| a.1.total_cmp(&b.1));
        let pick = match near3 {
            Some((i, d)) if pk.has_z && d <= diag * 0.02 => Some(i),
            _ => {
                // picked in plan view: the nearest edge seen from above, the highest of equals
                let flat = |c: &crate::kernel::topology::EdgeChain| {
                    let n = c.points.len();
                    let segs = if c.closed { n } else { n.saturating_sub(1) };
                    (0..segs)
                        .map(|k| {
                            let (a, b) = (c.points[k], c.points[(k + 1) % n]);
                            let (a2, b2, q2) = (V2::new(a.x, a.y), V2::new(b.x, b.y), V2::new(q.x, q.y));
                            crate::kernel::math::dist_point_segment2(q2, a2, b2)
                        })
                        .fold(f64::INFINITY, f64::min)
                };
                let best = (0..t.chains.len()).map(|i| (i, flat(&t.chains[i]))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.1);
                best.and_then(|b| {
                    (0..t.chains.len())
                        .filter(|&i| flat(&t.chains[i]) <= b + diag * 1e-6)
                        .max_by(|&i, &j| t.chains[i].mid().z.total_cmp(&t.chains[j].mid().z))
                })
            }
        };
        if let Some(i) = pick.filter(|i| !chosen.contains(i)) {
            chosen.push(i);
        }
    }
    if chosen.is_empty() {
        return Err("no edge was found at the picked points".into());
    }
    let mut cur = polys;
    let mut tags = TagAllocator::default();
    for &ci in &chosen {
        let c = &t.chains[ci];
        let section = if chamfer { builders::chamfer_section(r, r, c.convex) } else { builders::round_section(r, r, c.convex) };
        let tool = builders::edge_tool_ends(c, &section, t.tool_end_reach(c, r * 0.02), &mut tags, 0);
        cur = if c.convex { csg::subtract_local(&cur, &tool) } else { csg::union_local(&cur, &tool) };
    }
    if cur.is_empty() || csg::signed_volume(&cur).abs() < 1e-12 {
        return Err(format!("the {} is too large for the solid", if chamfer { "chamfer" } else { "radius" }));
    }
    Ok(mesh_of(&cur))
}

fn hidden_lines(ps: &[Poly3], view: G3, up: G3) -> (Vec<Vec<G2>>, Vec<Vec<G2>>) {
    let polys = cpolys(ps);
    let topo = Topology::new(&polys);
    // camera axes: `back` towards the viewer, `up` on screen, `right` across
    let back = -v3(view).normalize_or_zero();
    if back == V3::ZERO {
        return (vec![], vec![]);
    }
    let up0 = v3(up);
    let up = (up0 - back * up0.dot(back)).normalize_or_zero();
    let up = if up == V3::ZERO { back.any_orthonormal_vector() } else { up };
    let right = up.cross(back);
    let rot = DQuat::from_mat3(&DMat3::from_cols(right, up, back)).inverse();
    let v = crate::kernel::hlr::project(&topo, &[], rot);
    let conv = |l: &Vec<Vec<V2>>| l.iter().map(|c| c.iter().map(|p| g2(*p)).collect()).collect();
    (conv(&v.visible), conv(&v.hidden))
}
