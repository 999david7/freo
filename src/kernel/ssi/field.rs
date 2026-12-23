//! Surfaces as implicit distance fields: F(p) = 0 on the surface, ∇F of unit length near it,
//! and the Hessian ∇²F, which gives the normal curvature of the surface in any direction and,
//! for two surfaces, the curvature of the curve they share.
//!
//! The analytic types (plane, cylinder, cone, sphere, torus) have closed forms; the sampled and
//! free-form types (`Revolved`, `Extruded`, `Nurbs`) go through the surface's own projection, with
//! the Hessian taken by central differences of the gradient.

use crate::kernel::brep::Surface;
use crate::kernel::math::*;
use glam::DMat3;

/// A surface as a signed distance field.
#[derive(Clone, Debug)]
pub enum Field {
    /// n·p − w, |n| = 1
    Plane { n: V3, w: f64 },
    /// ρ − r about the axis through o with unit direction z
    Cylinder { o: V3, z: V3, r: f64 },
    /// the distance to the generator in the meridian plane: ((ρ − r0) − k·h) / √(1 + k²)
    Cone { o: V3, z: V3, r0: f64, k: f64 },
    /// |p − o| − r
    Sphere { o: V3, r: f64 },
    /// the distance to the core circle minus the tube radius
    Torus { o: V3, z: V3, major: f64, minor: f64 },
    /// any other surface, through its projection; a spline surface with its `start_points`
    General(Box<(Surface, Vec<(V2, V3)>)>),
}

/// Value, gradient and Hessian of a field at one point.
#[derive(Clone, Copy, Debug)]
pub struct Eval2 {
    pub f: f64,
    pub g: V3,
    pub h: DMat3,
}

/// The radial unit vector and coordinates of p about an axis (ρ, h, radial direction); on the
/// axis the radial direction is any vector perpendicular to it.
#[inline]
fn radial(p: V3, o: V3, z: V3) -> (f64, f64, V3) {
    let d = p - o;
    let h = d.dot(z);
    let a = d - z * h;
    let rho = a.length();
    let ra = if rho > 1e-300 { a / rho } else { z.any_orthonormal_vector() };
    (rho, h, ra)
}

#[inline]
fn outer(a: V3, b: V3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

impl Field {
    /// The field of a surface. Degenerate input (a zero axis, a plane with parallel axes) gets a
    /// best-effort direction, so the result is always usable.
    pub fn of(s: &Surface) -> Field {
        let unit = |z: &V3| safe_norm(*z, V3::Z);
        match s {
            Surface::Plane { o, x, y } => {
                let n = safe_norm(x.cross(*y), V3::Z);
                Field::Plane { n, w: n.dot(*o) }
            }
            Surface::Cylinder { o, z, r, .. } => Field::Cylinder { o: *o, z: unit(z), r: r.abs() },
            Surface::Cone { o, z, r0, k, .. } => {
                // v runs along z, so a non-unit z scales the slope
                let zl = z.length().max(1e-300);
                Field::Cone { o: *o, z: unit(z), r0: *r0, k: *k / zl }
            }
            Surface::Sphere { o, r, .. } => Field::Sphere { o: *o, r: r.abs() },
            Surface::Torus { o, z, major, minor, .. } => Field::Torus { o: *o, z: unit(z), major: *major, minor: minor.abs() },
            other => {
                let starts = match other {
                    Surface::Nurbs(n) => n.start_points(),
                    _ => vec![],
                };
                Field::General(Box::new((other.clone(), starts)))
            }
        }
    }

    /// The field is one of the closed-form types.
    pub fn is_analytic(&self) -> bool {
        !matches!(self, Field::General(_))
    }

    /// The field's value: the signed distance (exact for every type except the cone and the
    /// general case, where it is the distance to first order).
    pub fn value(&self, p: V3) -> f64 {
        self.eval(p).0
    }

    /// Value and unit gradient.
    pub fn eval(&self, p: V3) -> (f64, V3) {
        match self {
            Field::Plane { n, w } => (n.dot(p) - w, *n),
            Field::Cylinder { o, z, r } => {
                let (rho, _, ra) = radial(p, *o, *z);
                (rho - r, ra)
            }
            Field::Cone { o, z, r0, k } => {
                let (rho, h, ra) = radial(p, *o, *z);
                let s = (1.0 + k * k).sqrt();
                (((rho - r0) - k * h) / s, (ra - *z * *k) / s)
            }
            Field::Sphere { o, r } => {
                let d = p - *o;
                let l = d.length();
                (l - r, if l > 1e-300 { d / l } else { V3::Z })
            }
            Field::Torus { o, z, major, minor } => {
                let (rho, h, ra) = radial(p, *o, *z);
                let c = V2::new(rho - major, h);
                let l = c.length();
                let g = if l > 1e-300 { ra * (c.x / l) + *z * (c.y / l) } else { ra };
                (l - minor, g)
            }
            Field::General(g) => {
                let (s, starts) = &**g;
                let uv = match s {
                    Surface::Nurbs(n) => {
                        let (u, v, _, _) = n.closest_among(p, starts);
                        V2::new(u, v)
                    }
                    _ => s.project(p).uv,
                };
                let q = s.eval(uv.x, uv.y);
                let n = s.normal(uv.x, uv.y);
                let n = if n.is_finite() && n.length_squared() > 0.5 { n } else { safe_norm(p - q, V3::Z) };
                ((p - q).dot(n), n)
            }
        }
    }

    /// Value, gradient and Hessian.
    pub fn eval2(&self, p: V3) -> Eval2 {
        let (f, g) = self.eval(p);
        let h = match self {
            Field::Plane { .. } => DMat3::ZERO,
            Field::Cylinder { o, z, .. } => {
                let (rho, _, ra) = radial(p, *o, *z);
                if rho <= 1e-300 {
                    DMat3::ZERO
                } else {
                    (DMat3::IDENTITY - outer(*z, *z) - outer(ra, ra)) * (1.0 / rho)
                }
            }
            Field::Cone { o, z, k, .. } => {
                let (rho, _, ra) = radial(p, *o, *z);
                let s = (1.0 + k * k).sqrt();
                if rho <= 1e-300 {
                    DMat3::ZERO
                } else {
                    (DMat3::IDENTITY - outer(*z, *z) - outer(ra, ra)) * (1.0 / (rho * s))
                }
            }
            Field::Sphere { o, .. } => {
                let d = p - *o;
                let l = d.length();
                if l <= 1e-300 {
                    DMat3::ZERO
                } else {
                    let u = d / l;
                    (DMat3::IDENTITY - outer(u, u)) * (1.0 / l)
                }
            }
            Field::Torus { o, z, major, .. } => {
                // w = p − core point; ∇²F = [(I − ŵŵᵀ) − (R/ρ) e_φ e_φᵀ] / |w|
                let (rho, h, ra) = radial(p, *o, *z);
                let w = ra * (rho - major) + *z * h;
                let wl = w.length();
                if wl <= 1e-300 || rho <= 1e-300 {
                    DMat3::ZERO
                } else {
                    let wh = w / wl;
                    let ephi = z.cross(ra);
                    (DMat3::IDENTITY - outer(wh, wh) - outer(ephi, ephi) * (major / rho)) * (1.0 / wl)
                }
            }
            Field::General(_) => {
                // central differences of the gradient, symmetrised
                let e = 1e-5 * (1.0 + p.abs().max_element());
                let col = |d: V3| (self.eval(p + d).1 - self.eval(p - d).1) / (2.0 * e);
                let m = DMat3::from_cols(col(V3::X * e), col(V3::Y * e), col(V3::Z * e));
                (m + m.transpose()) * 0.5
            }
        };
        Eval2 { f, g, h }
    }

    /// The normal curvature of the level surface through p in the unit tangent direction t.
    pub fn normal_curvature(&self, p: V3, t: V3) -> f64 {
        let e = self.eval2(p);
        let gl = e.g.length().max(1e-300);
        t.dot(e.h * t) / gl
    }

    /// The nearest point on the surface, by Newton steps along the gradient (exact in one step
    /// for the distance fields of the analytic types).
    pub fn foot(&self, p: V3) -> V3 {
        let mut x = p;
        for _ in 0..8 {
            let (f, g) = self.eval(x);
            let gg = g.length_squared();
            if gg < 1e-300 || f.abs() < 1e-15 * (1.0 + x.abs().max_element()) {
                break;
            }
            x -= g * (f / gg);
        }
        x
    }

    /// The axis of an axis-symmetric field (point, unit direction).
    pub fn axis(&self) -> Option<(V3, V3)> {
        match self {
            Field::Cylinder { o, z, .. } | Field::Cone { o, z, .. } | Field::Torus { o, z, .. } => Some((*o, *z)),
            _ => None,
        }
    }

    /// A length that sets the scale of the surface's curvature (radius; ∞ for a plane).
    pub fn radius_scale(&self) -> f64 {
        match self {
            Field::Plane { .. } => f64::INFINITY,
            Field::Cylinder { r, .. } | Field::Sphere { r, .. } => *r,
            Field::Cone { r0, .. } => r0.abs().max(1e-6),
            Field::Torus { minor, .. } => *minor,
            Field::General(_) => f64::INFINITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> Vec<(Field, V3)> {
        let z = safe_norm(V3::new(0.2, -0.3, 1.0), V3::Z);
        vec![
            (Field::Cylinder { o: V3::new(1.0, 2.0, 3.0), z, r: 4.0 }, V3::new(5.0, 1.0, 0.5)),
            (Field::Cone { o: V3::new(0.0, 1.0, 0.0), z, r0: 3.0, k: 0.4 }, V3::new(4.0, 1.0, 2.0)),
            (Field::Sphere { o: V3::new(1.0, -1.0, 2.0), r: 5.0 }, V3::new(3.0, 2.0, 5.0)),
            (Field::Torus { o: V3::ZERO, z, major: 6.0, minor: 1.5 }, V3::new(6.5, 0.7, 1.1)),
            (Field::Torus { o: V3::ZERO, z: V3::Z, major: 6.0, minor: 1.5 }, V3::new(-3.0, 4.2, -0.4)),
        ]
    }

    #[test]
    fn gradients_match_differences() {
        for (f, p) in fields() {
            let e = 1e-6;
            let g = f.eval(p).1;
            let fd = V3::new(f.value(p + V3::X * e) - f.value(p - V3::X * e), f.value(p + V3::Y * e) - f.value(p - V3::Y * e), f.value(p + V3::Z * e) - f.value(p - V3::Z * e)) / (2.0 * e);
            assert!((g - fd).length() < 1e-6, "{f:?}: {g:?} vs {fd:?}");
        }
    }

    #[test]
    fn hessians_match_differences() {
        for (f, p) in fields() {
            let e = 1e-5;
            let h = f.eval2(p).h;
            for (i, d) in [V3::X, V3::Y, V3::Z].into_iter().enumerate() {
                let fd = (f.eval(p + d * e).1 - f.eval(p - d * e).1) / (2.0 * e);
                assert!((h.col(i) - fd).length() < 1e-5, "{f:?} column {i}: {:?} vs {fd:?}", h.col(i));
            }
        }
    }

    #[test]
    fn torus_curvatures_at_the_equator() {
        let f = Field::Torus { o: V3::ZERO, z: V3::Z, major: 5.0, minor: 1.0 };
        let p = V3::new(6.0, 0.0, 0.0);
        assert!((f.normal_curvature(p, V3::Y) - 1.0 / 6.0).abs() < 1e-12);
        assert!((f.normal_curvature(p, V3::Z) - 1.0).abs() < 1e-12);
        let q = V3::new(4.0, 0.0, 0.0); // inner equator: saddle
        assert!((f.normal_curvature(q, V3::Y) + 1.0 / 4.0).abs() < 1e-12);
    }

    #[test]
    fn general_surface_agrees_with_closed_form() {
        // a cylinder as a NURBS patch: the projected field must match the analytic one
        let s = Surface::Cylinder { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z, r: 2.0 };
        let n = s.to_nurbs(0.0, std::f64::consts::PI, -1.0, 1.0).expect("exact form");
        let g = Field::of(&Surface::Nurbs(n));
        let a = Field::of(&s);
        let p = V3::new(0.3, 2.4, 0.2);
        assert!((g.value(p).abs() - a.value(p).abs()).abs() < 1e-6, "{} vs {}", g.value(p), a.value(p));
        assert!((g.normal_curvature(p, V3::X).abs() - a.normal_curvature(p, V3::X).abs()).abs() < 1e-2);
    }

    #[test]
    fn foot_lands_on_the_surface() {
        for (f, p) in fields() {
            let q = f.foot(p);
            assert!(f.value(q).abs() < 1e-12, "{f:?}");
        }
    }
}
