//! Exact primitive solids: blocks, prisms, cylinders, tubes, cones, spheres, tori, rings and
//! revolved profiles, built through the same extrude/revolve paths the sketch features use, so
//! they carry true planes, cylinders, cones, spheres and tori with full topology and tags.
//!
//! Every primitive is placed by a [`Frame`]: the frame's origin is the base point and its
//! normal (x × y) is the primitive's axis.

use super::make::{extrude, revolve};
use super::topo::Body;
use crate::kernel::builders::{simple_loop, TagAllocator};
use crate::kernel::math::*;
use crate::sketch::sketch::{ProfileLoop, ProfileRegion};
use std::f64::consts::{PI, TAU};

/// Samples per full turn used for profile arcs; the exact builders refit them as true arcs.
const ARC_SAMPLES: usize = 96;

/// A frame turned so its y axis is `frame`'s normal: the half plane x ≥ 0 of this frame is the
/// meridian plane revolutions start from.
fn meridian_frame(frame: &Frame) -> Frame {
    Frame { origin: frame.origin, x: frame.x, y: frame.z() }
}

/// Builds a profile loop from pieces: straight corners and arcs (centre, radius, start angle,
/// sweep). Each arc becomes one sketch entity of its own id.
#[derive(Clone, Debug, Default)]
pub struct LoopBuilder {
    pts: Vec<V2>,
    seg_ent: Vec<i64>,
    seg_rad: Vec<Option<(V2, V2)>>,
    next_ent: i64,
}

impl LoopBuilder {
    pub fn new() -> LoopBuilder {
        LoopBuilder { next_ent: 1, ..Default::default() }
    }

    /// Starts at p or continues with a straight piece to p.
    pub fn line_to(mut self, p: V2) -> LoopBuilder {
        self.pts.push(p);
        self.seg_ent.push(0);
        self.seg_rad.push(None);
        self
    }

    /// An arc from the current end point around c by `sweep` radians (sign = direction).
    pub fn arc_around(mut self, c: V2, sweep: f64) -> LoopBuilder {
        let start = *self.pts.last().expect("arc needs a start point");
        let r = (start - c).length();
        let a0 = (start.y - c.y).atan2(start.x - c.x);
        let n = ((sweep.abs() / TAU * ARC_SAMPLES as f64).ceil() as usize).max(4);
        let ent = self.next_ent;
        self.next_ent += 1;
        let at = |k: usize| {
            let a = a0 + sweep * k as f64 / n as f64;
            c + V2::new(a.cos(), a.sin()) * r
        };
        // the last point's segment (from the current end) becomes the first arc piece
        let last = self.seg_ent.len() - 1;
        self.seg_ent[last] = ent;
        self.seg_rad[last] = Some((safe_norm2(at(0) - c, V2::X), safe_norm2(at(1) - c, V2::X)));
        for k in 1..n {
            self.pts.push(at(k));
            self.seg_ent.push(ent);
            self.seg_rad.push(Some((safe_norm2(at(k) - c, V2::X), safe_norm2(at(k + 1) - c, V2::X))));
        }
        self.pts.push(at(n));
        self.seg_ent.push(0);
        self.seg_rad.push(None);
        self
    }

    /// The closed loop (the last piece runs straight back to the start).
    pub fn close(mut self) -> ProfileLoop {
        // a final point equal to the first is dropped (the loop closes by itself)
        if self.pts.len() > 1 && (self.pts[0] - *self.pts.last().unwrap()).length() < 1e-12 {
            self.pts.pop();
            self.seg_ent.pop();
            self.seg_rad.pop();
            // the piece into the old last point is the closing one now; an arc ending there keeps its id
        }
        ProfileLoop { pts: self.pts, seg_ent: self.seg_ent, seg_rad: self.seg_rad }
    }
}

/// A full circle of radius r about c as a profile loop (counter-clockwise), one entity.
pub fn circle_loop(c: V2, r: f64, ent: i64) -> ProfileLoop {
    let n = ARC_SAMPLES;
    let pts: Vec<V2> = (0..n).map(|k| c + V2::new((TAU * k as f64 / n as f64).cos(), (TAU * k as f64 / n as f64).sin()) * r).collect();
    let rad = (0..n).map(|k| Some((safe_norm2(pts[k] - c, V2::X), safe_norm2(pts[(k + 1) % n] - c, V2::X)))).collect();
    ProfileLoop { pts, seg_ent: vec![ent; n], seg_rad: rad }
}

/// An axis-aligned rectangle loop (counter-clockwise).
pub fn rect_loop(x0: f64, y0: f64, x1: f64, y1: f64) -> ProfileLoop {
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let (y0, y1) = (y0.min(y1), y0.max(y1));
    simple_loop(vec![V2::new(x0, y0), V2::new(x1, y0), V2::new(x1, y1), V2::new(x0, y1)])
}

/// A rectangle with rounded corners of radius r (counter-clockwise).
pub fn rounded_rect_loop(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> Option<ProfileLoop> {
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let (y0, y1) = (y0.min(y1), y0.max(y1));
    let r = r.max(0.0);
    if 2.0 * r > (x1 - x0).min(y1 - y0) + 1e-12 {
        return None;
    }
    if r < 1e-12 {
        return Some(rect_loop(x0, y0, x1, y1));
    }
    let q = PI / 2.0;
    Some(
        LoopBuilder::new()
            .line_to(V2::new(x0 + r, y0))
            .line_to(V2::new(x1 - r, y0))
            .arc_around(V2::new(x1 - r, y0 + r), q)
            .line_to(V2::new(x1, y1 - r))
            .arc_around(V2::new(x1 - r, y1 - r), q)
            .line_to(V2::new(x0 + r, y1))
            .arc_around(V2::new(x0 + r, y1 - r), q)
            .line_to(V2::new(x0, y0 + r))
            .arc_around(V2::new(x0 + r, y0 + r), q)
            .close(),
    )
}

/// The material on the left of every loop: outer loops counter-clockwise, holes clockwise.
fn region(outer: ProfileLoop, holes: Vec<ProfileLoop>) -> ProfileRegion {
    let outer = if outer.area() < 0.0 { outer.reversed() } else { outer };
    let holes = holes.into_iter().map(|h| if h.area() > 0.0 { h.reversed() } else { h }).collect();
    ProfileRegion { outer, holes }
}

/// The box between two opposite corners, aligned with the world axes.
pub fn block(a: V3, b: V3, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let (lo, hi) = (a.min(b), a.max(b));
    let r = region(rect_loop(lo.x, lo.y, hi.x, hi.y), vec![]);
    extrude(&[r], &Frame::WORLD, lo.z, hi.z, tags, owner)
}

/// A box of size (sx, sy, h) whose base rectangle is centred on the frame origin.
pub fn block_in(frame: &Frame, sx: f64, sy: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let r = region(rect_loop(-sx / 2.0, -sy / 2.0, sx / 2.0, sy / 2.0), vec![]);
    extrude(&[r], frame, 0.0, h, tags, owner)
}

/// A straight prism over a polygon in the frame's plane, height h along its normal.
pub fn prism(frame: &Frame, pts: &[V2], h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if pts.len() < 3 || polygon_area2(pts).abs() < 1e-12 {
        return None;
    }
    extrude(&[region(simple_loop(pts.to_vec()), vec![])], frame, 0.0, h, tags, owner)
}

/// A regular n-gon prism with circumradius r.
pub fn polygon_prism(frame: &Frame, n: usize, r: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if n < 3 {
        return None;
    }
    let pts: Vec<V2> = (0..n).map(|k| V2::new((TAU * k as f64 / n as f64).cos(), (TAU * k as f64 / n as f64).sin()) * r).collect();
    prism(frame, &pts, h, tags, owner)
}

/// A plate with rounded corners, centred on the frame origin.
pub fn rounded_plate(frame: &Frame, sx: f64, sy: f64, r: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let lp = rounded_rect_loop(-sx / 2.0, -sy / 2.0, sx / 2.0, sy / 2.0, r)?;
    extrude(&[region(lp, vec![])], frame, 0.0, h, tags, owner)
}

/// A cylinder of radius r standing on the frame origin, height h along the frame normal.
pub fn cylinder(frame: &Frame, r: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if r <= 0.0 {
        return None;
    }
    extrude(&[region(circle_loop(V2::ZERO, r, 1), vec![])], frame, 0.0, h, tags, owner)
}

/// A tube (hollow cylinder) between radii r_in < r_out.
pub fn tube(frame: &Frame, r_out: f64, r_in: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if r_in <= 0.0 || r_in >= r_out {
        return None;
    }
    extrude(&[region(circle_loop(V2::ZERO, r_out, 1), vec![circle_loop(V2::ZERO, r_in, 2)])], frame, 0.0, h, tags, owner)
}

/// A truncated cone from radius r0 at the base to r1 at height h (either radius may be 0).
pub fn cone(frame: &Frame, r0: f64, r1: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if h <= 0.0 || r0 < 0.0 || r1 < 0.0 || (r0 <= 0.0 && r1 <= 0.0) {
        return None;
    }
    let mut pts = vec![V2::ZERO];
    if r0 > 0.0 {
        pts.push(V2::new(r0, 0.0));
    }
    if r1 > 0.0 {
        pts.push(V2::new(r1, h));
    }
    pts.push(V2::new(0.0, h));
    revolve_profile(frame, region(simple_loop(pts), vec![]), TAU, tags, owner)
}

/// A sphere of radius r about c.
pub fn sphere(c: V3, r: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let frame = Frame { origin: c, x: V3::X, y: V3::Y };
    sphere_in(&frame, r, tags, owner)
}

/// A sphere of radius r about the frame origin, poles on the frame normal.
pub fn sphere_in(frame: &Frame, r: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if r <= 0.0 {
        return None;
    }
    let lp = LoopBuilder::new().line_to(V2::new(0.0, -r)).arc_around(V2::ZERO, PI).close();
    revolve_profile(frame, region(lp, vec![]), TAU, tags, owner)
}

/// A spherical segment: the part of a sphere of radius r between heights z0 < z1 along the
/// frame normal (a cap when one of them reaches ±r).
pub fn sphere_segment(frame: &Frame, r: f64, z0: f64, z1: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let (z0, z1) = (z0.max(-r), z1.min(r));
    if r <= 0.0 || z1 - z0 < 1e-9 {
        return None;
    }
    let a0 = (z0 / r).asin();
    let a1 = (z1 / r).asin();
    let p0 = V2::new(r * a0.cos(), z0);
    let mut b = LoopBuilder::new().line_to(V2::new(0.0, z0));
    if p0.x > 1e-12 {
        b = b.line_to(p0);
    } else {
        b = b.line_to(V2::new(0.0, z0));
    }
    let lp = b.arc_around(V2::ZERO, a1 - a0);
    let lp = if (r * a1.cos()) > 1e-12 { lp.line_to(V2::new(0.0, z1)) } else { lp };
    let mut lp = lp.close();
    // a pole start doubles the first point; drop the repeat
    if lp.pts.len() > 1 && (lp.pts[0] - lp.pts[1]).length() < 1e-12 {
        lp.pts.remove(0);
        lp.seg_ent.remove(0);
        lp.seg_rad.remove(0);
    }
    revolve_profile(frame, region(lp, vec![]), TAU, tags, owner)
}

/// A torus about the frame normal: tube radius `minor` around a circle of radius `major`.
pub fn torus(frame: &Frame, major: f64, minor: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if minor <= 0.0 || major <= minor {
        return None;
    }
    revolve_profile(frame, region(circle_loop(V2::new(major, 0.0), minor, 1), vec![]), TAU, tags, owner)
}

/// A flat ring (washer) of rectangular section: radii r_in … r_out, height h.
pub fn ring(frame: &Frame, r_out: f64, r_in: f64, h: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if r_in <= 0.0 || r_in >= r_out || h <= 0.0 {
        return None;
    }
    revolve_profile(frame, region(rect_loop(r_in, 0.0, r_out, h), vec![]), TAU, tags, owner)
}

/// A capsule: a cylinder of radius r and straight length l with hemispherical ends, starting
/// at the frame origin (total length l + 2r).
pub fn capsule(frame: &Frame, r: f64, l: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    if r <= 0.0 || l < 0.0 {
        return None;
    }
    let lp = LoopBuilder::new()
        .line_to(V2::new(0.0, 0.0))
        .arc_around(V2::new(0.0, r), PI / 2.0)
        .line_to(V2::new(r, r + l))
        .arc_around(V2::new(0.0, r + l), PI / 2.0)
        .close();
    revolve_profile(frame, region(lp, vec![]), TAU, tags, owner)
}

/// A profile in the meridian half plane (x = distance from the axis ≥ 0, y = height along the
/// frame normal) turned by `sweep` radians about the frame normal.
pub fn revolve_profile(frame: &Frame, profile: ProfileRegion, sweep: f64, tags: &mut TagAllocator, owner: u64) -> Option<Body> {
    let mf = meridian_frame(frame);
    revolve(&[profile], &mf, V2::ZERO, V2::Y, 0.0, sweep, tags, owner)
}

/// Exact volumes of the primitives, for checks and quick estimates.
pub mod volume {
    use std::f64::consts::PI;
    pub fn cylinder(r: f64, h: f64) -> f64 {
        PI * r * r * h
    }
    pub fn cone(r0: f64, r1: f64, h: f64) -> f64 {
        PI * h * (r0 * r0 + r0 * r1 + r1 * r1) / 3.0
    }
    pub fn sphere(r: f64) -> f64 {
        4.0 / 3.0 * PI * r * r * r
    }
    pub fn sphere_segment(r: f64, z0: f64, z1: f64) -> f64 {
        let f = |z: f64| PI * (r * r * z - z * z * z / 3.0);
        f(z1.min(r)) - f(z0.max(-r))
    }
    pub fn torus(major: f64, minor: f64) -> f64 {
        2.0 * PI * PI * major * minor * minor
    }
    pub fn capsule(r: f64, l: f64) -> f64 {
        PI * r * r * l + sphere(r)
    }
    pub fn rounded_plate(sx: f64, sy: f64, r: f64, h: f64) -> f64 {
        (sx * sy - (4.0 - PI) * r * r) * h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::brep::tess::tessellate;
    use crate::kernel::brep::TessOptions;
    use crate::kernel::csg::signed_volume;

    fn tilted() -> Frame {
        let z = V3::new(0.3, -0.4, 1.0).normalize();
        let x = safe_norm(V3::X - z * z.x, V3::Y);
        Frame { origin: V3::new(5.0, -2.0, 1.0), x, y: z.cross(x) }
    }

    fn check(b: Option<Body>, exact: f64, name: &str) -> Body {
        let b = b.unwrap_or_else(|| panic!("{name}: no body"));
        b.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        let opt = TessOptions { max_angle: TAU / 256.0, ..TessOptions::default() };
        let v = signed_volume(&tessellate(&b, &opt));
        assert!((v - exact).abs() < 2e-3 * exact, "{name}: tessellated {v} vs {exact}");
        b
    }

    #[test]
    fn primitives_are_valid_closed_solids() {
        let mut t = TagAllocator::default();
        let f = tilted();
        check(block(V3::new(1.0, 2.0, 3.0), V3::new(-1.0, 5.0, 4.0), &mut t, 1), 2.0 * 3.0 * 1.0, "block");
        check(block_in(&f, 2.0, 3.0, 4.0, &mut t, 1), 24.0, "block_in");
        check(polygon_prism(&f, 6, 2.0, 3.0, &mut t, 1), 1.5 * 3f64.sqrt() * 4.0 * 3.0, "hex prism");
        check(rounded_plate(&f, 10.0, 6.0, 1.5, 2.0, &mut t, 1), volume::rounded_plate(10.0, 6.0, 1.5, 2.0), "rounded plate");
        check(cylinder(&f, 2.0, 5.0, &mut t, 1), volume::cylinder(2.0, 5.0), "cylinder");
        check(tube(&f, 3.0, 2.0, 4.0, &mut t, 1), volume::cylinder(3.0, 4.0) - volume::cylinder(2.0, 4.0), "tube");
        check(cone(&f, 3.0, 1.0, 4.0, &mut t, 1), volume::cone(3.0, 1.0, 4.0), "frustum");
        check(cone(&f, 3.0, 0.0, 4.0, &mut t, 1), volume::cone(3.0, 0.0, 4.0), "cone");
        check(sphere(V3::new(1.0, 1.0, 1.0), 2.5, &mut t, 1), volume::sphere(2.5), "sphere");
        check(sphere_segment(&f, 3.0, -1.0, 2.0, &mut t, 1), volume::sphere_segment(3.0, -1.0, 2.0), "segment");
        check(sphere_segment(&f, 3.0, 1.0, 3.0, &mut t, 1), volume::sphere_segment(3.0, 1.0, 3.0), "cap");
        check(torus(&f, 5.0, 1.5, &mut t, 1), volume::torus(5.0, 1.5), "torus");
        check(ring(&f, 4.0, 2.5, 1.0, &mut t, 1), volume::cylinder(4.0, 1.0) - volume::cylinder(2.5, 1.0), "ring");
        check(capsule(&f, 1.0, 3.0, &mut t, 1), volume::capsule(1.0, 3.0), "capsule");
    }

    #[test]
    fn primitives_reject_bad_sizes() {
        let mut t = TagAllocator::default();
        let f = Frame::WORLD;
        assert!(cylinder(&f, 0.0, 1.0, &mut t, 1).is_none());
        assert!(tube(&f, 1.0, 2.0, 1.0, &mut t, 1).is_none());
        assert!(torus(&f, 1.0, 2.0, &mut t, 1).is_none());
        assert!(rounded_rect_loop(0.0, 0.0, 2.0, 2.0, 1.5).is_none());
        assert!(cone(&f, 0.0, 0.0, 1.0, &mut t, 1).is_none());
    }

    #[test]
    fn primitives_use_true_surfaces() {
        use crate::kernel::brep::Surface;
        let mut t = TagAllocator::default();
        let s = sphere(V3::ZERO, 2.0, &mut t, 1).unwrap();
        assert!(s.faces.iter().all(|f| matches!(f.surface, Surface::Sphere { .. })));
        let tor = torus(&Frame::WORLD, 4.0, 1.0, &mut t, 1).unwrap();
        assert!(tor.faces.iter().all(|f| matches!(f.surface, Surface::Torus { .. })));
        let c = cone(&Frame::WORLD, 2.0, 1.0, 3.0, &mut t, 1).unwrap();
        assert!(c.faces.iter().any(|f| matches!(f.surface, Surface::Cone { .. })));
        assert!(c.faces.iter().filter(|f| matches!(f.surface, Surface::Plane { .. })).count() >= 2);
        let cy = cylinder(&Frame::WORLD, 1.0, 2.0, &mut t, 1).unwrap();
        assert_eq!(cy.faces.iter().filter(|f| matches!(f.surface, Surface::Cylinder { .. })).count(), 2);
        assert_eq!(cy.euler(), 2);
    }
}
