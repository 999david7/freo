//! Analytic intersections between the kernel's geometric primitives: rays and lines with
//! planes, triangles, spheres, cylinders, cones and tori; planes with planes and quadrics
//! (classified into lines, circles and ellipses); spheres with spheres; segment and triangle
//! pairs; and the 2D cases the sketcher and slicer need (lines, segments and circles).
//!
//! Every function returns the parameters along the first object (sorted ascending) or the
//! resulting curves, never panics on degenerate input, and treats "parallel" with a relative
//! tolerance so results stay stable for large coordinates.

use super::math::*;
use super::roots::{quadratic, quartic};

/// Relative tolerance for parallelism and tangency.
const PAR: f64 = 1e-12;

// =============================================================================================
// Rays and lines in 3D
// =============================================================================================

/// The parameter t where the line o + t·d meets the plane n·x = w (None when parallel).
pub fn line_plane(o: V3, d: V3, n: V3, w: f64) -> Option<f64> {
    let den = n.dot(d);
    if den.abs() <= PAR * n.length() * d.length() {
        return None;
    }
    Some((w - n.dot(o)) / den)
}

/// Ray / triangle (Möller–Trumbore): (t, u, v) with the hit at (1 − u − v)·a + u·b + v·c.
/// Hits from both sides count.
pub fn ray_triangle(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<(f64, f64, f64)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    let scale = e1.length() * e2.length() * d.length();
    if det.abs() <= 1e-14 * scale {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(-1e-12..=1.0 + 1e-12).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-12 || u + v > 1.0 + 1e-12 {
        return None;
    }
    Some((e2.dot(q) * inv, u, v))
}

/// Line / sphere: parameters of the (0, 1 or 2) points of o + t·d on the sphere.
pub fn line_sphere(o: V3, d: V3, c: V3, r: f64) -> Vec<f64> {
    let oc = o - c;
    quadratic(d.dot(d), 2.0 * oc.dot(d), oc.dot(oc) - r * r)
}

/// Line / infinite cylinder of radius r about the axis through c with unit direction a.
pub fn line_cylinder(o: V3, d: V3, c: V3, a: V3, r: f64) -> Vec<f64> {
    let a = safe_norm(a, V3::Z);
    let oc = o - c;
    // remove the axial part: |(oc + t d) − ((oc + t d)·a) a|² = r²
    let dp = d - a * d.dot(a);
    let op = oc - a * oc.dot(a);
    if dp.length_squared() <= PAR * PAR * d.length_squared() {
        return vec![]; // parallel to the axis: inside or outside for every t
    }
    quadratic(dp.dot(dp), 2.0 * op.dot(dp), op.dot(op) - r * r)
}

/// Line / infinite double cone with apex `apex`, unit axis a and half angle `half` (radians).
pub fn line_cone(o: V3, d: V3, apex: V3, a: V3, half: f64) -> Vec<f64> {
    let a = safe_norm(a, V3::Z);
    let cos2 = half.cos().powi(2);
    let co = o - apex;
    // (x·a)² = cos²θ |x|² for x = co + t d
    let da = d.dot(a);
    let ca = co.dot(a);
    let qa = da * da - cos2 * d.dot(d);
    let qb = 2.0 * (da * ca - cos2 * d.dot(co));
    let qc = ca * ca - cos2 * co.dot(co);
    quadratic(qa, qb, qc)
}

/// Line / torus about the axis through c (unit direction a) with major radius R and minor r:
/// the real roots of the quartic, ascending.
pub fn line_torus(o: V3, d: V3, c: V3, a: V3, major: f64, minor: f64) -> Vec<f64> {
    let a = safe_norm(a, V3::Z);
    // work in a frame with the torus centred at the origin and the axis along z; scale d to
    // unit length so the quartic is well conditioned
    let dl = d.length();
    if dl < 1e-300 {
        return vec![];
    }
    let dn = d / dl;
    let p = o - c;
    let (pz, dz) = (p.dot(a), dn.dot(a));
    let (pp, pd) = (p.dot(p), p.dot(dn));
    let k = pp - minor * minor - major * major;
    // (|x|² − r² − R²)² = 4R²(r² − z²), x = p + s dn
    let c4 = 1.0;
    let c3 = 4.0 * pd;
    let c2 = 2.0 * k + 4.0 * pd * pd + 4.0 * major * major * dz * dz;
    let c1 = 4.0 * k * pd + 8.0 * major * major * pz * dz;
    let c0 = k * k - 4.0 * major * major * (minor * minor - pz * pz);
    quartic(c4, c3, c2, c1, c0).into_iter().map(|s| s / dl).collect()
}

/// Line / axis-aligned box: the entry and exit parameters (slab method).
pub fn line_box(o: V3, d: V3, b: &BBox) -> Option<(f64, f64)> {
    if b.is_empty() {
        return None;
    }
    let mut t0 = f64::NEG_INFINITY;
    let mut t1 = f64::INFINITY;
    for k in 0..3 {
        if d[k].abs() < 1e-300 {
            if o[k] < b.min[k] || o[k] > b.max[k] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d[k];
        let (mut a, mut c) = ((b.min[k] - o[k]) * inv, (b.max[k] - o[k]) * inv);
        if a > c {
            std::mem::swap(&mut a, &mut c);
        }
        t0 = t0.max(a);
        t1 = t1.min(c);
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, t1))
}

/// The closest points of two lines p + s·u and q + t·v: (s, t). For parallel lines s = 0.
pub fn line_line_closest(p: V3, u: V3, q: V3, v: V3) -> (f64, f64) {
    let w = p - q;
    let (a, b, c) = (u.dot(u), u.dot(v), v.dot(v));
    let (d, e) = (u.dot(w), v.dot(w));
    let den = a * c - b * b;
    if den.abs() <= PAR * a * c {
        return (0.0, if c > 0.0 { e / c } else { 0.0 });
    }
    ((b * e - c * d) / den, (a * e - b * d) / den)
}

/// The closest points of the segments [p0, p1] and [q0, q1]: (s, t) in [0, 1] and the distance.
pub fn segment_segment_closest(p0: V3, p1: V3, q0: V3, q1: V3) -> (f64, f64, f64) {
    let d1 = p1 - p0;
    let d2 = q1 - q0;
    let r = p0 - q0;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let (s, t);
    if a <= 1e-300 && e <= 1e-300 {
        return (0.0, 0.0, r.length());
    }
    if a <= 1e-300 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-300 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let den = a * e - b * b;
            let mut ss = if den > PAR * a * e { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
            let mut tt = (b * ss + f) / e;
            if tt < 0.0 {
                tt = 0.0;
                ss = (-c / a).clamp(0.0, 1.0);
            } else if tt > 1.0 {
                tt = 1.0;
                ss = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = ss;
            t = tt;
        }
    }
    let dist = ((p0 + d1 * s) - (q0 + d2 * t)).length();
    (s, t, dist)
}

/// The point of triangle (a, b, c) closest to p (Ericson, Real-Time Collision Detection 5.1.5)
/// with its barycentric coordinates.
pub fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, [f64; 3]) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let den = 1.0 / (va + vb + vc);
    let v = vb * den;
    let w = vc * den;
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}

// =============================================================================================
// Planes
// =============================================================================================

/// The line where two planes n1·x = w1 and n2·x = w2 meet: (point, unit direction).
pub fn plane_plane(n1: V3, w1: f64, n2: V3, w2: f64) -> Option<(V3, V3)> {
    let d = n1.cross(n2);
    let dl2 = d.length_squared();
    if dl2 <= PAR * PAR * n1.length_squared() * n2.length_squared() {
        return None;
    }
    // the point of the line nearest the origin
    let p = (n2.cross(d) * w1 + d.cross(n1) * w2) / dl2;
    Some((p, d / dl2.sqrt()))
}

/// The point where three planes meet (None when two are parallel or all share a line).
pub fn three_planes(n1: V3, w1: f64, n2: V3, w2: f64, n3: V3, w3: f64) -> Option<V3> {
    let den = n1.dot(n2.cross(n3));
    let scale = n1.length() * n2.length() * n3.length();
    if den.abs() <= 1e-12 * scale {
        return None;
    }
    Some((n2.cross(n3) * w1 + n3.cross(n1) * w2 + n1.cross(n2) * w3) / den)
}

/// A conic section or the lines a plane cuts from a quadric.
#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    /// nothing
    Empty,
    /// a single point of tangency
    Point(V3),
    /// a line (point, unit direction)
    Line(V3, V3),
    /// two lines
    Lines([(V3, V3); 2]),
    /// a circle: centre, unit normal, radius
    Circle { c: V3, n: V3, r: f64 },
    /// an ellipse: centre, semi-axis vectors (major first)
    Ellipse { c: V3, a: V3, b: V3 },
    /// a parabola: vertex, axis direction (opening), unit x direction, focal parameter p:
    /// vertex + x·s + axis·s²/(4p)
    Parabola { vertex: V3, axis: V3, x: V3, focal: f64 },
    /// a hyperbola: centre, unit transverse axis, unit conjugate axis, semi-axes a and b
    Hyperbola { c: V3, ta: V3, ca: V3, a: f64, b: f64 },
}

/// The plane n·x = w cutting the sphere (centre c, radius r).
pub fn plane_sphere(n: V3, w: f64, c: V3, r: f64) -> Section {
    let n = safe_norm(n, V3::Z);
    let d = n.dot(c) - w;
    if d.abs() > r * (1.0 + PAR) {
        return Section::Empty;
    }
    let foot = c - n * d;
    let rr = (r * r - d * d).max(0.0).sqrt();
    if rr <= PAR * r {
        Section::Point(foot)
    } else {
        Section::Circle { c: foot, n, r: rr }
    }
}

/// The plane n·x = w cutting the infinite cylinder (axis through c with direction a,
/// radius r): a circle (perpendicular cut), an ellipse (oblique), two lines, one line
/// (tangent) or nothing (parallel and outside).
pub fn plane_cylinder(n: V3, w: f64, c: V3, a: V3, r: f64) -> Section {
    let n = safe_norm(n, V3::Z);
    let a = safe_norm(a, V3::Z);
    let cosang = n.dot(a);
    if cosang.abs() <= PAR {
        // plane parallel to the axis: lines at distance d from the axis
        let d = n.dot(c) - w;
        if d.abs() > r * (1.0 + 1e-12) {
            return Section::Empty;
        }
        let foot = c - n * d;
        let side = a.cross(n);
        let h = (r * r - d * d).max(0.0).sqrt();
        if h <= 1e-12 * r {
            return Section::Line(foot, a);
        }
        return Section::Lines([(foot + side * h, a), (foot - side * h, a)]);
    }
    // centre: where the axis meets the plane
    let t = (w - n.dot(c)) / cosang;
    let centre = c + a * t;
    if (1.0 - cosang.abs()) <= PAR {
        return Section::Circle { c: centre, n, r };
    }
    // minor axis: in the plane and perpendicular to the axis; major axis: in the plane along
    // the projection of the axis, stretched by 1/|cos|
    let minor_dir = safe_norm(n.cross(a), V3::X);
    let major_dir = safe_norm(n.cross(minor_dir), V3::Y);
    Section::Ellipse { c: centre, a: major_dir * (r / cosang.abs()), b: minor_dir * r }
}

/// The plane n·x = w cutting the double cone with apex `apex`, unit axis a and half angle
/// `half`: circles, ellipses, parabolas, hyperbolas, line pairs, one line or the apex.
pub fn plane_cone(n: V3, w: f64, apex: V3, a: V3, half: f64) -> Section {
    let n = safe_norm(n, V3::Z);
    let a = safe_norm(a, V3::Z);
    let d = n.dot(apex) - w; // signed distance of the apex
    let cos_axis = n.dot(a).abs(); // cos of the angle between normal and axis
    let beta = cos_axis.clamp(-1.0, 1.0).acos(); // angle of the plane normal to the axis
    // the plane's angle to the axis is π/2 − β; compare to the half angle
    let plane_axis = std::f64::consts::FRAC_PI_2 - beta;
    let scale = 1.0 + apex.length();
    if d.abs() <= 1e-12 * scale {
        // through the apex
        if plane_axis > half + 1e-12 {
            return Section::Point(apex);
        }
        if (plane_axis - half).abs() <= 1e-12 {
            // tangent along one generator
            let g = safe_norm(a - n * n.dot(a), a);
            return Section::Line(apex, g);
        }
        // two generators: directions in the plane at angle half to the axis
        let ax = a - n * n.dot(a);
        let axl = ax.length();
        if axl < 1e-14 {
            return Section::Point(apex);
        }
        let e1 = ax / axl;
        let e2 = n.cross(e1);
        // x = cos φ e1 + sin φ e2 with (x·a)² = cos² half → cos φ·axl = ±cos half
        let cphi = (half.cos() / axl).clamp(-1.0, 1.0);
        let sphi = (1.0 - cphi * cphi).sqrt();
        return Section::Lines([(apex, safe_norm(e1 * cphi + e2 * sphi, e1)), (apex, safe_norm(e1 * cphi - e2 * sphi, e1))]);
    }
    // sample the curve numerically and classify by the angle
    let frame = Frame::from_normal(n * w, n);
    if (1.0 - cos_axis) <= PAR {
        // perpendicular: a circle
        let t = (w - n.dot(apex)) / n.dot(a);
        let centre = apex + a * t;
        return Section::Circle { c: centre, n, r: t.abs() * half.tan() };
    }
    // the conic in the plane's frame: points x = o + X e1 + Y e2 satisfy
    // ((x − apex)·a)² − cos²θ |x − apex|² = 0, a quadratic form in (X, Y)
    let o = frame.origin;
    let (e1, e2) = (frame.x, frame.y);
    let c2 = half.cos().powi(2);
    let q = o - apex;
    let (a1, a2, a0) = (e1.dot(a), e2.dot(a), q.dot(a));
    let axx = a1 * a1 - c2;
    let ayy = a2 * a2 - c2;
    let axy = a1 * a2 - c2 * e1.dot(e2);
    let bx = a0 * a1 - c2 * q.dot(e1);
    let by = a0 * a2 - c2 * q.dot(e2);
    let cc = a0 * a0 - c2 * q.dot(q);
    conic_from_quadratic(&frame, axx, axy, ayy, bx, by, cc)
}

/// Classifies the conic A X² + 2B XY + C Y² + 2D X + 2E Y + F = 0 in a plane frame.
fn conic_from_quadratic(frame: &Frame, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Section {
    // rotate to principal axes
    let theta = 0.5 * (2.0 * b).atan2(a - c);
    let (s, co) = theta.sin_cos();
    let ap = a * co * co + 2.0 * b * s * co + c * s * s;
    let cp = a * s * s - 2.0 * b * s * co + c * co * co;
    let dp = d * co + e * s;
    let ep = -d * s + e * co;
    let to_world = |x: f64, y: f64| frame.to_world(V2::new(x * co - y * s, x * s + y * co));
    let dir = |x: f64, y: f64| frame.dir_to_world(V2::new(x * co - y * s, x * s + y * co));
    let scale = a.abs().max(c.abs()).max(b.abs()).max(1e-300);
    let zero = |v: f64| v.abs() <= 1e-10 * scale;
    if !zero(ap) && !zero(cp) {
        // centred form: ap X'² + cp Y'² = k
        let x0 = -dp / ap;
        let y0 = -ep / cp;
        let k = ap * x0 * x0 + cp * y0 * y0 - f;
        let centre = to_world(x0, y0);
        if ap * cp > 0.0 {
            if k * ap <= 0.0 {
                return if k.abs() <= 1e-12 * scale { Section::Point(centre) } else { Section::Empty };
            }
            let (ra, rb) = ((k / ap).sqrt(), (k / cp).sqrt());
            let (ua, ub) = (dir(1.0, 0.0), dir(0.0, 1.0));
            if (ra - rb).abs() <= 1e-12 * ra.max(rb) {
                return Section::Circle { c: centre, n: frame.z(), r: ra };
            }
            return if ra >= rb { Section::Ellipse { c: centre, a: ua * ra, b: ub * rb } } else { Section::Ellipse { c: centre, a: ub * rb, b: ua * ra } };
        }
        // hyperbola
        if k.abs() <= 1e-12 * scale {
            // degenerate: two lines through the centre with slopes ±sqrt(−ap/cp)
            let m = (-ap / cp).sqrt();
            return Section::Lines([(centre, safe_norm(dir(1.0, m), V3::X)), (centre, safe_norm(dir(1.0, -m), V3::X))]);
        }
        let (ta, ca, sa, sb) = if k / ap > 0.0 { (dir(1.0, 0.0), dir(0.0, 1.0), (k / ap).sqrt(), (-k / cp).sqrt()) } else { (dir(0.0, 1.0), dir(1.0, 0.0), (k / cp).sqrt(), (-k / ap).sqrt()) };
        return Section::Hyperbola { c: centre, ta, ca, a: sa, b: sb };
    }
    // parabola: one of ap, cp vanishes
    let (sq, lin, other_lin, swap) = if zero(ap) { (cp, dp, ep, true) } else { (ap, ep, dp, false) };
    // sq·T² + 2·other_lin·T + 2·lin·L + f = 0 with T the squared coordinate, L the linear one
    if lin.abs() <= 1e-12 * scale {
        // parallel lines or nothing
        let disc = other_lin * other_lin - sq * f;
        if disc < 0.0 {
            return Section::Empty;
        }
        let ts = [(-other_lin + disc.sqrt()) / sq, (-other_lin - disc.sqrt()) / sq];
        let line = |t: f64| if swap { (to_world(0.0, t), dir(1.0, 0.0)) } else { (to_world(t, 0.0), dir(0.0, 1.0)) };
        return if disc <= 1e-14 * scale { Section::Line(line(ts[0]).0, line(ts[0]).1) } else { Section::Lines([line(ts[0]), line(ts[1])]) };
    }
    // complete the square: sq (T + other_lin/sq)² = −2 lin (L − L0)
    let t0 = -other_lin / sq;
    let lv = -(sq * t0 * t0 + 2.0 * other_lin * t0 + f) / (2.0 * lin);
    let coef = -sq / (2.0 * lin); // L − lv = coef (T − t0)²
    let (vertex, axis, xdir) = if swap { (to_world(lv, t0), dir(coef.signum(), 0.0), dir(0.0, 1.0)) } else { (to_world(t0, lv), dir(0.0, coef.signum()), dir(1.0, 0.0)) };
    Section::Parabola { vertex, axis, x: xdir, focal: 1.0 / (4.0 * coef.abs()) }
}

impl Section {
    /// Points along the section (n per closed curve, or over ±extent for open ones).
    pub fn sample(&self, n: usize, extent: f64) -> Vec<Vec<V3>> {
        let n = n.max(2);
        match self {
            Section::Empty => vec![],
            Section::Point(p) => vec![vec![*p]],
            Section::Line(p, d) => vec![vec![*p - *d * extent, *p + *d * extent]],
            Section::Lines(ls) => ls.iter().map(|(p, d)| vec![*p - *d * extent, *p + *d * extent]).collect(),
            Section::Circle { c, n: nn, r } => {
                let f = Frame::from_normal(*c, *nn);
                vec![(0..=n).map(|i| f.to_world(V2::from_angle(i as f64 / n as f64 * std::f64::consts::TAU) * *r)).collect()]
            }
            Section::Ellipse { c, a, b } => vec![(0..=n).map(|i| {
                let t = i as f64 / n as f64 * std::f64::consts::TAU;
                *c + *a * t.cos() + *b * t.sin()
            }).collect()],
            Section::Parabola { vertex, axis, x, focal } => vec![(0..=n).map(|i| {
                let s = -extent + 2.0 * extent * i as f64 / n as f64;
                *vertex + *x * s + *axis * (s * s / (4.0 * focal))
            }).collect()],
            Section::Hyperbola { c, ta, ca, a, b } => {
                let half = |sg: f64| -> Vec<V3> {
                    let tmax = (extent / a.max(1e-300)).max(1.0).acosh();
                    (0..=n).map(|i| {
                        let t = -tmax + 2.0 * tmax * i as f64 / n as f64;
                        *c + *ta * (sg * a * t.cosh()) + *ca * (b * t.sinh())
                    }).collect()
                };
                vec![half(1.0), half(-1.0)]
            }
        }
    }
}

// =============================================================================================
// Spheres
// =============================================================================================

/// Two spheres: the circle they share (or a point when they touch).
pub fn sphere_sphere(c1: V3, r1: f64, c2: V3, r2: f64) -> Section {
    let d = c2 - c1;
    let dl = d.length();
    if dl <= 1e-14 * (1.0 + r1 + r2) {
        return Section::Empty; // concentric (identical spheres coincide everywhere)
    }
    if dl > r1 + r2 + 1e-12 * (r1 + r2) || dl < (r1 - r2).abs() - 1e-12 * (r1 + r2) {
        return Section::Empty;
    }
    let n = d / dl;
    let x = (dl * dl + r1 * r1 - r2 * r2) / (2.0 * dl);
    let h2 = r1 * r1 - x * x;
    let c = c1 + n * x;
    if h2 <= 1e-12 * r1 * r1 {
        return Section::Point(c);
    }
    Section::Circle { c, n, r: h2.sqrt() }
}

// =============================================================================================
// Triangles
// =============================================================================================

/// Whether two triangles share a point (Möller's interval overlap test, with the coplanar
/// case handled in 2D).
pub fn triangles_intersect(t1: [V3; 3], t2: [V3; 3]) -> bool {
    triangle_triangle_segment(t1, t2).is_some() || coplanar_overlap(t1, t2)
}

fn coplanar_overlap(t1: [V3; 3], t2: [V3; 3]) -> bool {
    let n = (t1[1] - t1[0]).cross(t1[2] - t1[0]);
    let nl = n.length();
    if nl < 1e-300 {
        return false;
    }
    let scale = (t1[1] - t1[0]).length().max((t1[2] - t1[0]).length());
    if t2.iter().any(|p| (n.dot(*p - t1[0]) / nl).abs() > 1e-10 * scale) {
        return false;
    }
    // project to the dominant plane
    let k = if n.x.abs() >= n.y.abs() && n.x.abs() >= n.z.abs() { 0 } else if n.y.abs() >= n.z.abs() { 1 } else { 2 };
    let pr = |p: V3| match k {
        0 => V2::new(p.y, p.z),
        1 => V2::new(p.z, p.x),
        _ => V2::new(p.x, p.y),
    };
    let a: Vec<V2> = t1.iter().map(|p| pr(*p)).collect();
    let b: Vec<V2> = t2.iter().map(|p| pr(*p)).collect();
    use super::predicates::{point_in_triangle2, segments_intersect2};
    for i in 0..3 {
        for j in 0..3 {
            if segments_intersect2(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]) {
                return true;
            }
        }
    }
    point_in_triangle2(a[0], b[0], b[1], b[2]) >= 0 || point_in_triangle2(b[0], a[0], a[1], a[2]) >= 0
}

/// The segment two non-coplanar triangles share, if any.
pub fn triangle_triangle_segment(t1: [V3; 3], t2: [V3; 3]) -> Option<(V3, V3)> {
    let n2 = (t2[1] - t2[0]).cross(t2[2] - t2[0]);
    let n1 = (t1[1] - t1[0]).cross(t1[2] - t1[0]);
    if n1.length_squared() < 1e-300 || n2.length_squared() < 1e-300 {
        return None;
    }
    let side = |n: V3, o: V3, t: &[V3; 3]| -> [f64; 3] {
        let scale = n.length() * t.iter().map(|p| (*p - o).length()).fold(0.0, f64::max).max(1e-300);
        let mut d = [0.0; 3];
        for i in 0..3 {
            let v = n.dot(t[i] - o);
            d[i] = if v.abs() <= 1e-12 * scale { 0.0 } else { v };
        }
        d
    };
    let d1 = side(n2, t2[0], &t1);
    if (d1[0] > 0.0 && d1[1] > 0.0 && d1[2] > 0.0) || (d1[0] < 0.0 && d1[1] < 0.0 && d1[2] < 0.0) {
        return None;
    }
    let d2 = side(n1, t1[0], &t2);
    if (d2[0] > 0.0 && d2[1] > 0.0 && d2[2] > 0.0) || (d2[0] < 0.0 && d2[1] < 0.0 && d2[2] < 0.0) {
        return None;
    }
    if d1.iter().all(|x| *x == 0.0) {
        return None; // coplanar
    }
    // the segment of each triangle on the other's plane
    let cut = |t: &[V3; 3], d: &[f64; 3]| -> Option<(V3, V3)> {
        let mut pts: Vec<V3> = vec![];
        for i in 0..3 {
            let j = (i + 1) % 3;
            if d[i] == 0.0 {
                pts.push(t[i]);
            }
            if (d[i] > 0.0 && d[j] < 0.0) || (d[i] < 0.0 && d[j] > 0.0) {
                let s = d[i] / (d[i] - d[j]);
                pts.push(t[i] + (t[j] - t[i]) * s);
            }
        }
        match pts.len() {
            0 => None,
            1 => Some((pts[0], pts[0])),
            _ => Some((pts[0], pts[1])),
        }
    };
    let (a0, a1) = cut(&t1, &d1)?;
    let (b0, b1) = cut(&t2, &d2)?;
    // both segments lie on the line of the planes; overlap them along its direction
    let dir = n1.cross(n2);
    let proj = |p: V3| p.dot(dir);
    let (mut sa0, mut sa1) = (proj(a0), proj(a1));
    let (mut pa0, mut pa1) = (a0, a1);
    if sa0 > sa1 {
        std::mem::swap(&mut sa0, &mut sa1);
        std::mem::swap(&mut pa0, &mut pa1);
    }
    let (mut sb0, mut sb1) = (proj(b0), proj(b1));
    let (mut pb0, mut pb1) = (b0, b1);
    if sb0 > sb1 {
        std::mem::swap(&mut sb0, &mut sb1);
        std::mem::swap(&mut pb0, &mut pb1);
    }
    let tol = 1e-12 * (dir.length() * (1.0 + a0.length().max(b0.length())));
    if sa1 < sb0 - tol || sb1 < sa0 - tol {
        return None;
    }
    let start = if sa0 >= sb0 { pa0 } else { pb0 };
    let end = if sa1 <= sb1 { pa1 } else { pb1 };
    Some((start, end))
}

/// Whether a triangle and an axis-aligned box overlap (separating axis test, Akenine-Möller).
pub fn triangle_box_overlap(t: [V3; 3], b: &BBox) -> bool {
    let c = b.center();
    let h = b.size() * 0.5;
    let v = [t[0] - c, t[1] - c, t[2] - c];
    let e = [v[1] - v[0], v[2] - v[1], v[0] - v[2]];
    // 9 edge cross-product axes
    for ed in &e {
        for k in 0..3 {
            let mut axis = V3::ZERO;
            axis[k] = 1.0;
            let a = axis.cross(*ed);
            if a.length_squared() < 1e-300 {
                continue;
            }
            let p: Vec<f64> = v.iter().map(|q| q.dot(a)).collect();
            let r = h.x * a.x.abs() + h.y * a.y.abs() + h.z * a.z.abs();
            let (mn, mx) = (p.iter().copied().fold(f64::INFINITY, f64::min), p.iter().copied().fold(f64::NEG_INFINITY, f64::max));
            if mn > r || mx < -r {
                return false;
            }
        }
    }
    // the box's face normals
    for k in 0..3 {
        let mn = v.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min);
        let mx = v.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max);
        if mn > h[k] || mx < -h[k] {
            return false;
        }
    }
    // the triangle's normal
    let n = e[0].cross(e[1]);
    let d = n.dot(v[0]);
    let r = h.x * n.x.abs() + h.y * n.y.abs() + h.z * n.z.abs();
    d.abs() <= r
}

// =============================================================================================
// 2D
// =============================================================================================

/// The parameters (s, t) where the lines p + s·u and q + t·v cross in the plane.
pub fn line_line2(p: V2, u: V2, q: V2, v: V2) -> Option<(f64, f64)> {
    let den = cross2(u, v);
    if den.abs() <= PAR * u.length() * v.length() {
        return None;
    }
    let w = q - p;
    Some((cross2(w, v) / den, cross2(w, u) / den))
}

/// Where the segments [a, b] and [c, d] cross: the point and the parameters on both.
/// Collinear overlaps return their first shared point.
pub fn segment_segment2(a: V2, b: V2, c: V2, d: V2) -> Option<(V2, f64, f64)> {
    let u = b - a;
    let v = d - c;
    let eps = 1e-12;
    match line_line2(a, u, c, v) {
        Some((s, t)) => {
            if s >= -eps && s <= 1.0 + eps && t >= -eps && t <= 1.0 + eps {
                let s = s.clamp(0.0, 1.0);
                Some((a + u * s, s, t.clamp(0.0, 1.0)))
            } else {
                None
            }
        }
        None => {
            // parallel: collinear?
            let scale = u.length().max(v.length()).max(1e-300);
            if cross2(c - a, u).abs() > 1e-12 * scale * scale {
                return None;
            }
            let l2 = u.length_squared().max(1e-300);
            let t0 = (c - a).dot(u) / l2;
            let t1 = (d - a).dot(u) / l2;
            let (lo, hi) = (t0.min(t1), t0.max(t1));
            if hi < -eps || lo > 1.0 + eps {
                return None;
            }
            let s = lo.max(0.0);
            let p = a + u * s;
            let vl2 = v.length_squared().max(1e-300);
            Some((p, s, (p - c).dot(v) / vl2))
        }
    }
}

/// The line p + t·d meeting the circle (centre c, radius r): parameters ascending.
pub fn line_circle2(p: V2, d: V2, c: V2, r: f64) -> Vec<f64> {
    let f = p - c;
    quadratic(d.dot(d), 2.0 * f.dot(d), f.dot(f) - r * r)
}

/// Two circles: their 0, 1 or 2 common points.
pub fn circle_circle2(c1: V2, r1: f64, c2: V2, r2: f64) -> Vec<V2> {
    let d = c2 - c1;
    let dl = d.length();
    let tol = 1e-12 * (r1 + r2).max(1e-300);
    if dl < tol || dl > r1 + r2 + tol || dl < (r1 - r2).abs() - tol {
        return vec![];
    }
    let a = (dl * dl + r1 * r1 - r2 * r2) / (2.0 * dl);
    let h2 = r1 * r1 - a * a;
    let m = c1 + d * (a / dl);
    if h2 <= tol * r1 {
        return vec![m];
    }
    let h = h2.sqrt();
    let off = perp_left(d / dl) * h;
    vec![m + off, m - off]
}

/// The tangent lines from point p to the circle (c, r): the touching points.
pub fn tangents_point_circle2(p: V2, c: V2, r: f64) -> Vec<V2> {
    let d = p - c;
    let l2 = d.length_squared();
    if l2 < r * r * (1.0 - 1e-12) {
        return vec![];
    }
    if (l2 - r * r).abs() <= 1e-12 * l2 {
        return vec![p];
    }
    // touching points: c + r²/|d|² d ± r sqrt(|d|² − r²)/|d|² perp(d)
    let k = r * r / l2;
    let h = r * (l2 - r * r).sqrt() / l2;
    vec![c + d * k + perp_left(d) * h, c + d * k - perp_left(d) * h]
}

/// The common tangents of two circles: (point on the first, point on the second) pairs; outer
/// tangents first, then the inner ones.
pub fn tangents_circle_circle2(c1: V2, r1: f64, c2: V2, r2: f64) -> Vec<(V2, V2)> {
    let d = c2 - c1;
    let dl = d.length();
    let mut out = vec![];
    if dl < 1e-14 {
        return out;
    }
    let u = d / dl;
    let v = perp_left(u);
    for &sign in &[1.0, -1.0] {
        // sign = 1: outer (radii same side), −1: inner
        let rr = r1 - sign * r2;
        let cosa = rr / dl;
        if cosa.abs() > 1.0 + 1e-12 {
            continue;
        }
        let cosa = cosa.clamp(-1.0, 1.0);
        let sina = (1.0 - cosa * cosa).sqrt();
        for &k in &[1.0, -1.0] {
            let n = u * cosa + v * (k * sina);
            out.push((c1 + n * r1, c2 + n * (sign * r2)));
            if sina < 1e-12 {
                break;
            }
        }
    }
    out
}

/// The circle through three points (centre, radius); None when they are collinear.
pub fn circle_through3(a: V2, b: V2, c: V2) -> Option<(V2, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    let scale = (b - a).length() * (c - a).length();
    if d.abs() <= 1e-12 * scale {
        return None;
    }
    let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
    let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
    let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let o = V2::new(ux, uy);
    Some((o, (a - o).length()))
}

/// The sphere through four points (centre, radius); None when they are coplanar.
pub fn sphere_through4(a: V3, b: V3, c: V3, d: V3) -> Option<(V3, f64)> {
    let (ab, ac, ad) = (b - a, c - a, d - a);
    let den = 2.0 * ab.dot(ac.cross(ad));
    let scale = ab.length() * ac.length() * ad.length();
    if den.abs() <= 1e-12 * scale {
        return None;
    }
    let o = (ac.cross(ad) * ab.length_squared() + ad.cross(ab) * ac.length_squared() + ab.cross(ac) * ad.length_squared()) / den;
    Some((a + o, o.length()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * (1.0 + b.abs())
    }

    #[test]
    fn rays_hit_quadrics() {
        let t = line_sphere(V3::new(-10.0, 0.0, 0.0), V3::X, V3::ZERO, 2.0);
        assert!(t.len() == 2 && close(t[0], 8.0) && close(t[1], 12.0));
        let t = line_cylinder(V3::new(-10.0, 0.0, 5.0), V3::X, V3::ZERO, V3::Z, 3.0);
        assert!(t.len() == 2 && close(t[0], 7.0) && close(t[1], 13.0));
        assert!(line_cylinder(V3::new(0.0, 0.0, -5.0), V3::Z, V3::ZERO, V3::Z, 3.0).is_empty());
        // 45° cone: hits at x = ±|z|
        let t = line_cone(V3::new(-10.0, 0.0, 2.0), V3::X, V3::ZERO, V3::Z, PI / 4.0);
        assert!(t.len() == 2 && close(t[0], 8.0) && close(t[1], 12.0), "{:?}", t);
        // torus R=5 r=1 in the xy-plane: the x-axis meets it at ±4, ±6
        let t = line_torus(V3::new(-10.0, 0.0, 0.0), V3::X * 2.0, V3::ZERO, V3::Z, 5.0, 1.0);
        assert_eq!(t.len(), 4, "{:?}", t);
        for (got, want) in t.iter().zip([2.0, 3.0, 7.0, 8.0]) {
            assert!(close(*got, want), "{:?}", t);
        }
        // through the hole along z: misses
        assert!(line_torus(V3::new(0.0, 0.0, -10.0), V3::Z, V3::ZERO, V3::Z, 5.0, 1.0).is_empty());
        // along z through the tube centre: two hits at z = ±1
        let t = line_torus(V3::new(5.0, 0.0, -10.0), V3::Z, V3::ZERO, V3::Z, 5.0, 1.0);
        assert!(t.len() == 2 && close(t[0], 9.0) && close(t[1], 11.0), "{:?}", t);
    }

    #[test]
    fn rays_hit_triangles_and_boxes() {
        let (a, b, c) = (V3::ZERO, V3::X, V3::Y);
        let (t, u, v) = ray_triangle(V3::new(0.2, 0.3, 5.0), -V3::Z, a, b, c).unwrap();
        assert!(close(t, 5.0) && close(u, 0.2) && close(v, 0.3));
        assert!(ray_triangle(V3::new(0.8, 0.8, 5.0), -V3::Z, a, b, c).is_none());
        let bx = BBox { min: V3::splat(-1.0), max: V3::splat(1.0) };
        let (t0, t1) = line_box(V3::new(-5.0, 0.0, 0.0), V3::X, &bx).unwrap();
        assert!(close(t0, 4.0) && close(t1, 6.0));
        assert!(line_box(V3::new(-5.0, 2.0, 0.0), V3::X, &bx).is_none());
        assert_eq!(line_plane(V3::ZERO, V3::Z, V3::Z, 3.0), Some(3.0));
        assert_eq!(line_plane(V3::ZERO, V3::X, V3::Z, 3.0), None);
    }

    #[test]
    fn closest_points() {
        let (s, t) = line_line_closest(V3::ZERO, V3::X, V3::new(0.0, 1.0, 1.0), V3::Y);
        assert!(close(s, 0.0) && close(t, -1.0));
        let (s, t, d) = segment_segment_closest(V3::ZERO, V3::X * 2.0, V3::new(1.0, 1.0, -1.0), V3::new(1.0, 1.0, 1.0));
        assert!(close(s, 0.5) && close(t, 0.5) && close(d, 1.0));
        let (s, t, d) = segment_segment_closest(V3::ZERO, V3::X, V3::new(3.0, 0.0, 0.0), V3::new(4.0, 0.0, 0.0));
        assert!(close(s, 1.0) && close(t, 0.0) && close(d, 2.0));
        let (p, w) = closest_on_triangle(V3::new(0.25, 0.25, 3.0), V3::ZERO, V3::X, V3::Y);
        assert!((p - V3::new(0.25, 0.25, 0.0)).length() < 1e-12 && close(w[0], 0.5));
        let (p, _) = closest_on_triangle(V3::new(2.0, 2.0, 0.0), V3::ZERO, V3::X, V3::Y);
        assert!((p - V3::new(0.5, 0.5, 0.0)).length() < 1e-12);
        let (p, _) = closest_on_triangle(V3::new(-1.0, -1.0, 0.0), V3::ZERO, V3::X, V3::Y);
        assert!(p.length() < 1e-12);
    }

    #[test]
    fn planes_meet() {
        let (p, d) = plane_plane(V3::Z, 1.0, V3::X, 2.0).unwrap();
        assert!(close(p.z, 1.0) && close(p.x, 2.0) && d.cross(V3::Y).length() < 1e-12);
        assert!(plane_plane(V3::Z, 1.0, V3::Z * 2.0, 5.0).is_none());
        let p = three_planes(V3::X, 1.0, V3::Y, 2.0, V3::Z, 3.0).unwrap();
        assert!((p - V3::new(1.0, 2.0, 3.0)).length() < 1e-12);
        assert!(three_planes(V3::X, 1.0, V3::Y, 2.0, V3::new(1.0, 1.0, 0.0), 3.0).is_none());
    }

    #[test]
    fn plane_sections_of_quadrics() {
        match plane_sphere(V3::Z, 3.0, V3::ZERO, 5.0) {
            Section::Circle { c, r, .. } => assert!(close(c.z, 3.0) && close(r, 4.0)),
            s => panic!("{:?}", s),
        }
        assert_eq!(plane_sphere(V3::Z, 6.0, V3::ZERO, 5.0), Section::Empty);
        assert!(matches!(plane_sphere(V3::Z, 5.0, V3::ZERO, 5.0), Section::Point(_)));
        // cylinder
        assert!(matches!(plane_cylinder(V3::Z, 2.0, V3::ZERO, V3::Z, 1.0), Section::Circle { .. }));
        match plane_cylinder(V3::new(0.0, 1.0, 1.0), 0.0, V3::ZERO, V3::Z, 1.0) {
            Section::Ellipse { a, b, .. } => assert!(close(a.length(), 2f64.sqrt()) && close(b.length(), 1.0)),
            s => panic!("{:?}", s),
        }
        match plane_cylinder(V3::X, 0.5, V3::ZERO, V3::Z, 1.0) {
            Section::Lines(l) => assert!(close(l[0].0.y.abs(), 0.75f64.sqrt())),
            s => panic!("{:?}", s),
        }
        assert!(matches!(plane_cylinder(V3::X, 1.0, V3::ZERO, V3::Z, 1.0), Section::Line(..)));
        assert_eq!(plane_cylinder(V3::X, 2.0, V3::ZERO, V3::Z, 1.0), Section::Empty);
    }

    #[test]
    fn conic_sections() {
        let half = PI / 6.0;
        // perpendicular: circle of radius 2·tan 30°
        match plane_cone(V3::Z, 2.0, V3::ZERO, V3::Z, half) {
            Section::Circle { r, .. } => assert!(close(r, 2.0 * half.tan())),
            s => panic!("{:?}", s),
        }
        // slightly tilted: ellipse; every sample lies on the cone
        let on_cone = |p: V3| (p.z.abs() * half.tan() - (p.x * p.x + p.y * p.y).sqrt()).abs() < 1e-8 * (1.0 + p.length());
        let n = V3::new(0.2, 0.0, 1.0).normalize();
        let s = plane_cone(n, 2.0, V3::ZERO, V3::Z, half);
        assert!(matches!(s, Section::Ellipse { .. }), "{:?}", s);
        for p in &s.sample(32, 10.0)[0] {
            assert!(on_cone(*p) && (p.dot(n) - 2.0).abs() < 1e-9);
        }
        // parallel to a generator: parabola
        let n = V3::new(half.cos(), 0.0, half.sin());
        let s = plane_cone(n, 1.0, V3::ZERO, V3::Z, half);
        assert!(matches!(s, Section::Parabola { .. }), "{:?}", s);
        for p in &s.sample(20, 3.0)[0] {
            assert!(on_cone(*p) && (p.dot(n) - 1.0).abs() < 1e-9, "{:?}", p);
        }
        // parallel to the axis: hyperbola
        let s = plane_cone(V3::X, 1.0, V3::ZERO, V3::Z, half);
        assert!(matches!(s, Section::Hyperbola { .. }), "{:?}", s);
        for branch in s.sample(20, 5.0) {
            for p in branch {
                assert!(on_cone(p) && (p.x - 1.0).abs() < 1e-9, "{:?}", p);
            }
        }
        // through the apex
        assert!(matches!(plane_cone(V3::Z, 0.0, V3::ZERO, V3::Z, half), Section::Point(_)));
        assert!(matches!(plane_cone(V3::X, 0.0, V3::ZERO, V3::Z, half), Section::Lines(_)));
    }

    #[test]
    fn spheres_and_triangles() {
        match sphere_sphere(V3::ZERO, 5.0, V3::X * 8.0, 5.0) {
            Section::Circle { c, r, .. } => assert!(close(c.x, 4.0) && close(r, 3.0)),
            s => panic!("{:?}", s),
        }
        assert!(matches!(sphere_sphere(V3::ZERO, 1.0, V3::X * 2.0, 1.0), Section::Point(_)));
        assert_eq!(sphere_sphere(V3::ZERO, 1.0, V3::X * 3.0, 1.0), Section::Empty);
        let t1 = [V3::ZERO, V3::X * 2.0, V3::Y * 2.0];
        let t2 = [V3::new(0.5, 0.5, -1.0), V3::new(0.5, 0.5, 1.0), V3::new(3.0, 0.5, 0.0)];
        let (a, b) = triangle_triangle_segment(t1, t2).unwrap();
        assert!(a.z.abs() < 1e-12 && b.z.abs() < 1e-12 && close((a - b).length(), 1.0), "{:?} {:?}", a, b);
        assert!(triangles_intersect(t1, t2));
        let far = [V3::new(5.0, 5.0, 5.0), V3::new(6.0, 5.0, 5.0), V3::new(5.0, 6.0, 5.0)];
        assert!(!triangles_intersect(t1, far));
        let cop = [V3::new(0.5, 0.5, 0.0), V3::new(1.5, 0.5, 0.0), V3::new(0.5, 1.5, 0.0)];
        assert!(triangles_intersect(t1, cop));
        let bx = BBox { min: V3::splat(-1.0), max: V3::splat(1.0) };
        assert!(triangle_box_overlap([V3::new(-2.0, 0.0, 0.0), V3::new(2.0, 0.0, 0.0), V3::new(0.0, 0.0, 2.0)], &bx));
        assert!(!triangle_box_overlap([V3::new(2.0, 2.0, 2.0), V3::new(3.0, 2.0, 2.0), V3::new(2.0, 3.0, 2.0)], &bx));
        // a triangle whose plane slices past the box corner
        assert!(!triangle_box_overlap([V3::new(3.0, 0.0, 0.0), V3::new(0.0, 3.0, 0.0), V3::new(0.0, 0.0, 3.0)].map(|p| p + V3::splat(0.5)), &bx));
    }

    #[test]
    fn two_dimensional() {
        let p = |x: f64, y: f64| V2::new(x, y);
        let (q, s, t) = segment_segment2(p(0.0, 0.0), p(2.0, 2.0), p(0.0, 2.0), p(2.0, 0.0)).unwrap();
        assert!((q - p(1.0, 1.0)).length() < 1e-12 && close(s, 0.5) && close(t, 0.5));
        assert!(segment_segment2(p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0), p(1.0, 1.0)).is_none());
        let (q, _, _) = segment_segment2(p(0.0, 0.0), p(2.0, 0.0), p(1.0, 0.0), p(3.0, 0.0)).unwrap();
        assert!((q - p(1.0, 0.0)).length() < 1e-12);
        let t = line_circle2(p(-5.0, 0.0), p(1.0, 0.0), p(0.0, 0.0), 3.0);
        assert!(close(t[0], 2.0) && close(t[1], 8.0));
        let c = circle_circle2(p(0.0, 0.0), 5.0, p(8.0, 0.0), 5.0);
        assert_eq!(c.len(), 2);
        assert!((c[0] - p(4.0, 3.0)).length() < 1e-12 || (c[0] - p(4.0, -3.0)).length() < 1e-12);
        let tp = tangents_point_circle2(p(5.0, 0.0), p(0.0, 0.0), 3.0);
        for q in &tp {
            assert!(close(q.length(), 3.0) && q.dot(p(5.0, 0.0) - *q).abs() < 1e-9);
        }
        let tt = tangents_circle_circle2(p(0.0, 0.0), 1.0, p(5.0, 0.0), 2.0);
        assert_eq!(tt.len(), 4);
        for (a, b) in &tt {
            let d = safe_norm2(*b - *a, V2::X);
            assert!(close(a.length(), 1.0) && close((*b - p(5.0, 0.0)).length(), 2.0));
            assert!(a.dot(d).abs() < 1e-9 && (*b - p(5.0, 0.0)).dot(d).abs() < 1e-9);
        }
        let (o, r) = circle_through3(p(1.0, 0.0), p(0.0, 1.0), p(-1.0, 0.0)).unwrap();
        assert!(o.length() < 1e-12 && close(r, 1.0));
        let (o, r) = sphere_through4(V3::X, V3::Y, -V3::X, V3::Z).unwrap();
        assert!(o.length() < 1e-12 && close(r, 1.0));
    }
}
