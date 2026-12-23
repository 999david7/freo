//! Root finding: closed-form and numerically stable solvers for quadratics, cubics and quartics
//! (the intersections of lines with quadrics and tori), real polynomials with Sturm-sequence
//! root isolation, and bracketing / safeguarded Newton methods for smooth functions.

use std::f64::consts::PI;

/// Real roots of a·x² + b·x + c = 0, ascending (a double root once). Falls back to the
/// linear equation when a is zero.
pub fn quadratic(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a == 0.0 {
        return if b == 0.0 { vec![] } else { vec![-c / b] };
    }
    let disc = b * b - 4.0 * a * c;
    let scale = (b * b).max((4.0 * a * c).abs()).max(1e-300);
    if disc < -1e-14 * scale {
        return vec![];
    }
    if disc.abs() <= 1e-14 * scale {
        return vec![-b / (2.0 * a)];
    }
    // avoid cancellation: compute the larger root first, the smaller from Vieta
    let q = -0.5 * (b + b.signum_nonzero() * disc.sqrt());
    let mut r = vec![q / a, if q != 0.0 { c / q } else { -b / a - q / a }];
    r.sort_by(|x, y| x.partial_cmp(y).unwrap());
    r
}

trait SignumNonZero {
    fn signum_nonzero(self) -> f64;
}

impl SignumNonZero for f64 {
    fn signum_nonzero(self) -> f64 {
        if self < 0.0 {
            -1.0
        } else {
            1.0
        }
    }
}

/// Real roots of a·x³ + b·x² + c·x + d = 0, ascending, each refined by Newton steps.
pub fn cubic(a: f64, b: f64, c: f64, d: f64) -> Vec<f64> {
    if a == 0.0 {
        return quadratic(b, c, d);
    }
    let (b, c, d) = (b / a, c / a, d / a);
    // depressed cubic t³ + p t + q with x = t − b/3
    let shift = b / 3.0;
    let p = c - b * b / 3.0;
    let q = 2.0 * b * b * b / 27.0 - b * c / 3.0 + d;
    let mut roots = vec![];
    let scale = 1.0 + p.abs().powf(1.5) + q.abs();
    let disc = (q / 2.0).powi(2) + (p / 3.0).powi(3);
    if p.abs() < 1e-15 * scale && q.abs() < 1e-15 * scale {
        roots.push(-shift);
    } else if disc > 1e-14 * scale * scale {
        // one real root (Cardano)
        let s = disc.sqrt();
        let u = (-q / 2.0 + s).cbrt();
        let v = (-q / 2.0 - s).cbrt();
        roots.push(u + v - shift);
    } else if disc < -1e-14 * scale * scale {
        // three real roots (trigonometric)
        let r = (-p / 3.0).sqrt();
        let phi = (-q / (2.0 * r * r * r)).clamp(-1.0, 1.0).acos();
        for k in 0..3 {
            roots.push(2.0 * r * ((phi + 2.0 * PI * k as f64) / 3.0).cos() - shift);
        }
    } else {
        // a double root and a simple one
        let u = (-q / 2.0).cbrt();
        roots.push(2.0 * u - shift);
        roots.push(-u - shift);
    }
    let f = |x: f64| ((x + b) * x + c) * x + d;
    let df = |x: f64| (3.0 * x + 2.0 * b) * x + c;
    for r in &mut roots {
        *r = polish(*r, f, df);
    }
    dedupe_sorted(roots, 1e-10)
}

/// Real roots of a·x⁴ + b·x³ + c·x² + d·x + e = 0, ascending (Ferrari's method through the
/// resolvent cubic, then Newton polishing on the original polynomial).
pub fn quartic(a: f64, b: f64, c: f64, d: f64, e: f64) -> Vec<f64> {
    if a == 0.0 {
        return cubic(b, c, d, e);
    }
    let (b, c, d, e) = (b / a, c / a, d / a, e / a);
    // depressed quartic y⁴ + p y² + q y + r with x = y − b/4
    let shift = b / 4.0;
    let b2 = b * b;
    let p = c - 3.0 * b2 / 8.0;
    let q = b2 * b / 8.0 - b * c / 2.0 + d;
    let r = -3.0 * b2 * b2 / 256.0 + b2 * c / 16.0 - b * d / 4.0 + e;
    let mut ys: Vec<f64> = vec![];
    let scale = 1.0 + p.abs() + q.abs() + r.abs();
    if q.abs() < 1e-14 * scale {
        // biquadratic: z² + p z + r = 0 with z = y²
        for z in quadratic(1.0, p, r) {
            if z > 1e-14 * scale {
                let s = z.sqrt();
                ys.push(s);
                ys.push(-s);
            } else if z > -1e-12 * scale {
                ys.push(0.0);
            }
        }
    } else {
        // resolvent cubic: m³ + p m² + (p²/4 − r) m − q²/8 = 0, take its largest root (> 0)
        let ms = cubic(1.0, p, p * p / 4.0 - r, -q * q / 8.0);
        let m = ms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if m > 0.0 {
            let s = (2.0 * m).sqrt();
            // y² ± s y + (p/2 + m ∓ q/(2s)) = 0
            ys.extend(quadratic(1.0, s, p / 2.0 + m - q / (2.0 * s)));
            ys.extend(quadratic(1.0, -s, p / 2.0 + m + q / (2.0 * s)));
        }
    }
    let f = |x: f64| (((x + b) * x + c) * x + d) * x + e;
    let df = |x: f64| ((4.0 * x + 3.0 * b) * x + 2.0 * c) * x + d;
    let mut roots: Vec<f64> = ys.into_iter().map(|y| polish(y - shift, f, df)).collect();
    roots.retain(|x| x.is_finite());
    roots.sort_by(|x, y| x.partial_cmp(y).unwrap());
    dedupe_sorted(roots, 1e-9)
}

fn polish(mut x: f64, f: impl Fn(f64) -> f64, df: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..8 {
        let fx = f(x);
        let d = df(x);
        if d == 0.0 || !fx.is_finite() {
            break;
        }
        let nx = x - fx / d;
        if !nx.is_finite() || f(nx).abs() >= fx.abs() {
            break;
        }
        x = nx;
    }
    x
}

fn dedupe_sorted(mut v: Vec<f64>, tol: f64) -> Vec<f64> {
    v.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let mut out: Vec<f64> = vec![];
    for x in v {
        if out.last().is_none_or(|l: &f64| (x - l).abs() > tol * (1.0 + x.abs())) {
            out.push(x);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// General real polynomials
// ---------------------------------------------------------------------------------------------

/// A real polynomial c[0] + c[1]·x + … + c[n]·xⁿ.
#[derive(Clone, Debug, PartialEq)]
pub struct Poly {
    pub c: Vec<f64>,
}

impl Poly {
    pub fn new(mut c: Vec<f64>) -> Poly {
        while c.len() > 1 && *c.last().unwrap() == 0.0 {
            c.pop();
        }
        if c.is_empty() {
            c.push(0.0);
        }
        Poly { c }
    }

    /// The polynomial with the given roots (leading coefficient 1).
    pub fn from_roots(roots: &[f64]) -> Poly {
        let mut p = Poly::new(vec![1.0]);
        for r in roots {
            p = p.mul(&Poly::new(vec![-r, 1.0]));
        }
        p
    }

    pub fn degree(&self) -> usize {
        self.c.len() - 1
    }

    pub fn is_zero(&self) -> bool {
        self.c.iter().all(|x| *x == 0.0)
    }

    pub fn lead(&self) -> f64 {
        *self.c.last().unwrap()
    }

    /// Horner evaluation.
    pub fn eval(&self, x: f64) -> f64 {
        self.c.iter().rev().fold(0.0, |acc, k| acc * x + k)
    }

    /// Value and first derivative together.
    pub fn eval_d(&self, x: f64) -> (f64, f64) {
        let mut p = 0.0;
        let mut d = 0.0;
        for k in self.c.iter().rev() {
            d = d * x + p;
            p = p * x + k;
        }
        (p, d)
    }

    pub fn derivative(&self) -> Poly {
        if self.c.len() <= 1 {
            return Poly::new(vec![0.0]);
        }
        Poly::new(self.c.iter().enumerate().skip(1).map(|(i, k)| k * i as f64).collect())
    }

    pub fn add(&self, o: &Poly) -> Poly {
        let n = self.c.len().max(o.c.len());
        Poly::new((0..n).map(|i| self.c.get(i).unwrap_or(&0.0) + o.c.get(i).unwrap_or(&0.0)).collect())
    }

    pub fn sub(&self, o: &Poly) -> Poly {
        let n = self.c.len().max(o.c.len());
        Poly::new((0..n).map(|i| self.c.get(i).unwrap_or(&0.0) - o.c.get(i).unwrap_or(&0.0)).collect())
    }

    pub fn scale(&self, s: f64) -> Poly {
        Poly::new(self.c.iter().map(|k| k * s).collect())
    }

    pub fn mul(&self, o: &Poly) -> Poly {
        let mut out = vec![0.0; self.c.len() + o.c.len() - 1];
        for (i, a) in self.c.iter().enumerate() {
            for (j, b) in o.c.iter().enumerate() {
                out[i + j] += a * b;
            }
        }
        Poly::new(out)
    }

    /// Quotient and remainder of polynomial division.
    pub fn div_rem(&self, d: &Poly) -> (Poly, Poly) {
        assert!(!d.is_zero(), "division by the zero polynomial");
        let mut r = self.c.clone();
        let dn = d.degree();
        if self.degree() < dn {
            return (Poly::new(vec![0.0]), self.clone());
        }
        let mut q = vec![0.0; self.degree() - dn + 1];
        let lead = d.lead();
        for k in (0..q.len()).rev() {
            let f = r[k + dn] / lead;
            q[k] = f;
            for (j, dc) in d.c.iter().enumerate() {
                r[k + j] -= f * dc;
            }
        }
        r.truncate(dn.max(1));
        (Poly::new(q), Poly::new(r))
    }

    /// Composition self(o(x)).
    pub fn compose(&self, o: &Poly) -> Poly {
        let mut acc = Poly::new(vec![0.0]);
        for k in self.c.iter().rev() {
            acc = acc.mul(o).add(&Poly::new(vec![*k]));
        }
        acc
    }

    /// Cauchy's bound: every real root lies within ±bound.
    pub fn root_bound(&self) -> f64 {
        let lead = self.lead().abs();
        if lead == 0.0 {
            return 0.0;
        }
        1.0 + self.c[..self.degree()].iter().map(|k| k.abs() / lead).fold(0.0, f64::max)
    }

    /// The Sturm sequence p, p', −rem(p, p'), …
    pub fn sturm(&self) -> Vec<Poly> {
        let mut seq = vec![self.clone(), self.derivative()];
        let tol = 1e-12 * self.c.iter().map(|x| x.abs()).fold(0.0, f64::max).max(1e-300);
        loop {
            let n = seq.len();
            if seq[n - 1].degree() == 0 {
                break;
            }
            let (_, r) = seq[n - 2].div_rem(&seq[n - 1]);
            let mut r = r.scale(-1.0);
            // drop noise coefficients
            for k in &mut r.c {
                if k.abs() < tol {
                    *k = 0.0;
                }
            }
            let r = Poly::new(r.c);
            if r.is_zero() {
                break;
            }
            seq.push(r);
        }
        seq
    }

    /// Distinct real roots in [lo, hi], ascending: Sturm isolation, then bisection + Newton.
    pub fn real_roots_in(&self, lo: f64, hi: f64) -> Vec<f64> {
        if self.degree() == 0 {
            return vec![];
        }
        match self.degree() {
            1 => return [-self.c[0] / self.c[1]].into_iter().filter(|x| *x >= lo && *x <= hi).collect(),
            2 => return quadratic(self.c[2], self.c[1], self.c[0]).into_iter().filter(|x| *x >= lo && *x <= hi).collect(),
            _ => {}
        }
        let seq = self.sturm();
        let changes = |x: f64| -> usize {
            let mut last = 0.0;
            let mut n = 0;
            for p in &seq {
                let v = p.eval(x);
                if v != 0.0 {
                    if last != 0.0 && (v > 0.0) != (last > 0.0) {
                        n += 1;
                    }
                    last = v;
                }
            }
            n
        };
        let mut out = vec![];
        let mut stack = vec![(lo, hi, changes(lo), changes(hi), 0)];
        while let Some((a, b, ca, cb, depth)) = stack.pop() {
            let count = ca.saturating_sub(cb);
            if count == 0 {
                continue;
            }
            if count == 1 || depth > 60 || b - a < 1e-14 * (1.0 + a.abs()) {
                if let Some(x) = self.refine_root(a, b) {
                    out.push(x);
                }
                continue;
            }
            let m = 0.5 * (a + b);
            let cm = changes(m);
            stack.push((a, m, ca, cm, depth + 1));
            stack.push((m, b, cm, cb, depth + 1));
        }
        // a root exactly at hi is not counted by the half-open Sturm interval
        if self.eval(hi) == 0.0 {
            out.push(hi);
        }
        dedupe_sorted(out, 1e-12)
    }

    /// All distinct real roots, ascending.
    pub fn real_roots(&self) -> Vec<f64> {
        let b = self.root_bound();
        self.real_roots_in(-b, b)
    }

    /// The root in [a, b] of an interval holding exactly one (by sign change or Newton).
    fn refine_root(&self, a: f64, b: f64) -> Option<f64> {
        let (fa, fb) = (self.eval(a), self.eval(b));
        if fa == 0.0 {
            return Some(a);
        }
        if fa * fb < 0.0 {
            let f = |x: f64| self.eval(x);
            return brent(f, a, b, 1e-15);
        }
        // a double root (no sign change): minimise |p| by Newton on p'
        let d = self.derivative();
        let mut x = 0.5 * (a + b);
        for _ in 0..100 {
            let (v, dv) = d.eval_d(x);
            if dv == 0.0 {
                break;
            }
            let nx = (x - v / dv).clamp(a, b);
            if (nx - x).abs() < 1e-15 * (1.0 + x.abs()) {
                x = nx;
                break;
            }
            x = nx;
        }
        let tol = 1e-8 * self.c.iter().map(|k| k.abs()).fold(0.0, f64::max);
        (self.eval(x).abs() <= tol).then_some(x)
    }
}

// ---------------------------------------------------------------------------------------------
// Scalar functions
// ---------------------------------------------------------------------------------------------

/// Brent's method: a root of f in [a, b] where f(a), f(b) differ in sign.
pub fn brent(f: impl Fn(f64) -> f64, a: f64, b: f64, tol: f64) -> Option<f64> {
    let (mut a, mut b) = (a, b);
    let (mut fa, mut fb) = (f(a), f(b));
    if fa == 0.0 {
        return Some(a);
    }
    if fb == 0.0 {
        return Some(b);
    }
    if fa * fb > 0.0 || !fa.is_finite() || !fb.is_finite() {
        return None;
    }
    if fa.abs() < fb.abs() {
        std::mem::swap(&mut a, &mut b);
        std::mem::swap(&mut fa, &mut fb);
    }
    let (mut c, mut fc) = (a, fa);
    let mut mflag = true;
    let mut d = 0.0;
    for _ in 0..200 {
        let s = if fa != fc && fb != fc {
            a * fb * fc / ((fa - fb) * (fa - fc)) + b * fa * fc / ((fb - fa) * (fb - fc)) + c * fa * fb / ((fc - fa) * (fc - fb))
        } else {
            b - fb * (b - a) / (fb - fa)
        };
        let lo = (3.0 * a + b) / 4.0;
        let between = if lo < b { s > lo && s < b } else { s > b && s < lo };
        let s = if !between
            || (mflag && (s - b).abs() >= (b - c).abs() / 2.0)
            || (!mflag && (s - b).abs() >= (c - d).abs() / 2.0)
            || (mflag && (b - c).abs() < tol)
            || (!mflag && (c - d).abs() < tol)
        {
            mflag = true;
            (a + b) / 2.0
        } else {
            mflag = false;
            s
        };
        let fs = f(s);
        d = c;
        c = b;
        fc = fb;
        if fa * fs < 0.0 {
            b = s;
            fb = fs;
        } else {
            a = s;
            fa = fs;
        }
        if fa.abs() < fb.abs() {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut fa, &mut fb);
        }
        if fb == 0.0 || (b - a).abs() <= tol * (1.0 + b.abs()) {
            return Some(b);
        }
    }
    Some(b)
}

/// Newton's method kept inside [lo, hi], falling back to bisection when a step leaves the
/// bracket or does not shrink |f|. `fdf` returns (f, f').
pub fn newton_bracketed(fdf: impl Fn(f64) -> (f64, f64), lo: f64, hi: f64, x0: f64, tol: f64) -> Option<f64> {
    let (mut a, mut b) = (lo.min(hi), lo.max(hi));
    let (fa, _) = fdf(a);
    let (fb, _) = fdf(b);
    let bracketed = fa * fb <= 0.0;
    let mut x = x0.clamp(a, b);
    for _ in 0..100 {
        let (fx, dfx) = fdf(x);
        if fx == 0.0 {
            return Some(x);
        }
        if bracketed {
            if (fx < 0.0) == (fa < 0.0) {
                a = x;
            } else {
                b = x;
            }
        }
        let mut nx = if dfx != 0.0 { x - fx / dfx } else { f64::NAN };
        if !nx.is_finite() || nx < a || nx > b {
            if !bracketed {
                return None;
            }
            nx = 0.5 * (a + b);
        }
        if (nx - x).abs() <= tol * (1.0 + x.abs()) {
            return Some(nx);
        }
        x = nx;
    }
    let (fx, _) = fdf(x);
    (fx.abs() < tol.sqrt()).then_some(x)
}

/// All roots of f in [a, b] found by sampling n intervals for sign changes and refining each
/// with Brent. Tangential roots without a sign change are found when a sample lands on them.
pub fn roots_sampled(f: impl Fn(f64) -> f64, a: f64, b: f64, n: usize, tol: f64) -> Vec<f64> {
    let n = n.max(1);
    let xs: Vec<f64> = (0..=n).map(|k| a + (b - a) * k as f64 / n as f64).collect();
    let fs: Vec<f64> = xs.iter().map(|x| f(*x)).collect();
    let mut out = vec![];
    for k in 0..n {
        if fs[k] == 0.0 {
            out.push(xs[k]);
        } else if fs[k] * fs[k + 1] < 0.0 {
            if let Some(r) = brent(&f, xs[k], xs[k + 1], tol) {
                out.push(r);
            }
        }
    }
    if fs[n] == 0.0 {
        out.push(xs[n]);
    }
    dedupe_sorted(out, tol.max(1e-14))
}

/// Golden-section search for the minimum of a unimodal f on [a, b].
pub fn golden_min(f: impl Fn(f64) -> f64, a: f64, b: f64, tol: f64) -> (f64, f64) {
    let g = (5f64.sqrt() - 1.0) / 2.0;
    let (mut a, mut b) = (a, b);
    let mut c = b - g * (b - a);
    let mut d = a + g * (b - a);
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..200 {
        if (b - a).abs() <= tol * (1.0 + a.abs() + b.abs()) {
            break;
        }
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - g * (b - a);
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + g * (b - a);
            fd = f(d);
        }
    }
    let x = 0.5 * (a + b);
    (x, f(x))
}

/// Minimum of f over [a, b]: coarse sampling, then golden-section search around the best
/// sample (copes with several local minima).
pub fn global_min(f: impl Fn(f64) -> f64, a: f64, b: f64, samples: usize, tol: f64) -> (f64, f64) {
    let n = samples.max(2);
    let mut best = (a, f(a));
    for k in 1..=n {
        let x = a + (b - a) * k as f64 / n as f64;
        let v = f(x);
        if v < best.1 {
            best = (x, v);
        }
    }
    let h = (b - a) / n as f64;
    let (lo, hi) = ((best.0 - h).max(a), (best.0 + h).min(b));
    let r = golden_min(&f, lo, hi, tol);
    if r.1 < best.1 {
        r
    } else {
        best
    }
}

/// Newton's method for two equations in two unknowns with numeric fallbacks: `f` returns the
/// residual and its Jacobian [[∂f0/∂x, ∂f0/∂y], [∂f1/∂x, ∂f1/∂y]].
pub fn newton2(f: impl Fn(f64, f64) -> ([f64; 2], [[f64; 2]; 2]), x0: f64, y0: f64, tol: f64, iters: usize) -> Option<(f64, f64)> {
    let (mut x, mut y) = (x0, y0);
    for _ in 0..iters {
        let (r, j) = f(x, y);
        if r[0].abs() <= tol && r[1].abs() <= tol {
            return Some((x, y));
        }
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-300 {
            return None;
        }
        let dx = (r[0] * j[1][1] - r[1] * j[0][1]) / det;
        let dy = (j[0][0] * r[1] - j[1][0] * r[0]) / det;
        x -= dx;
        y -= dy;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        if dx.abs() + dy.abs() <= tol * 1e-3 {
            return Some((x, y));
        }
    }
    let (r, _) = f(x, y);
    (r[0].abs() <= tol.sqrt() && r[1].abs() <= tol.sqrt()).then_some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64], tol: f64) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol * (1.0 + y.abs()))
    }

    #[test]
    fn quadratics() {
        assert!(close(&quadratic(1.0, -3.0, 2.0), &[1.0, 2.0], 1e-14));
        assert!(close(&quadratic(1.0, 2.0, 1.0), &[-1.0], 1e-14));
        assert!(quadratic(1.0, 0.0, 1.0).is_empty());
        assert!(close(&quadratic(0.0, 2.0, -4.0), &[2.0], 1e-14));
        // cancellation-prone: roots 1e8 and 1e-8
        let r = quadratic(1.0, -(1e8 + 1e-8), 1.0);
        assert!(close(&r, &[1e-8, 1e8], 1e-12), "{:?}", r);
    }

    #[test]
    fn cubics() {
        assert!(close(&cubic(1.0, -6.0, 11.0, -6.0), &[1.0, 2.0, 3.0], 1e-12));
        assert!(close(&cubic(1.0, 0.0, 0.0, -8.0), &[2.0], 1e-12));
        assert!(close(&cubic(1.0, -4.0, 5.0, -2.0), &[1.0, 2.0], 1e-7)); // (x−1)²(x−2)
        assert!(close(&cubic(2.0, 0.0, 0.0, 0.0), &[0.0], 1e-12));
    }

    #[test]
    fn quartics() {
        // (x−1)(x−2)(x−3)(x−4)
        let p = Poly::from_roots(&[1.0, 2.0, 3.0, 4.0]);
        let r = quartic(p.c[4], p.c[3], p.c[2], p.c[1], p.c[0]);
        assert!(close(&r, &[1.0, 2.0, 3.0, 4.0], 1e-9), "{:?}", r);
        // biquadratic x⁴ − 5x² + 4
        assert!(close(&quartic(1.0, 0.0, -5.0, 0.0, 4.0), &[-2.0, -1.0, 1.0, 2.0], 1e-12));
        // no real roots
        assert!(quartic(1.0, 0.0, 1.0, 0.0, 1.0).is_empty());
        // two real roots: (x² + 1)(x − 3)(x + 0.5)
        let p = Poly::new(vec![1.0, 0.0, 1.0]).mul(&Poly::from_roots(&[3.0, -0.5]));
        let r = quartic(p.c[4], p.c[3], p.c[2], p.c[1], p.c[0]);
        assert!(close(&r, &[-0.5, 3.0], 1e-9), "{:?}", r);
    }

    #[test]
    fn polynomial_algebra() {
        let p = Poly::new(vec![1.0, 2.0, 3.0]); // 3x² + 2x + 1
        assert_eq!(p.eval(2.0), 17.0);
        assert_eq!(p.eval_d(2.0), (17.0, 14.0));
        let (q, r) = p.div_rem(&Poly::new(vec![1.0, 1.0]));
        assert!(q.mul(&Poly::new(vec![1.0, 1.0])).add(&r).sub(&p).c.iter().all(|k| k.abs() < 1e-12));
        let comp = p.compose(&Poly::new(vec![1.0, 1.0])); // p(x + 1)
        assert!((comp.eval(0.5) - p.eval(1.5)).abs() < 1e-12);
    }

    #[test]
    fn sturm_isolates_close_roots() {
        let roots = [-3.0, -1.0, 0.25, 0.2501, 2.0, 5.0];
        let p = Poly::from_roots(&roots);
        let r = p.real_roots();
        assert!(close(&r, &roots, 1e-7), "{:?}", r);
        let r = p.real_roots_in(0.0, 3.0);
        assert!(close(&r, &[0.25, 0.2501, 2.0], 1e-7), "{:?}", r);
        // with a complex pair
        let p = Poly::from_roots(&[1.0, 4.0]).mul(&Poly::new(vec![2.0, 0.0, 1.0]));
        assert!(close(&p.real_roots(), &[1.0, 4.0], 1e-9));
    }

    #[test]
    fn scalar_solvers() {
        let r = brent(|x| x.cos() - x, 0.0, 1.0, 1e-15).unwrap();
        assert!((r - 0.7390851332151607).abs() < 1e-12);
        let r = newton_bracketed(|x| (x * x - 2.0, 2.0 * x), 0.0, 2.0, 1.0, 1e-15).unwrap();
        assert!((r - 2f64.sqrt()).abs() < 1e-14);
        let rs = roots_sampled(|x| x.sin(), 0.5, 10.0, 50, 1e-14);
        assert!(close(&rs, &[PI, 2.0 * PI, 3.0 * PI], 1e-12));
        let (x, v) = golden_min(|x| (x - 1.3).powi(2) + 0.5, -4.0, 4.0, 1e-12);
        assert!((x - 1.3).abs() < 1e-6 && (v - 0.5).abs() < 1e-11);
        let (x, _) = global_min(|x| (3.0 * x).sin() + 0.1 * x, 0.0, 10.0, 100, 1e-12);
        assert!((x - 1.5597).abs() < 1e-3, "{}", x);
        let s = newton2(|x, y| ([x * x + y * y - 4.0, x - y], [[2.0 * x, 2.0 * y], [1.0, -1.0]]), 1.0, 0.5, 1e-14, 50).unwrap();
        assert!((s.0 - 2f64.sqrt()).abs() < 1e-12 && (s.1 - 2f64.sqrt()).abs() < 1e-12);
    }
}
