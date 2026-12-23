//! Exact tools for chamfers and constant rounds on edges the B-rep can sweep along: a straight
//! edge (the section extruded) or a circular one (the section revolved about its axis).
//!
//! The section is the region between the two faces and the chamfer line or round arc, flush
//! with both faces: subtracting it (convex edge) or adding it (concave edge) with
//! `brep::boolean` gives the chamfered or rounded solid on its true surfaces. The faces along
//! the edge must keep their section along it (planes along a straight edge; planes, cylinders
//! and cones about the axis of a circular one): the caller checks that.

use super::make;
use super::topo::Body;
use crate::kernel::builders::TagAllocator;
use crate::kernel::math::*;
use crate::sketch::sketch::{ProfileLoop, ProfileRegion};
use std::f64::consts::TAU;

/// The path an edge tool runs along.
#[derive(Clone, Copy, Debug)]
pub enum EdgePath {
    /// from a to b
    Line { a: V3, b: V3 },
    /// about the axis through c along `axis`, from the point `start` turning by `sweep`
    /// (right-handed about `axis`; ±2π for a whole circle)
    Circle { c: V3, axis: V3, start: V3, sweep: f64 },
}

/// The section of an edge tool at the path's start point.
#[derive(Clone, Copy, Debug)]
pub enum EdgeSection {
    /// `d1` along the first face, `d2` along the second
    Chamfer { d1: f64, d2: f64 },
    /// a circular arc of radius `r` tangent to both faces
    Round { r: f64 },
}

/// The faces at the path's start: their outward normals and the directions from the edge into
/// them (normal to the edge).
#[derive(Clone, Copy, Debug)]
pub struct EdgeFaces {
    pub n1: V3,
    pub n2: V3,
    pub f1: V3,
    pub f2: V3,
    pub convex: bool,
}

/// Segments per quarter turn of a round's arc in the section (the arc is fitted exactly from
/// them; more only cost time).
const ARC_STEPS: usize = 8;

/// The tool body, or None when the inputs do not make one (faces parallel, sizes not positive).
/// `reach` extends an open path past its ends (length along a line, arc length on a circle).
pub fn edge_tool(path: EdgePath, faces: EdgeFaces, section: EdgeSection, reach: [f64; 2], tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let (p0, t) = match path {
        EdgePath::Line { a, b } => (a, safe_norm(b - a, V3::ZERO)),
        EdgePath::Circle { c, axis, start, .. } => (start, safe_norm(axis.cross(start - c), V3::ZERO)),
    };
    if t.length() < 0.5 {
        return None;
    }
    // the section plane: normal to the path, x into the first face, y towards the second
    let flat = |v: V3| safe_norm(v - t * v.dot(t), V3::ZERO);
    let (f1, f2) = (flat(faces.f1), flat(faces.f2));
    let y = safe_norm(f2 - f1 * f2.dot(f1), V3::ZERO);
    if f1.length() < 0.5 || y.length() < 0.5 {
        return None;
    }
    let frame = Frame { origin: p0, x: f1, y };
    let loc = |q: V3| V2::new((q - p0).dot(f1), (q - p0).dot(y));
    let mut lp = match section {
        EdgeSection::Chamfer { d1, d2 } => {
            if !(d1 > 0.0 && d2 > 0.0) {
                return None;
            }
            ProfileLoop { pts: vec![V2::ZERO, loc(p0 + f1 * d1), loc(p0 + f2 * d2)], seg_ent: vec![1, 2, 3], seg_rad: vec![None; 3] }
        }
        EdgeSection::Round { r } => {
            if !(r > 0.0) {
                return None;
            }
            // as `builders::round_section`: the centre lies r from both faces, inside the
            // material for a convex edge and outside it for a concave one
            let (n1, n2) = (flat(faces.n1), flat(faces.n2));
            let k = n1.dot(n2);
            if k < -0.999 || k > 0.999 {
                return None;
            }
            let s = if faces.convex { -1.0 } else { 1.0 };
            let c = p0 + (n1 + n2) * (s * r / (1.0 + k));
            let (t1, t2) = (c - n1 * (s * r), c - n2 * (s * r));
            let (cl, a, b) = (loc(c), loc(t1) - loc(c), loc(t2) - loc(c));
            let turn = a.perp_dot(b).atan2(a.dot(b));
            let m = ((turn.abs() / (TAU / 4.0)) * ARC_STEPS as f64).ceil().max(2.0) as usize;
            let mut pts = vec![V2::ZERO];
            let mut seg_ent = vec![1];
            let mut seg_rad = vec![None];
            for i in 0..=m {
                let ang = a.y.atan2(a.x) + turn * i as f64 / m as f64;
                let dir = V2::new(ang.cos(), ang.sin());
                pts.push(cl + dir * r);
                if i < m {
                    let next = a.y.atan2(a.x) + turn * (i + 1) as f64 / m as f64;
                    seg_ent.push(2);
                    seg_rad.push(Some((dir, V2::new(next.cos(), next.sin()))));
                }
            }
            seg_ent.push(3);
            seg_rad.push(None);
            ProfileLoop { pts, seg_ent, seg_rad }
        }
    };
    if lp.area() < 0.0 {
        lp = lp.reversed();
    }
    let region = ProfileRegion { outer: lp, holes: vec![] };
    let body = match path {
        EdgePath::Line { a, b } => {
            let len = (b - a).length();
            let (z0, z1) = if frame.z().dot(t) > 0.0 { (-reach[0], len + reach[1]) } else { (-(len + reach[1]), reach[0]) };
            make::extrude(&[region], &frame, z0, z1, tags, owner)?
        }
        EdgePath::Circle { c, axis, start, sweep } => {
            let u = safe_norm(axis, V3::ZERO);
            let rad = (start - c).length().max(1e-12);
            let (axis_p, axis_d) = (loc(c), V2::new(u.dot(f1), u.dot(y)));
            let whole = (sweep.abs() - TAU).abs() < 1e-9;
            let (a0, a1) = if whole {
                (0.0, TAU)
            } else {
                let g = sweep.signum();
                (-g * reach[0] / rad, sweep + g * reach[1] / rad)
            };
            if (a1 - a0).abs() > TAU + 1e-9 {
                make::revolve(&[region], &frame, axis_p, axis_d, 0.0, TAU, tags, owner)?
            } else {
                make::revolve(&[region], &frame, axis_p, axis_d, a0, a1, tags, owner)?
            }
        }
    };
    body.validate().ok()?;
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::brep::query::volume;
    use std::f64::consts::PI;

    fn faces_xy() -> EdgeFaces {
        // the top edge of a block along x: top face (+z) and front face (−y)
        EdgeFaces { n1: V3::Z, n2: -V3::Y, f1: V3::Y, f2: -V3::Z, convex: true }
    }

    #[test]
    fn a_straight_chamfer_tool_is_the_prism() {
        let mut t = TagAllocator::default();
        let b = edge_tool(EdgePath::Line { a: V3::ZERO, b: V3::new(10.0, 0.0, 0.0) }, faces_xy(), EdgeSection::Chamfer { d1: 2.0, d2: 3.0 }, [1.0, 0.5], &mut t, 1).expect("tool");
        assert!((volume(&b) - 0.5 * 2.0 * 3.0 * 11.5).abs() < 1e-9, "{}", volume(&b));
    }

    #[test]
    fn a_straight_round_tool_is_the_square_less_the_quarter_disc() {
        let mut t = TagAllocator::default();
        let b = edge_tool(EdgePath::Line { a: V3::ZERO, b: V3::new(10.0, 0.0, 0.0) }, faces_xy(), EdgeSection::Round { r: 2.0 }, [0.0, 0.0], &mut t, 1).expect("tool");
        assert!((volume(&b) - (4.0 - PI) * 10.0).abs() < 1e-9, "{}", volume(&b));
        assert!(b.faces.iter().any(|f| f.surface.name() == "Zylinder"));
    }

    #[test]
    fn a_round_on_a_circular_edge_is_revolved_about_its_axis() {
        // the top rim of a cylinder of radius 10 about z: top face (+z), side face (radial)
        let mut t = TagAllocator::default();
        let start = V3::new(10.0, 0.0, 5.0);
        let faces = EdgeFaces { n1: V3::Z, n2: V3::X, f1: -V3::X, f2: -V3::Z, convex: true };
        let b = edge_tool(EdgePath::Circle { c: V3::new(0.0, 0.0, 5.0), axis: V3::Z, start, sweep: TAU }, faces, EdgeSection::Round { r: 2.0 }, [0.0, 0.0], &mut t, 1).expect("tool");
        // Pappus: the section's area times the path of its centroid
        let area = 4.0 - PI;
        // its centroid lies qx in from the rim (square less quarter disc about (r, r))
        let r: f64 = 2.0;
        let qx = (r * r * r / 2.0 - (PI * r * r / 4.0) * (r - 4.0 * r / (3.0 * PI))) / area; // from the corner inwards
        let want = area * TAU * (10.0 - qx);
        assert!((volume(&b) - want).abs() < 1e-6 * want, "{} vs {want}", volume(&b));
        let c = edge_tool(EdgePath::Circle { c: V3::new(0.0, 0.0, 5.0), axis: V3::Z, start, sweep: PI / 2.0 }, faces, EdgeSection::Chamfer { d1: 1.0, d2: 1.0 }, [0.0, 0.0], &mut t, 1).expect("arc tool");
        assert!(volume(&c) > 0.0);
    }
}
