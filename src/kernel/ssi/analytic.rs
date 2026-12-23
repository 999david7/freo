//! Closed-form intersections of the analytic surfaces.
//!
//! Every pair that meets in lines, circles or conics is solved exactly:
//! - a plane with a plane, sphere, cylinder or cone (`intersect::plane_*`: lines, circles,
//!   ellipses, parabolas and hyperbolas);
//! - a plane with a torus when it is perpendicular to the axis or contains it (circles);
//! - two surfaces of revolution about one axis (cylinders, cones, spheres with their centre on
//!   it, tori, planes across it): their meridians cross in points of the (ρ, h) half-plane, each
//!   of which is a circle about the axis;
//! - two cylinders with parallel axes (lines) and two spheres (a circle).
//!
//! Everything else (crossing cylinders, a cone through a sphere off its axis, a torus cut at a
//! slant …) is a space curve without a closed form: `Analytic::Unknown`, left to the marcher.

use super::field::Field;
use crate::kernel::intersect::{self, Section};
use crate::kernel::math::*;

/// The result of a closed-form intersection.
#[derive(Clone, Debug, PartialEq)]
pub enum Analytic {
    /// the curves the surfaces share (lines, circles, conics; single points where they touch)
    Curves(Vec<Section>),
    /// the surfaces do not meet
    Empty,
    /// the surfaces are the same (they share a region, not a curve)
    Coincident,
    /// no closed form for this pair: the curve has to be traced
    Unknown,
}

impl Analytic {
    /// The curves, flattened (two-line sections become two lines); empty unless `Curves`.
    pub fn curves(&self) -> Vec<Section> {
        match self {
            Analytic::Curves(v) => v.clone(),
            _ => vec![],
        }
    }
}

/// A length for relative tolerances: the size of the coordinates and radii involved.
fn scale_of(f: &Field) -> f64 {
    let s = match f {
        Field::Plane { w, .. } => w.abs(),
        Field::Cylinder { o, r, .. } => o.abs().max_element() + r,
        Field::Cone { o, r0, .. } => o.abs().max_element() + r0.abs(),
        Field::Sphere { o, r } => o.abs().max_element() + r,
        Field::Torus { o, major, minor, .. } => o.abs().max_element() + major + minor,
        Field::General(_) => 0.0,
    };
    1.0 + s
}

/// A curve of the meridian half-plane: ρ (distance from the axis) across, h (height along the
/// axis from its origin) up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meridian {
    /// p + s·d
    Line { p: V2, d: V2 },
    /// centre and radius
    Circle { c: V2, r: f64 },
}

/// The meridians of a field about the axis (o, z), when it is a surface of revolution about it
/// (or a plane across it).
fn meridians(f: &Field, o: V3, z: V3, tol: f64) -> Option<Vec<Meridian>> {
    let on_axis = |p: V3| {
        let d = p - o;
        (d - z * d.dot(z)).length() <= tol
    };
    let parallel = |a: V3| a.dot(z).abs() >= 1.0 - 1e-12;
    match f {
        Field::Cylinder { o: c, z: a, r } if parallel(*a) && on_axis(*c) => Some(vec![Meridian::Line { p: V2::new(*r, 0.0), d: V2::new(0.0, 1.0) }]),
        Field::Cone { o: c, z: a, r0, k } if parallel(*a) && on_axis(*c) => {
            let s = a.dot(z).signum();
            let ho = (*c - o).dot(z);
            // ρ = ±(r0 + k·s·(h − ho)): both nappes, the one with ρ < 0 mirrored across the axis
            Some(vec![Meridian::Line { p: V2::new(*r0, ho), d: V2::new(k * s, 1.0) }, Meridian::Line { p: V2::new(-r0, ho), d: V2::new(-k * s, 1.0) }])
        }
        Field::Sphere { o: c, r } if on_axis(*c) => Some(vec![Meridian::Circle { c: V2::new(0.0, (*c - o).dot(z)), r: *r }]),
        Field::Torus { o: c, z: a, major, minor } if parallel(*a) && on_axis(*c) => {
            let h = (*c - o).dot(z);
            Some(vec![Meridian::Circle { c: V2::new(*major, h), r: *minor }, Meridian::Circle { c: V2::new(-major, h), r: *minor }])
        }
        Field::Plane { n, w } if parallel(*n) => {
            let h = (w - n.dot(o)) / n.dot(z);
            Some(vec![Meridian::Line { p: V2::new(0.0, h), d: V2::new(1.0, 0.0) }])
        }
        _ => None,
    }
}

fn same_meridian(a: &Meridian, b: &Meridian, tol: f64) -> bool {
    match (a, b) {
        (Meridian::Line { p: p1, d: d1 }, Meridian::Line { p: p2, d: d2 }) => {
            let (u1, u2) = (safe_norm2(*d1, V2::X), safe_norm2(*d2, V2::X));
            cross2(u1, u2).abs() <= 1e-12 && cross2(*p2 - *p1, u1).abs() <= tol
        }
        (Meridian::Circle { c: c1, r: r1 }, Meridian::Circle { c: c2, r: r2 }) => (*c1 - *c2).length() <= tol && (r1 - r2).abs() <= tol,
        _ => false,
    }
}

fn meridian_points(a: &Meridian, b: &Meridian) -> Vec<V2> {
    match (a, b) {
        (Meridian::Line { p, d }, Meridian::Line { p: q, d: e }) => intersect::line_line2(*p, *d, *q, *e).map(|(s, _)| vec![*p + *d * s]).unwrap_or_default(),
        (Meridian::Line { p, d }, Meridian::Circle { c, r }) | (Meridian::Circle { c, r }, Meridian::Line { p, d }) => {
            let ts = intersect::line_circle2(*p, *d, *c, *r);
            if ts.is_empty() {
                // a line that only grazes the circle: the quadratic's discriminant can come out
                // a hair below zero, so take the foot of the perpendicular when it is on the circle
                let u = safe_norm2(*d, V2::X);
                let foot = *p + u * (*c - *p).dot(u);
                if ((foot - *c).length() - r).abs() <= 1e-9 * (1.0 + r) {
                    return vec![foot];
                }
            }
            ts.into_iter().map(|t| *p + *d * t).collect()
        }
        (Meridian::Circle { c, r }, Meridian::Circle { c: c2, r: r2 }) => intersect::circle_circle2(*c, *r, *c2, *r2),
    }
}

/// Two surfaces of revolution about one axis (one of them may be a plane across it, a sphere
/// counts when its centre is on the axis): circles about the axis.
fn coaxial(f1: &Field, f2: &Field, o: V3, z: V3, tol: f64) -> Option<Analytic> {
    let m1 = meridians(f1, o, z, tol)?;
    let m2 = meridians(f2, o, z, tol)?;
    for a in &m1 {
        for b in &m2 {
            if same_meridian(a, b, tol) {
                return Some(Analytic::Coincident);
            }
        }
    }
    let mut out: Vec<Section> = vec![];
    let mut seen: Vec<V2> = vec![];
    for a in &m1 {
        for b in &m2 {
            for q in meridian_points(a, b) {
                if q.x < -tol || seen.iter().any(|s| (*s - q).length() <= tol) {
                    continue;
                }
                seen.push(q);
                let c = o + z * q.y;
                out.push(if q.x <= tol { Section::Point(c) } else { Section::Circle { c, n: z, r: q.x } });
            }
        }
    }
    Some(if out.is_empty() { Analytic::Empty } else { Analytic::Curves(out) })
}

/// Flattens line pairs into single lines.
fn flat(s: Section) -> Analytic {
    match s {
        Section::Empty => Analytic::Empty,
        Section::Lines([a, b]) => Analytic::Curves(vec![Section::Line(a.0, a.1), Section::Line(b.0, b.1)]),
        other => Analytic::Curves(vec![other]),
    }
}

fn plane_with(n: V3, w: f64, f: &Field, tol: f64) -> Analytic {
    match f {
        Field::Plane { n: n2, w: w2 } => match intersect::plane_plane(n, w, *n2, *w2) {
            Some((p, d)) => Analytic::Curves(vec![Section::Line(p, d)]),
            None => {
                let same = if n.dot(*n2) > 0.0 { (w - w2).abs() } else { (w + w2).abs() };
                if same <= tol {
                    Analytic::Coincident
                } else {
                    Analytic::Empty
                }
            }
        },
        Field::Sphere { o, r } => flat(intersect::plane_sphere(n, w, *o, *r)),
        Field::Cylinder { o, z, r } => flat(intersect::plane_cylinder(n, w, *o, *z, *r)),
        Field::Cone { o, z, r0, k } => {
            if k.abs() <= 1e-15 {
                return flat(intersect::plane_cylinder(n, w, *o, *z, r0.abs()));
            }
            // apex where r0 + k·h = 0
            let apex = *o - *z * (r0 / k);
            flat(intersect::plane_cone(n, w, apex, *z, k.abs().atan()))
        }
        Field::Torus { o, z, .. } => {
            let plane = Field::Plane { n, w };
            if n.dot(*z).abs() >= 1.0 - 1e-12 {
                return coaxial(&plane, f, *o, *z, tol).unwrap_or(Analytic::Unknown);
            }
            if let Field::Torus { major, minor, .. } = f {
                // a plane through the axis: the two meridian circles
                if n.dot(*z).abs() <= 1e-12 && (n.dot(*o) - w).abs() <= tol {
                    let e = safe_norm(z.cross(n), V3::X);
                    return Analytic::Curves(vec![Section::Circle { c: *o + e * *major, n, r: *minor }, Section::Circle { c: *o - e * *major, n, r: *minor }]);
                }
            }
            Analytic::Unknown
        }
        Field::General(_) => Analytic::Unknown,
    }
}

/// The closed-form intersection of two surfaces, or `Unknown` when the pair has none.
pub fn analytic(f1: &Field, f2: &Field) -> Analytic {
    let scale = scale_of(f1).max(scale_of(f2));
    let tol = 1e-9 * scale;
    if let Field::Plane { n, w } = f1 {
        return plane_with(*n, *w, f2, tol);
    }
    if let Field::Plane { n, w } = f2 {
        return plane_with(*n, *w, f1, tol);
    }
    if let (Field::Sphere { o: c1, r: r1 }, Field::Sphere { o: c2, r: r2 }) = (f1, f2) {
        if (*c1 - *c2).length() <= tol {
            return if (r1 - r2).abs() <= tol { Analytic::Coincident } else { Analytic::Empty };
        }
        return flat(intersect::sphere_sphere(*c1, *r1, *c2, *r2));
    }
    // a shared axis: one of them has an axis, and the other is symmetric about it
    for (a, b) in [(f1, f2), (f2, f1)] {
        if let Some((o, z)) = a.axis() {
            if let Some(r) = coaxial(a, b, o, z, tol) {
                return r;
            }
        }
    }
    // cylinders with parallel axes: lines along the axis through the common points of their circles
    if let (Field::Cylinder { o: o1, z: z1, r: r1 }, Field::Cylinder { o: o2, z: z2, r: r2 }) = (f1, f2) {
        if z1.dot(*z2).abs() >= 1.0 - 1e-12 {
            let fr = Frame::from_normal(*o1, *z1);
            let c2 = fr.to_local(*o2);
            let pts = intersect::circle_circle2(V2::ZERO, *r1, c2, *r2);
            if pts.is_empty() {
                return Analytic::Empty;
            }
            return Analytic::Curves(pts.into_iter().map(|q| Section::Line(fr.to_world(q), *z1)).collect());
        }
    }
    Analytic::Unknown
}

/// The distance from p to a section curve (∞ for the ones it does not measure: parabolas and
/// hyperbolas, which the edge writer does not use).
pub fn distance_to(s: &Section, p: V3) -> f64 {
    match s {
        Section::Empty => f64::INFINITY,
        Section::Point(q) => (p - *q).length(),
        Section::Line(q, d) => {
            let d = safe_norm(*d, V3::X);
            let v = p - *q;
            (v - d * v.dot(d)).length()
        }
        Section::Lines(ls) => ls.iter().map(|(q, d)| distance_to(&Section::Line(*q, *d), p)).fold(f64::INFINITY, f64::min),
        Section::Circle { c, n, r } => {
            let n = safe_norm(*n, V3::Z);
            let v = p - *c;
            let h = v.dot(n);
            let rho = (v - n * h).length();
            ((rho - r).powi(2) + h * h).sqrt()
        }
        Section::Ellipse { c, a, b } => {
            // nearest point by Newton on the eccentric angle, from the best of a coarse scan
            let v = p - *c;
            let f = |t: f64| (*a * t.cos() + *b * t.sin() - v).length_squared();
            let mut best = (0.0, f64::INFINITY);
            for i in 0..32 {
                let t = i as f64 / 32.0 * std::f64::consts::TAU;
                let d = f(t);
                if d < best.1 {
                    best = (t, d);
                }
            }
            let mut t = best.0;
            for _ in 0..20 {
                let q = *a * t.cos() + *b * t.sin() - v;
                let d1 = -*a * t.sin() + *b * t.cos();
                let d2 = -*a * t.cos() - *b * t.sin();
                let g = q.dot(d1);
                let hh = d1.dot(d1) + q.dot(d2);
                if hh.abs() < 1e-300 {
                    break;
                }
                let step = g / hh;
                t -= step;
                if step.abs() < 1e-15 {
                    break;
                }
            }
            f(t).sqrt().min(best.1.sqrt())
        }
        Section::Parabola { .. } | Section::Hyperbola { .. } => f64::INFINITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::brep::Surface;

    fn cyl(o: V3, z: V3, r: f64) -> Field {
        Field::Cylinder { o, z: z.normalize(), r }
    }

    fn on_both(f1: &Field, f2: &Field, sections: &[Section]) {
        for s in sections {
            for branch in s.sample(24, 3.0) {
                for p in branch {
                    assert!(f1.value(p).abs() < 1e-8 && f2.value(p).abs() < 1e-8, "{s:?} at {p:?}: {} {}", f1.value(p), f2.value(p));
                }
            }
        }
    }

    #[test]
    fn slanted_plane_cuts_a_cylinder_in_an_ellipse() {
        let p = Field::Plane { n: V3::new(0.0, 0.5, 1.0).normalize(), w: 1.0 };
        let c = cyl(V3::ZERO, V3::Z, 2.0);
        let r = analytic(&p, &c);
        let cs = r.curves();
        assert!(matches!(cs[..], [Section::Ellipse { .. }]), "{r:?}");
        on_both(&p, &c, &cs);
    }

    #[test]
    fn coaxial_cylinder_and_sphere_meet_in_two_circles() {
        let c = cyl(V3::new(1.0, 1.0, 0.0), V3::new(0.0, 1.0, 1.0), 3.0);
        let s = Field::Sphere { o: V3::new(1.0, 3.0, 2.0), r: 5.0 };
        let r = analytic(&c, &s);
        let cs = r.curves();
        assert_eq!(cs.len(), 2, "{r:?}");
        assert!(cs.iter().all(|s| matches!(s, Section::Circle { r, .. } if (r - 3.0).abs() < 1e-12)));
        on_both(&c, &s, &cs);
    }

    #[test]
    fn cone_through_a_torus_on_its_axis() {
        let t = Field::Torus { o: V3::ZERO, z: V3::Z, major: 5.0, minor: 1.0 };
        let k = Field::Cone { o: V3::new(0.0, 0.0, -2.0), z: V3::Z, r0: 3.0, k: 1.0 };
        let r = analytic(&t, &k);
        let cs = r.curves();
        assert_eq!(cs.len(), 2, "{r:?}");
        on_both(&t, &k, &cs);
    }

    #[test]
    fn plane_through_torus_axis_gives_meridian_circles() {
        let t = Field::Torus { o: V3::new(0.0, 1.0, 0.0), z: V3::Y, major: 4.0, minor: 1.0 };
        let p = Field::Plane { n: V3::X, w: 0.0 };
        let cs = analytic(&p, &t).curves();
        assert_eq!(cs.len(), 2);
        on_both(&p, &t, &cs);
        let q = Field::Plane { n: V3::Y, w: 1.5 };
        let cs = analytic(&q, &t).curves();
        assert_eq!(cs.len(), 2, "two latitude circles");
        on_both(&q, &t, &cs);
    }

    #[test]
    fn parallel_cylinders_meet_in_lines() {
        let a = cyl(V3::ZERO, V3::Z, 2.0);
        let b = cyl(V3::new(3.0, 0.0, 7.0), -V3::Z, 2.0);
        let cs = analytic(&a, &b).curves();
        assert_eq!(cs.len(), 2);
        on_both(&a, &b, &cs);
        assert_eq!(analytic(&a, &a), Analytic::Coincident);
        assert_eq!(analytic(&a, &cyl(V3::new(9.0, 0.0, 0.0), V3::Z, 2.0)), Analytic::Empty);
    }

    #[test]
    fn crossing_cylinders_have_no_closed_form() {
        let a = cyl(V3::ZERO, V3::Z, 2.0);
        let b = cyl(V3::ZERO, V3::X, 1.0);
        assert_eq!(analytic(&a, &b), Analytic::Unknown);
    }

    #[test]
    fn cone_tangent_to_a_sphere_touches_in_one_circle() {
        // half angle 45°, sphere of radius √2 at the apex height 2 above: tangent along a circle
        let k = Field::Cone { o: V3::ZERO, z: V3::Z, r0: 0.0, k: 1.0 };
        let s = Field::Sphere { o: V3::new(0.0, 0.0, 2.0), r: 2f64.sqrt() };
        let cs = analytic(&k, &s).curves();
        assert_eq!(cs.len(), 1, "{cs:?}");
        on_both(&k, &s, &cs);
    }

    #[test]
    fn plane_cone_through_surface_frames() {
        let s = Surface::Cone { o: V3::new(0.0, 0.0, 1.0), x: V3::X, y: V3::Y, z: V3::Z, r0: 2.0, k: -0.5 };
        let f = Field::of(&s);
        let p = Field::Plane { n: V3::new(0.2, 0.0, 1.0).normalize(), w: 1.5 };
        let cs = analytic(&p, &f).curves();
        assert!(matches!(cs[..], [Section::Ellipse { .. }]), "{cs:?}");
        on_both(&p, &f, &cs);
    }

    #[test]
    fn distances_to_sections() {
        let e = Section::Ellipse { c: V3::ZERO, a: V3::X * 3.0, b: V3::Y * 1.0 };
        assert!((distance_to(&e, V3::new(0.0, 2.0, 0.0)) - 1.0).abs() < 1e-9);
        assert!((distance_to(&e, V3::new(3.0, 0.0, 0.5)) - 0.5).abs() < 1e-9);
        let c = Section::Circle { c: V3::ZERO, n: V3::Z, r: 2.0 };
        assert!((distance_to(&c, V3::new(0.0, 0.0, 0.0)) - 2.0).abs() < 1e-12);
    }
}
