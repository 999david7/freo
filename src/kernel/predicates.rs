//! Robust geometric predicates: orientation and in-circle / in-sphere tests whose sign is always
//! right, however close to degenerate the input is.
//!
//! Each predicate first evaluates the determinant in plain floating point together with a
//! bound on its rounding error (after Shewchuk, "Adaptive Precision Floating-Point Arithmetic
//! and Fast Robust Geometric Predicates", 1997). Only when the result is smaller than that bound
//! does it fall back to exact arithmetic on floating-point expansions, so the common case costs
//! a few multiplications more than the naive formula.
//!
//! The sign convention follows the usual one:
//! * `orient2d(a, b, c) > 0` when a, b, c turn counter-clockwise,
//! * `orient3d(a, b, c, d) > 0` when d lies below the plane through a, b, c (a, b, c appear
//!   counter-clockwise seen from above),
//! * `incircle(a, b, c, d) > 0` when d lies inside the circle through a, b, c (which turn
//!   counter-clockwise),
//! * `insphere(a, b, c, d, e) > 0` when e lies inside the sphere through a, b, c, d (with
//!   `orient3d(a, b, c, d) > 0`).

use super::math::{V2, V3};
use std::cmp::Ordering;

/// Machine epsilon halved: the largest relative rounding error of one operation.
const EPSILON: f64 = f64::EPSILON * 0.5;
/// Splits a double into two non-overlapping halves of 26 bits each.
const SPLITTER: f64 = 134_217_729.0; // 2^27 + 1

const CCW_ERR_A: f64 = (3.0 + 16.0 * EPSILON) * EPSILON;
const O3D_ERR_A: f64 = (7.0 + 56.0 * EPSILON) * EPSILON;
const ICC_ERR_A: f64 = (10.0 + 96.0 * EPSILON) * EPSILON;
const ISP_ERR_A: f64 = (16.0 + 224.0 * EPSILON) * EPSILON;

// ---------------------------------------------------------------------------------------------
// Error-free transformations
// ---------------------------------------------------------------------------------------------

/// a + b as the rounded sum and its exact rounding error.
#[inline]
pub fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let bv = x - a;
    let av = x - bv;
    let br = b - bv;
    let ar = a - av;
    (x, ar + br)
}

/// a − b as the rounded difference and its exact rounding error.
#[inline]
pub fn two_diff(a: f64, b: f64) -> (f64, f64) {
    let x = a - b;
    let bv = a - x;
    let av = x + bv;
    let br = bv - b;
    let ar = a - av;
    (x, ar + br)
}

#[inline]
fn split(a: f64) -> (f64, f64) {
    let c = SPLITTER * a;
    let abig = c - a;
    let hi = c - abig;
    (hi, a - hi)
}

/// a · b as the rounded product and its exact rounding error.
#[inline]
pub fn two_product(a: f64, b: f64) -> (f64, f64) {
    let x = a * b;
    let (ahi, alo) = split(a);
    let (bhi, blo) = split(b);
    let err1 = x - ahi * bhi;
    let err2 = err1 - alo * bhi;
    let err3 = err2 - ahi * blo;
    (x, alo * blo - err3)
}

// ---------------------------------------------------------------------------------------------
// Expansions: a value as a sum of non-overlapping doubles, smallest magnitude first
// ---------------------------------------------------------------------------------------------

/// An exact real number written as the sum of its components (increasing magnitude, no two
/// overlapping in their bits). Zero components are dropped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expansion(pub Vec<f64>);

impl Expansion {
    pub fn zero() -> Expansion {
        Expansion(vec![])
    }

    pub fn from_f64(a: f64) -> Expansion {
        if a == 0.0 {
            Expansion(vec![])
        } else {
            Expansion(vec![a])
        }
    }

    /// The exact product of two doubles.
    pub fn product(a: f64, b: f64) -> Expansion {
        let (x, y) = two_product(a, b);
        Expansion::from_pair(x, y)
    }

    /// The exact difference of two doubles.
    pub fn diff(a: f64, b: f64) -> Expansion {
        let (x, y) = two_diff(a, b);
        Expansion::from_pair(x, y)
    }

    fn from_pair(hi: f64, lo: f64) -> Expansion {
        let mut v = Vec::with_capacity(2);
        if lo != 0.0 {
            v.push(lo);
        }
        if hi != 0.0 {
            v.push(hi);
        }
        Expansion(v)
    }

    /// Sum of two expansions (fast expansion sum with zero elimination).
    pub fn add(&self, o: &Expansion) -> Expansion {
        let (e, f) = (&self.0, &o.0);
        if e.is_empty() {
            return o.clone();
        }
        if f.is_empty() {
            return self.clone();
        }
        // merge by magnitude
        let mut merged = Vec::with_capacity(e.len() + f.len());
        let (mut i, mut j) = (0, 0);
        while i < e.len() && j < f.len() {
            if e[i].abs() < f[j].abs() {
                merged.push(e[i]);
                i += 1;
            } else {
                merged.push(f[j]);
                j += 1;
            }
        }
        merged.extend_from_slice(&e[i..]);
        merged.extend_from_slice(&f[j..]);
        let mut out = Vec::with_capacity(merged.len());
        let mut q = merged[0];
        for &m in &merged[1..] {
            let (s, h) = two_sum(q, m);
            if h != 0.0 {
                out.push(h);
            }
            q = s;
        }
        if q != 0.0 || out.is_empty() {
            out.push(q);
        }
        out.retain(|x| *x != 0.0);
        Expansion(out)
    }

    pub fn neg(&self) -> Expansion {
        Expansion(self.0.iter().map(|x| -x).collect())
    }

    pub fn sub(&self, o: &Expansion) -> Expansion {
        self.add(&o.neg())
    }

    /// The expansion times a double (scale expansion with zero elimination).
    pub fn scale(&self, b: f64) -> Expansion {
        if self.0.is_empty() || b == 0.0 {
            return Expansion::zero();
        }
        let mut out = Vec::with_capacity(self.0.len() * 2);
        let (mut q, h) = two_product(self.0[0], b);
        if h != 0.0 {
            out.push(h);
        }
        for &e in &self.0[1..] {
            let (p1, p0) = two_product(e, b);
            let (sum, h) = two_sum(q, p0);
            if h != 0.0 {
                out.push(h);
            }
            let (nq, h2) = two_sum(p1, sum);
            if h2 != 0.0 {
                out.push(h2);
            }
            q = nq;
        }
        if q != 0.0 {
            out.push(q);
        }
        Expansion(out)
    }

    /// The exact product of two expansions.
    pub fn mul(&self, o: &Expansion) -> Expansion {
        let mut acc = Expansion::zero();
        for &b in &o.0 {
            acc = acc.add(&self.scale(b));
        }
        acc
    }

    /// The double nearest the exact value (sum from the smallest component up).
    pub fn estimate(&self) -> f64 {
        self.0.iter().sum()
    }

    /// The sign of the exact value: the sign of its largest component.
    pub fn sign(&self) -> f64 {
        match self.0.last() {
            Some(x) if *x > 0.0 => 1.0,
            Some(x) if *x < 0.0 => -1.0,
            _ => 0.0,
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Exact a·d − b·c.
fn det2_exact(a: f64, b: f64, c: f64, d: f64) -> Expansion {
    Expansion::product(a, d).sub(&Expansion::product(b, c))
}

// ---------------------------------------------------------------------------------------------
// orient2d
// ---------------------------------------------------------------------------------------------

/// Twice the signed area of the triangle a, b, c: positive when they turn counter-clockwise.
/// The sign is exact; the magnitude is an approximation.
pub fn orient2d(a: V2, b: V2, c: V2) -> f64 {
    let detleft = (a.x - c.x) * (b.y - c.y);
    let detright = (a.y - c.y) * (b.x - c.x);
    let det = detleft - detright;
    let detsum = if detleft > 0.0 {
        if detright <= 0.0 {
            return det;
        }
        detleft + detright
    } else if detleft < 0.0 {
        if detright >= 0.0 {
            return det;
        }
        -detleft - detright
    } else {
        return det;
    };
    let errbound = CCW_ERR_A * detsum;
    if det >= errbound || -det >= errbound {
        return det;
    }
    orient2d_exact(a, b, c)
}

/// orient2d evaluated with exact arithmetic throughout.
pub fn orient2d_exact(a: V2, b: V2, c: V2) -> f64 {
    // (a−c) × (b−c) = ax·by − ax·cy − cx·by − ay·bx + ay·cx + cy·bx  (the cx·cy terms cancel)
    let t1 = det2_exact(a.x, a.y, b.x, b.y); // ax·by − ay·bx
    let t2 = det2_exact(b.x, b.y, c.x, c.y); // bx·cy − by·cx
    let t3 = det2_exact(c.x, c.y, a.x, a.y); // cx·ay − cy·ax
    let s = t1.add(&t2).add(&t3);
    s.estimate_signed()
}

trait SignedEstimate {
    fn estimate_signed(&self) -> f64;
}

impl SignedEstimate for Expansion {
    /// The estimate, but never with the wrong sign (a tiny value of the right sign instead).
    fn estimate_signed(&self) -> f64 {
        let s = self.sign();
        let e = self.estimate();
        if s == 0.0 {
            0.0
        } else if e * s > 0.0 {
            e
        } else {
            s * f64::MIN_POSITIVE
        }
    }
}

// ---------------------------------------------------------------------------------------------
// orient3d
// ---------------------------------------------------------------------------------------------

/// Six times the signed volume of the tetrahedron a, b, c, d: positive when d lies below the
/// plane through a, b, c, which appear counter-clockwise from above. The sign is exact.
pub fn orient3d(a: V3, b: V3, c: V3, d: V3) -> f64 {
    let (adx, bdx, cdx) = (a.x - d.x, b.x - d.x, c.x - d.x);
    let (ady, bdy, cdy) = (a.y - d.y, b.y - d.y, c.y - d.y);
    let (adz, bdz, cdz) = (a.z - d.z, b.z - d.z, c.z - d.z);
    let bdxcdy = bdx * cdy;
    let cdxbdy = cdx * bdy;
    let cdxady = cdx * ady;
    let adxcdy = adx * cdy;
    let adxbdy = adx * bdy;
    let bdxady = bdx * ady;
    let det = adz * (bdxcdy - cdxbdy) + bdz * (cdxady - adxcdy) + cdz * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * adz.abs() + (cdxady.abs() + adxcdy.abs()) * bdz.abs() + (adxbdy.abs() + bdxady.abs()) * cdz.abs();
    let errbound = O3D_ERR_A * permanent;
    if det > errbound || -det > errbound {
        return det;
    }
    orient3d_exact(a, b, c, d)
}

/// orient3d with exact arithmetic: the 3×3 determinant of a−d, b−d, c−d, each difference
/// itself kept exact.
pub fn orient3d_exact(a: V3, b: V3, c: V3, d: V3) -> f64 {
    let ex = |p: f64, q: f64| Expansion::diff(p, q);
    let (adx, ady, adz) = (ex(a.x, d.x), ex(a.y, d.y), ex(a.z, d.z));
    let (bdx, bdy, bdz) = (ex(b.x, d.x), ex(b.y, d.y), ex(b.z, d.z));
    let (cdx, cdy, cdz) = (ex(c.x, d.x), ex(c.y, d.y), ex(c.z, d.z));
    let m1 = bdx.mul(&cdy).sub(&cdx.mul(&bdy));
    let m2 = cdx.mul(&ady).sub(&adx.mul(&cdy));
    let m3 = adx.mul(&bdy).sub(&bdx.mul(&ady));
    let det = adz.mul(&m1).add(&bdz.mul(&m2)).add(&cdz.mul(&m3));
    det.estimate_signed()
}

// ---------------------------------------------------------------------------------------------
// incircle
// ---------------------------------------------------------------------------------------------

/// Positive when d lies inside the circle through a, b, c (counter-clockwise), negative
/// outside, zero on it. The sign is exact.
pub fn incircle(a: V2, b: V2, c: V2, d: V2) -> f64 {
    let (adx, bdx, cdx) = (a.x - d.x, b.x - d.x, c.x - d.x);
    let (ady, bdy, cdy) = (a.y - d.y, b.y - d.y, c.y - d.y);
    let bdxcdy = bdx * cdy;
    let cdxbdy = cdx * bdy;
    let alift = adx * adx + ady * ady;
    let cdxady = cdx * ady;
    let adxcdy = adx * cdy;
    let blift = bdx * bdx + bdy * bdy;
    let adxbdy = adx * bdy;
    let bdxady = bdx * ady;
    let clift = cdx * cdx + cdy * cdy;
    let det = alift * (bdxcdy - cdxbdy) + blift * (cdxady - adxcdy) + clift * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * alift + (cdxady.abs() + adxcdy.abs()) * blift + (adxbdy.abs() + bdxady.abs()) * clift;
    let errbound = ICC_ERR_A * permanent;
    if det > errbound || -det > errbound {
        return det;
    }
    incircle_exact(a, b, c, d)
}

pub fn incircle_exact(a: V2, b: V2, c: V2, d: V2) -> f64 {
    let ex = |p: f64, q: f64| Expansion::diff(p, q);
    let (adx, ady) = (ex(a.x, d.x), ex(a.y, d.y));
    let (bdx, bdy) = (ex(b.x, d.x), ex(b.y, d.y));
    let (cdx, cdy) = (ex(c.x, d.x), ex(c.y, d.y));
    let alift = adx.mul(&adx).add(&ady.mul(&ady));
    let blift = bdx.mul(&bdx).add(&bdy.mul(&bdy));
    let clift = cdx.mul(&cdx).add(&cdy.mul(&cdy));
    let m1 = bdx.mul(&cdy).sub(&cdx.mul(&bdy));
    let m2 = cdx.mul(&ady).sub(&adx.mul(&cdy));
    let m3 = adx.mul(&bdy).sub(&bdx.mul(&ady));
    let det = alift.mul(&m1).add(&blift.mul(&m2)).add(&clift.mul(&m3));
    det.estimate_signed()
}

// ---------------------------------------------------------------------------------------------
// insphere
// ---------------------------------------------------------------------------------------------

/// Positive when e lies inside the sphere through a, b, c, d (with orient3d(a, b, c, d) > 0).
pub fn insphere(a: V3, b: V3, c: V3, d: V3, e: V3) -> f64 {
    let (aex, bex, cex, dex) = (a.x - e.x, b.x - e.x, c.x - e.x, d.x - e.x);
    let (aey, bey, cey, dey) = (a.y - e.y, b.y - e.y, c.y - e.y, d.y - e.y);
    let (aez, bez, cez, dez) = (a.z - e.z, b.z - e.z, c.z - e.z, d.z - e.z);
    let ab = aex * bey - bex * aey;
    let bc = bex * cey - cex * bey;
    let cd = cex * dey - dex * cey;
    let da = dex * aey - aex * dey;
    let ac = aex * cey - cex * aey;
    let bd = bex * dey - dex * bey;
    let abc = aez * bc - bez * ac + cez * ab;
    let bcd = bez * cd - cez * bd + dez * bc;
    let cda = cez * da + dez * ac + aez * cd;
    let dab = dez * ab + aez * bd + bez * da;
    let alift = aex * aex + aey * aey + aez * aez;
    let blift = bex * bex + bey * bey + bez * bez;
    let clift = cex * cex + cey * cey + cez * cez;
    let dlift = dex * dex + dey * dey + dez * dez;
    let det = (dlift * abc - clift * dab) + (blift * cda - alift * bcd);
    let (aexbey, bexaey) = ((aex * bey).abs(), (bex * aey).abs());
    let (bexcey, cexbey) = ((bex * cey).abs(), (cex * bey).abs());
    let (cexdey, dexcey) = ((cex * dey).abs(), (dex * cey).abs());
    let (dexaey, aexdey) = ((dex * aey).abs(), (aex * dey).abs());
    let (aexcey, cexaey) = ((aex * cey).abs(), (cex * aey).abs());
    let (bexdey, dexbey) = ((bex * dey).abs(), (dex * bey).abs());
    let permanent = ((cexdey + dexcey) * bez.abs() + (dexbey + bexdey) * cez.abs() + (bexcey + cexbey) * dez.abs()) * alift
        + ((dexaey + aexdey) * cez.abs() + (aexcey + cexaey) * dez.abs() + (cexdey + dexcey) * aez.abs()) * blift
        + ((aexbey + bexaey) * dez.abs() + (bexdey + dexbey) * aez.abs() + (dexaey + aexdey) * bez.abs()) * clift
        + ((bexcey + cexbey) * aez.abs() + (cexaey + aexcey) * bez.abs() + (aexbey + bexaey) * cez.abs()) * dlift;
    let errbound = ISP_ERR_A * permanent;
    if det > errbound || -det > errbound {
        return det;
    }
    insphere_exact(a, b, c, d, e)
}

pub fn insphere_exact(a: V3, b: V3, c: V3, d: V3, e: V3) -> f64 {
    let ex = |p: f64, q: f64| Expansion::diff(p, q);
    let r = |p: V3| [ex(p.x, e.x), ex(p.y, e.y), ex(p.z, e.z)];
    let (pa, pb, pc, pd) = (r(a), r(b), r(c), r(d));
    let lift = |p: &[Expansion; 3]| p[0].mul(&p[0]).add(&p[1].mul(&p[1])).add(&p[2].mul(&p[2]));
    // 3×3 determinant of three rows
    let det3 = |p: &[Expansion; 3], q: &[Expansion; 3], s: &[Expansion; 3]| {
        let m1 = q[0].mul(&s[1]).sub(&s[0].mul(&q[1]));
        let m2 = s[0].mul(&p[1]).sub(&p[0].mul(&s[1]));
        let m3 = p[0].mul(&q[1]).sub(&q[0].mul(&p[1]));
        p[2].mul(&m1).add(&q[2].mul(&m2)).add(&s[2].mul(&m3))
    };
    // expansion of the 4×4 lifted determinant along the lift column
    let bcd = det3(&pb, &pc, &pd);
    let acd = det3(&pa, &pc, &pd);
    let abd = det3(&pa, &pb, &pd);
    let abc = det3(&pa, &pb, &pc);
    let det = lift(&pd).mul(&abc).sub(&lift(&pc).mul(&abd)).add(&lift(&pb).mul(&acd)).sub(&lift(&pa).mul(&bcd));
    det.estimate_signed()
}

// ---------------------------------------------------------------------------------------------
// Conveniences built on the predicates
// ---------------------------------------------------------------------------------------------

/// The orientation of three points as an ordering: Greater = counter-clockwise.
pub fn orientation2(a: V2, b: V2, c: V2) -> Ordering {
    let o = orient2d(a, b, c);
    if o > 0.0 {
        Ordering::Greater
    } else if o < 0.0 {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

/// Whether p lies on the closed segment ab (exactly).
pub fn on_segment2(p: V2, a: V2, b: V2) -> bool {
    orient2d(a, b, p) == 0.0 && p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
}

/// Whether the closed segments ab and cd share a point (exactly).
pub fn segments_intersect2(a: V2, b: V2, c: V2, d: V2) -> bool {
    let d1 = orientation2(c, d, a);
    let d2 = orientation2(c, d, b);
    let d3 = orientation2(a, b, c);
    let d4 = orientation2(a, b, d);
    if d1 != d2 && d3 != d4 && d1 != Ordering::Equal && d2 != Ordering::Equal && d3 != Ordering::Equal && d4 != Ordering::Equal {
        return true;
    }
    (d1 == Ordering::Equal && on_segment2(a, c, d))
        || (d2 == Ordering::Equal && on_segment2(b, c, d))
        || (d3 == Ordering::Equal && on_segment2(c, a, b))
        || (d4 == Ordering::Equal && on_segment2(d, a, b))
}

/// Whether the open segments ab and cd cross at a single interior point of both.
pub fn segments_cross_properly2(a: V2, b: V2, c: V2, d: V2) -> bool {
    let d1 = orient2d(c, d, a);
    let d2 = orient2d(c, d, b);
    let d3 = orient2d(a, b, c);
    let d4 = orient2d(a, b, d);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Where p lies relative to triangle abc (any orientation): 1 inside, 0 on its boundary,
/// −1 outside.
pub fn point_in_triangle2(p: V2, a: V2, b: V2, c: V2) -> i32 {
    let s = orient2d(a, b, c).signum();
    if s == 0.0 {
        return if on_segment2(p, a, b) || on_segment2(p, b, c) || on_segment2(p, c, a) { 0 } else { -1 };
    }
    let o1 = orient2d(a, b, p) * s;
    let o2 = orient2d(b, c, p) * s;
    let o3 = orient2d(c, a, p) * s;
    if o1 < 0.0 || o2 < 0.0 || o3 < 0.0 {
        -1
    } else if o1 == 0.0 || o2 == 0.0 || o3 == 0.0 {
        0
    } else {
        1
    }
}

/// Whether four points lie in one plane (exactly).
pub fn coplanar(a: V3, b: V3, c: V3, d: V3) -> bool {
    orient3d(a, b, c, d) == 0.0
}

/// Whether three points lie on one line (exactly), tested in each coordinate projection.
pub fn collinear3(a: V3, b: V3, c: V3) -> bool {
    let xy = |p: V3| V2::new(p.x, p.y);
    let yz = |p: V3| V2::new(p.y, p.z);
    let zx = |p: V3| V2::new(p.z, p.x);
    orient2d(xy(a), xy(b), xy(c)) == 0.0 && orient2d(yz(a), yz(b), yz(c)) == 0.0 && orient2d(zx(a), zx(b), zx(c)) == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_free_transforms_are_exact() {
        let (s, e) = two_sum(1.0, 1e-20);
        assert_eq!(s, 1.0);
        assert_eq!(e, 1e-20);
        let (p, e) = two_product(1.0 + f64::EPSILON, 1.0 + f64::EPSILON);
        // (1+ε)² = 1 + 2ε + ε²: the ε² part is the error term
        assert_eq!(p, 1.0 + 2.0 * f64::EPSILON);
        assert_eq!(e, f64::EPSILON * f64::EPSILON);
    }

    #[test]
    fn expansions_add_and_multiply_exactly() {
        let a = Expansion::from_f64(1e20).add(&Expansion::from_f64(1.0));
        let b = a.sub(&Expansion::from_f64(1e20));
        assert_eq!(b.estimate(), 1.0);
        let c = Expansion::from_f64(3.0).mul(&Expansion::from_f64(7.0));
        assert_eq!(c.estimate(), 21.0);
        let d = a.mul(&a).sub(&Expansion::from_f64(1e40));
        // (1e20 + 1)² − 1e40 = 2e20 + 1 (1e40 itself is not exactly representable, so compare
        // against the exact square of the double 1e20 instead)
        let sq = Expansion::product(1e20, 1e20);
        let exact = a.mul(&a).sub(&sq);
        assert_eq!(exact.estimate(), 2e20 + 1.0);
        assert!(d.sign() != 0.0);
    }

    #[test]
    fn orient2d_signs() {
        let a = V2::new(0.0, 0.0);
        let b = V2::new(1.0, 0.0);
        assert!(orient2d(a, b, V2::new(0.0, 1.0)) > 0.0);
        assert!(orient2d(a, b, V2::new(0.0, -1.0)) < 0.0);
        assert_eq!(orient2d(a, b, V2::new(2.0, 0.0)), 0.0);
    }

    #[test]
    fn orient2d_is_exact_near_degeneracy() {
        // the classic test: points on y = x nudged by single ulps; naive evaluation gets
        // inconsistent signs, the exact predicate must agree with exact rational arithmetic
        let a = V2::new(12.0, 12.0);
        let b = V2::new(24.0, 24.0);
        for i in 0..64 {
            for j in 0..64 {
                let x = 0.5 + i as f64 * f64::EPSILON;
                let y = 0.5 + j as f64 * f64::EPSILON;
                let o = orient2d(V2::new(x, y), a, b);
                // the line through a and b is y = x exactly; (p, a, b) is a cyclic turn of
                // (a, b, p), so orient(p, a, b) > 0 ⇔ p lies left of a→b ⇔ y > x
                let want = if y > x {
                    1.0
                } else if y < x {
                    -1.0
                } else {
                    0.0
                };
                assert_eq!(o.signum() * (o != 0.0) as i32 as f64, want, "{} {}", i, j);
            }
        }
    }

    #[test]
    fn orient3d_signs_and_degeneracy() {
        let a = V3::new(0.0, 0.0, 0.0);
        let b = V3::new(1.0, 0.0, 0.0);
        let c = V3::new(0.0, 1.0, 0.0);
        assert!(orient3d(a, b, c, V3::new(0.0, 0.0, -1.0)) > 0.0);
        assert!(orient3d(a, b, c, V3::new(0.0, 0.0, 1.0)) < 0.0);
        assert_eq!(orient3d(a, b, c, V3::new(0.3, 0.7, 0.0)), 0.0);
        // nearly coplanar points with a perturbation far below the naive error bound
        let d = V3::new(0.1, 0.1, 1e-300);
        assert!(orient3d(a, b, c, d) < 0.0);
        // coplanar but tilted plane with awkward coordinates
        let p = |x: f64, y: f64| V3::new(x, y, 0.1 * x + 0.3 * y);
        let (a, b, c) = (p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0));
        assert_eq!(orient3d_exact(a, b, c, a), 0.0);
    }

    #[test]
    fn incircle_signs() {
        let a = V2::new(1.0, 0.0);
        let b = V2::new(0.0, 1.0);
        let c = V2::new(-1.0, 0.0);
        assert!(incircle(a, b, c, V2::new(0.0, 0.0)) > 0.0);
        assert!(incircle(a, b, c, V2::new(2.0, 0.0)) < 0.0);
        assert_eq!(incircle(a, b, c, V2::new(0.0, -1.0)), 0.0);
        // cocircular points far from the origin
        let o = V2::new(1e6, 1e6);
        assert_eq!(incircle(o + a, o + b, o + c, o + V2::new(0.0, -1.0)), 0.0);
    }

    #[test]
    fn insphere_signs() {
        let a = V3::new(1.0, 0.0, 0.0);
        let b = V3::new(0.0, 1.0, 0.0);
        let c = V3::new(-1.0, 0.0, 0.0);
        let d = V3::new(0.0, 0.0, 1.0);
        let s = if orient3d(a, b, c, d) > 0.0 { 1.0 } else { -1.0 };
        assert!(insphere(a, b, c, d, V3::ZERO) * s > 0.0);
        assert!(insphere(a, b, c, d, V3::new(0.0, 0.0, 3.0)) * s < 0.0);
        assert_eq!(insphere(a, b, c, d, V3::new(0.0, -1.0, 0.0)), 0.0);
        assert_eq!(insphere_exact(a, b, c, d, V3::new(0.0, 0.0, -1.0)), 0.0);
    }

    #[test]
    fn segment_tests() {
        let p = |x: f64, y: f64| V2::new(x, y);
        assert!(segments_intersect2(p(0.0, 0.0), p(2.0, 2.0), p(0.0, 2.0), p(2.0, 0.0)));
        assert!(segments_cross_properly2(p(0.0, 0.0), p(2.0, 2.0), p(0.0, 2.0), p(2.0, 0.0)));
        // touching at an end point: intersecting, not properly crossing
        assert!(segments_intersect2(p(0.0, 0.0), p(1.0, 1.0), p(1.0, 1.0), p(2.0, 0.0)));
        assert!(!segments_cross_properly2(p(0.0, 0.0), p(1.0, 1.0), p(1.0, 1.0), p(2.0, 0.0)));
        assert!(!segments_intersect2(p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0), p(1.0, 1.0)));
        // collinear overlapping
        assert!(segments_intersect2(p(0.0, 0.0), p(2.0, 0.0), p(1.0, 0.0), p(3.0, 0.0)));
        assert_eq!(point_in_triangle2(p(0.2, 0.2), p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0)), 1);
        assert_eq!(point_in_triangle2(p(0.5, 0.0), p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0)), 0);
        assert_eq!(point_in_triangle2(p(1.0, 1.0), p(0.0, 1.0), p(1.0, 0.0), p(0.0, 0.0)), -1);
        assert!(collinear3(V3::ZERO, V3::ONE, V3::splat(3.0)));
        assert!(!collinear3(V3::ZERO, V3::ONE, V3::new(3.0, 3.0, 3.0000001)));
        assert!(coplanar(V3::ZERO, V3::X, V3::Y, V3::new(5.0, -3.0, 0.0)));
    }
}
