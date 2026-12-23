//! Solid primitives: BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS and PYRAMID, standing on the XY
//! plane through their base point with their axis along Z (AutoCAD's world UCS).
//!
//! Curved surfaces are split into four sectors (and spheres and tori into halves), so that like
//! AutoCAD's isolines a few edges show the shape in plan and wireframe views.

use std::f64::consts::{PI, TAU};

use cadcraft_geom::Vec3;
use serde_json::Value;

use super::super::express::{Q, SelectAsk, ask, ask_if};
use super::super::{CommandSpec, bad};
use super::{Mesh3, Poly3, add_solid, made, num, p3, weld};
use crate::{Result, Session};

/// Facets around a full circle.
pub(crate) const SEG: usize = 48;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("box", "Box", run_box)
            .menu(&["Draw", "Modeling", "Box"])
            .params("{corner: [x,y,z], other: [x,y,z?] | length + width?, height?} — height defaults to the Z between the corners")
            .interactive(|_| SelectAsk::boxed("BOX", run_box, false, BOX_ASKS)),
        CommandSpec::new("wedge", "Wedge", run_wedge)
            .menu(&["Draw", "Modeling", "Wedge"])
            .alias(&["we"])
            .params("{corner, other | length + width?, height?} (the slope falls from the first corner's side to the other's)")
            .interactive(|_| SelectAsk::boxed("WEDGE", run_wedge, false, BOX_ASKS)),
        CommandSpec::new("cylinder", "Cylinder", run_cylinder)
            .menu(&["Draw", "Modeling", "Cylinder"])
            .alias(&["cyl"])
            .params("{center: [x,y,z], radius, height}")
            .interactive(|_| SelectAsk::boxed("CYLINDER", run_cylinder, false, CYL_ASKS)),
        CommandSpec::new("cone", "Cone", run_cone)
            .menu(&["Draw", "Modeling", "Cone"])
            .params("{center, radius, height, top?: top radius (0: a point)}")
            .interactive(|_| SelectAsk::boxed("CONE", run_cone, false, CONE_ASKS)),
        CommandSpec::new("sphere", "Sphere", run_sphere)
            .menu(&["Draw", "Modeling", "Sphere"])
            .params("{center, radius}")
            .interactive(|_| SelectAsk::boxed("SPHERE", run_sphere, false, SPHERE_ASKS)),
        CommandSpec::new("torus", "Torus", run_torus)
            .menu(&["Draw", "Modeling", "Torus"])
            .alias(&["tor"])
            .params("{center, radius: of the torus, tube: tube radius}")
            .interactive(|_| SelectAsk::boxed("TORUS", run_torus, false, TORUS_ASKS)),
        CommandSpec::new("pyramid", "Pyramid", run_pyramid)
            .menu(&["Draw", "Modeling", "Pyramid"])
            .alias(&["pyr"])
            .params("{center, radius: to the base corners, height, sides?: 3–32 (4), top?: top radius (0: a point)}")
            .interactive(|_| SelectAsk::boxed("PYRAMID", run_pyramid, false, PYR_ASKS)),
    ]
}

const BOX_ASKS: &[super::super::express::Ask] = &[
    ask("corner", "Specify first corner", Q::P3, ""),
    ask("other", "Specify other corner", Q::P3, ""),
    ask("height", "Specify height", Q::Dist("other"), ""),
];
const CYL_ASKS: &[super::super::express::Ask] = &[
    ask("center", "Specify center point of base", Q::P3, ""),
    ask("radius", "Specify base radius", Q::Dist("center"), ""),
    ask("height", "Specify height", Q::Dist("center"), ""),
];
const CONE_ASKS: &[super::super::express::Ask] = &[
    ask("center", "Specify center point of base", Q::P3, ""),
    ask("radius", "Specify base radius", Q::Dist("center"), ""),
    ask("height", "Specify height", Q::Dist("center"), ""),
    ask("top", "Specify top radius", Q::Num, "0"),
];
const SPHERE_ASKS: &[super::super::express::Ask] = &[ask("center", "Specify center point", Q::P3, ""), ask("radius", "Specify radius", Q::Dist("center"), "")];
const TORUS_ASKS: &[super::super::express::Ask] = &[
    ask("center", "Specify center point", Q::P3, ""),
    ask("radius", "Specify radius", Q::Dist("center"), ""),
    ask("tube", "Specify tube radius", Q::Num, ""),
];
const PYR_ASKS: &[super::super::express::Ask] = &[
    ask("center", "Specify center point of base", Q::P3Kw(&["Sides"]), ""),
    ask_if("center=sides", "sides", "Enter number of sides", Q::Num, "4"),
    ask_if("center=sides", "center", "Specify center point of base", Q::P3, ""),
    ask("radius", "Specify base radius", Q::Dist("center"), ""),
    ask("height", "Specify height", Q::Dist("center"), ""),
];

fn need(cmd: &str, p: &Value, key: &str) -> Result<f64> {
    num(p, key).ok_or_else(|| bad(cmd, format!("`{key}` (a number) is required")))
}

fn need_p(cmd: &str, p: &Value, key: &str) -> Result<Vec3> {
    p3(p, key).ok_or_else(|| bad(cmd, format!("`{key}` (a point [x,y,z]) is required")))
}

fn positive(cmd: &str, key: &str, v: f64) -> Result<f64> {
    if v > 0.0 { Ok(v) } else { Err(bad(cmd, format!("`{key}` must be positive"))) }
}

fn nonzero(cmd: &str, key: &str, v: f64) -> Result<f64> {
    if v.abs() > 1e-12 { Ok(v) } else { Err(bad(cmd, format!("`{key}` must not be zero"))) }
}

/// The base rectangle and height of a box-like command: corners, or a corner with length and
/// width; the height is given, else the Z between the corners.
fn box_dims(cmd: &str, p: &Value) -> Result<(Vec3, f64, f64, f64)> {
    let c = need_p(cmd, p, "corner")?;
    let (dx, dy, dz) = match p3(p, "other") {
        Some(o) => (o.x - c.x, o.y - c.y, o.z - c.z),
        None => {
            let l = need(cmd, p, "length")?;
            (l, num(p, "width").unwrap_or(l), 0.0)
        }
    };
    let h = num(p, "height").filter(|h| h.abs() > 1e-12).unwrap_or(dz);
    // a cube from a corner and a length
    let h = if h.abs() <= 1e-12 && p.get("cube").is_some() { dx } else { h };
    Ok((c, nonzero(cmd, "length", dx)?, nonzero(cmd, "width", dy)?, nonzero(cmd, "height", h)?))
}

/// Orient each convex polygon outward: away from `inside(polygon centre)`.
fn orient(polys: &mut [Poly3], inside: impl Fn(Vec3) -> Vec3) {
    for p in polys {
        let n = p.pts.len();
        if n < 3 {
            continue;
        }
        let c = p.pts.iter().fold(Vec3::ZERO, |a, &q| a + q) * (1.0 / n as f64);
        let mut nrm = Vec3::ZERO;
        for i in 0..n {
            nrm = nrm + p.pts[i].cross(p.pts[(i + 1) % n]);
        }
        if nrm.dot(c - inside(c)) < 0.0 {
            p.pts.reverse();
        }
    }
}

fn centre_of(polys: &[Poly3]) -> Vec3 {
    let (sum, n) = polys.iter().flat_map(|p| p.pts.iter()).fold((Vec3::ZERO, 0usize), |(a, k), &q| (a + q, k + 1));
    sum * (1.0 / n.max(1) as f64)
}

fn convex(mut polys: Vec<Poly3>) -> Mesh3 {
    let c = centre_of(&polys);
    orient(&mut polys, |_| c);
    weld(&polys)
}

/// A box of these sizes (negative: the other way from the corner).
pub(crate) fn box_mesh(c: Vec3, dx: f64, dy: f64, h: f64) -> Mesh3 {
    let p = |i: f64, j: f64, k: f64| Vec3::new(c.x + dx * i, c.y + dy * j, c.z + h * k);
    let quad = |a: Vec3, b: Vec3, cc: Vec3, d: Vec3, tag| Poly3 { pts: vec![a, b, cc, d], tag };
    convex(vec![
        quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), 0),
        quad(p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.), 1),
        quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.), 2),
        quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.), 3),
        quad(p(1., 1., 0.), p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), 4),
        quad(p(0., 1., 0.), p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), 5),
    ])
}

fn wedge_mesh(c: Vec3, dx: f64, dy: f64, h: f64) -> Mesh3 {
    let p = |i: f64, j: f64, k: f64| Vec3::new(c.x + dx * i, c.y + dy * j, c.z + h * k);
    convex(vec![
        Poly3 { pts: vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.)], tag: 0 },
        Poly3 { pts: vec![p(0., 0., 0.), p(0., 1., 0.), p(0., 1., 1.), p(0., 0., 1.)], tag: 1 },
        Poly3 { pts: vec![p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 1.), p(0., 0., 1.)], tag: 2 },
        Poly3 { pts: vec![p(0., 0., 0.), p(1., 0., 0.), p(0., 0., 1.)], tag: 3 },
        Poly3 { pts: vec![p(0., 1., 0.), p(1., 1., 0.), p(0., 1., 1.)], tag: 4 },
    ])
}

/// A frustum (cylinder, cone, pyramid): `n` sides, base radius `r0` at the base point, top
/// radius `r1` at height `h`; the sides are split into sectors when `smooth`.
pub(crate) fn frustum(c: Vec3, r0: f64, r1: f64, h: f64, n: usize, start: f64, smooth: bool) -> Mesh3 {
    let ring = |r: f64, z: f64| -> Vec<Vec3> { (0..n).map(|i| start + TAU * i as f64 / n as f64).map(|a| Vec3::new(c.x + r * a.cos(), c.y + r * a.sin(), c.z + z)).collect() };
    let (b, t) = (ring(r0, 0.0), ring(r1, h));
    let mut polys = vec![Poly3 { pts: b.clone(), tag: 0 }];
    let sector = |i: usize| if smooth { 2 + (4 * i / n) as u32 } else { 2 + i as u32 };
    if r1 > 1e-12 {
        polys.push(Poly3 { pts: t.clone(), tag: 1 });
        for i in 0..n {
            let j = (i + 1) % n;
            polys.push(Poly3 { pts: vec![b[i], b[j], t[j], t[i]], tag: sector(i) });
        }
    } else {
        let apex = Vec3::new(c.x, c.y, c.z + h);
        for i in 0..n {
            polys.push(Poly3 { pts: vec![b[i], b[(i + 1) % n], apex], tag: sector(i) });
        }
    }
    convex(polys)
}

pub(crate) fn sphere_mesh(c: Vec3, r: f64) -> Mesh3 {
    let (nu, nv) = (SEG, SEG / 2);
    let at = |i: usize, j: usize| {
        let (u, v) = (TAU * i as f64 / nu as f64, PI * j as f64 / nv as f64 - PI / 2.0);
        Vec3::new(c.x + r * v.cos() * u.cos(), c.y + r * v.cos() * u.sin(), c.z + r * v.sin())
    };
    let mut polys = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            let tag = (4 * i / nu) as u32 + if j < nv / 2 { 0 } else { 4 };
            let (a, b, cc, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            let pts = if j == 0 { vec![a, cc, d] } else if j == nv - 1 { vec![a, b, cc] } else { vec![a, b, cc, d] };
            polys.push(Poly3 { pts, tag });
        }
    }
    orient(&mut polys, |_| c);
    weld(&polys)
}

pub(crate) fn torus_mesh(c: Vec3, r: f64, tube: f64) -> Mesh3 {
    let (nu, nv) = (SEG, SEG / 2);
    let at = |i: usize, j: usize| {
        let (u, v) = (TAU * i as f64 / nu as f64, TAU * j as f64 / nv as f64);
        let rr = r + tube * v.cos();
        Vec3::new(c.x + rr * u.cos(), c.y + rr * u.sin(), c.z + tube * v.sin())
    };
    let mut polys = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            let tag = (4 * i / nu) as u32 + if j < nv / 2 { 0 } else { 4 };
            polys.push(Poly3 { pts: vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], tag });
        }
    }
    // outward: away from the tube's centre circle
    orient(&mut polys, |q| {
        let d = Vec3::new(q.x - c.x, q.y - c.y, 0.0).normalized();
        Vec3::new(c.x + d.x * r, c.y + d.y * r, c.z)
    });
    weld(&polys)
}

fn done(s: &mut Session, m: Mesh3, what: &str) -> Result<Value> {
    let h = add_solid(s, &m, None)?;
    Ok(made(s, vec![h], what))
}

fn run_box(s: &mut Session, p: &Value) -> Result<Value> {
    let (c, dx, dy, h) = box_dims("box", p)?;
    done(s, box_mesh(c, dx, dy, h), "box")
}

fn run_wedge(s: &mut Session, p: &Value) -> Result<Value> {
    let (c, dx, dy, h) = box_dims("wedge", p)?;
    done(s, wedge_mesh(c, dx, dy, h), "wedge")
}

fn run_cylinder(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need_p("cylinder", p, "center")?;
    let r = positive("cylinder", "radius", need("cylinder", p, "radius")?)?;
    let h = nonzero("cylinder", "height", need("cylinder", p, "height")?)?;
    done(s, frustum(c, r, r, h, SEG, 0.0, true), "cylinder")
}

fn run_cone(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need_p("cone", p, "center")?;
    let r = positive("cone", "radius", need("cone", p, "radius")?)?;
    let h = nonzero("cone", "height", need("cone", p, "height")?)?;
    let top = num(p, "top").unwrap_or(0.0).max(0.0);
    done(s, frustum(c, r, top, h, SEG, 0.0, true), "cone")
}

fn run_sphere(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need_p("sphere", p, "center")?;
    let r = positive("sphere", "radius", need("sphere", p, "radius")?)?;
    done(s, sphere_mesh(c, r), "sphere")
}

fn run_torus(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need_p("torus", p, "center")?;
    let r = positive("torus", "radius", need("torus", p, "radius")?)?;
    let t = positive("torus", "tube", need("torus", p, "tube")?)?;
    if t >= r {
        return Err(bad("torus", "the tube radius must be smaller than the torus radius"));
    }
    done(s, torus_mesh(c, r, t), "torus")
}

fn run_pyramid(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need_p("pyramid", p, "center")?;
    let r = positive("pyramid", "radius", need("pyramid", p, "radius")?)?;
    let h = nonzero("pyramid", "height", need("pyramid", p, "height")?)?;
    let n = num(p, "sides").unwrap_or(4.0).round();
    if !(3.0..=32.0).contains(&n) {
        return Err(bad("pyramid", "`sides` must be 3 to 32"));
    }
    let n = n as usize;
    let top = num(p, "top").unwrap_or(0.0).max(0.0);
    // a square pyramid has its base edges along X and Y
    let start = if n.is_multiple_of(2) { PI / n as f64 } else { PI / 2.0 };
    done(s, frustum(c, r, top, h, n, start, false), "pyramid")
}
