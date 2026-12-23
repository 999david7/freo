//! Numerical integration: Gauss–Legendre rules of any order (nodes found by Newton on the
//! Legendre recurrence and cached), composite and adaptive rules, adaptive Simpson, and
//! tensor-product rules over rectangles and triangles. Used for exact-surface areas, volumes
//! and moments of B-rep bodies and for curve lengths.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Nodes and weights of the n-point Gauss–Legendre rule on [−1, 1].
#[derive(Clone, Debug)]
pub struct GaussRule {
    pub nodes: Vec<f64>,
    pub weights: Vec<f64>,
}

/// Legendre P_n(x) and its derivative by the three-term recurrence.
fn legendre(n: usize, x: f64) -> (f64, f64) {
    if n == 0 {
        return (1.0, 0.0);
    }
    let (mut p0, mut p1) = (1.0, x);
    for k in 2..=n {
        let k = k as f64;
        let p2 = ((2.0 * k - 1.0) * x * p1 - (k - 1.0) * p0) / k;
        p0 = p1;
        p1 = p2;
    }
    let dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
    (p1, dp)
}

impl GaussRule {
    pub fn new(n: usize) -> GaussRule {
        assert!(n >= 1);
        if n == 1 {
            return GaussRule { nodes: vec![0.0], weights: vec![2.0] };
        }
        let mut nodes = vec![0.0; n];
        let mut weights = vec![0.0; n];
        let m = n.div_ceil(2);
        for i in 0..m {
            // Tricomi's initial guess, then Newton
            let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            for _ in 0..100 {
                let (p, dp) = legendre(n, x);
                let dx = p / dp;
                x -= dx;
                if dx.abs() < 1e-16 {
                    break;
                }
            }
            let (_, dp) = legendre(n, x);
            let w = 2.0 / ((1.0 - x * x) * dp * dp);
            nodes[i] = -x;
            nodes[n - 1 - i] = x;
            weights[i] = w;
            weights[n - 1 - i] = w;
        }
        if n % 2 == 1 {
            nodes[n / 2] = 0.0;
        }
        GaussRule { nodes, weights }
    }

    /// The rule of order n, computed once per process.
    pub fn cached(n: usize) -> GaussRule {
        static CACHE: OnceLock<Mutex<HashMap<usize, GaussRule>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut g = cache.lock().unwrap();
        g.entry(n).or_insert_with(|| GaussRule::new(n)).clone()
    }

    /// ∫ f over [a, b].
    pub fn integrate(&self, f: impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
        let h = 0.5 * (b - a);
        let m = 0.5 * (a + b);
        self.nodes.iter().zip(&self.weights).map(|(x, w)| w * f(m + h * x)).sum::<f64>() * h
    }

    /// The rule's nodes mapped onto [a, b] with their scaled weights.
    pub fn mapped(&self, a: f64, b: f64) -> impl Iterator<Item = (f64, f64)> + '_ {
        let h = 0.5 * (b - a);
        let m = 0.5 * (a + b);
        self.nodes.iter().zip(&self.weights).map(move |(x, w)| (m + h * x, w * h))
    }
}

/// ∫ f over [a, b] with an n-point Gauss rule on each of `pieces` equal sub-intervals.
pub fn gauss_composite(f: impl Fn(f64) -> f64, a: f64, b: f64, n: usize, pieces: usize) -> f64 {
    let g = GaussRule::cached(n);
    let pieces = pieces.max(1);
    let h = (b - a) / pieces as f64;
    (0..pieces).map(|k| g.integrate(&f, a + h * k as f64, a + h * (k + 1) as f64)).sum()
}

/// Adaptive Gauss integration: compares a 7- and a 15-point rule on each interval and splits
/// where they disagree by more than the tolerance (absolute + relative).
pub fn gauss_adaptive(f: impl Fn(f64) -> f64, a: f64, b: f64, tol: f64) -> f64 {
    let lo = GaussRule::cached(7);
    let hi = GaussRule::cached(15);
    let mut total = 0.0;
    let mut stack = vec![(a, b, tol, 0usize)];
    while let Some((x0, x1, t, depth)) = stack.pop() {
        let i_lo = lo.integrate(&f, x0, x1);
        let i_hi = hi.integrate(&f, x0, x1);
        let err = (i_hi - i_lo).abs();
        if err <= t.max(1e-15 * i_hi.abs()) || depth >= 40 || (x1 - x0).abs() < 1e-14 * (1.0 + x0.abs()) {
            total += i_hi;
        } else {
            let m = 0.5 * (x0 + x1);
            stack.push((x0, m, t * 0.5, depth + 1));
            stack.push((m, x1, t * 0.5, depth + 1));
        }
    }
    total
}

/// Adaptive Simpson integration with Richardson correction.
pub fn simpson_adaptive(f: impl Fn(f64) -> f64, a: f64, b: f64, tol: f64) -> f64 {
    fn rec(f: &dyn Fn(f64) -> f64, a: f64, b: f64, fa: f64, fm: f64, fb: f64, whole: f64, tol: f64, depth: usize) -> f64 {
        let m = 0.5 * (a + b);
        let (lm, rm) = (0.5 * (a + m), 0.5 * (m + b));
        let (flm, frm) = (f(lm), f(rm));
        let left = (m - a) / 6.0 * (fa + 4.0 * flm + fm);
        let right = (b - m) / 6.0 * (fm + 4.0 * frm + fb);
        let delta = left + right - whole;
        if depth == 0 || delta.abs() <= 15.0 * tol {
            return left + right + delta / 15.0;
        }
        rec(f, a, m, fa, flm, fm, left, tol / 2.0, depth - 1) + rec(f, m, b, fm, frm, fb, right, tol / 2.0, depth - 1)
    }
    let (fa, fb) = (f(a), f(b));
    let fm = f(0.5 * (a + b));
    let whole = (b - a) / 6.0 * (fa + 4.0 * fm + fb);
    rec(&f, a, b, fa, fm, fb, whole, tol, 48)
}

/// ∫∫ f(u, v) over [u0, u1] × [v0, v1] with an n × n tensor Gauss rule.
pub fn gauss_rect(f: impl Fn(f64, f64) -> f64, u0: f64, u1: f64, v0: f64, v1: f64, n: usize) -> f64 {
    let g = GaussRule::cached(n);
    let mut s = 0.0;
    for (u, wu) in g.mapped(u0, u1) {
        for (v, wv) in g.mapped(v0, v1) {
            s += wu * wv * f(u, v);
        }
    }
    s
}

/// ∫∫ f over the triangle (a, b, c) in the plane, by the collapsed (Duffy) square map with an
/// n × n Gauss rule: exact for polynomials of degree 2n − 2.
pub fn gauss_triangle(f: impl Fn(f64, f64) -> f64, a: [f64; 2], b: [f64; 2], c: [f64; 2], n: usize) -> f64 {
    let g = GaussRule::cached(n);
    let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    let mut s = 0.0;
    for (x, wx) in g.mapped(0.0, 1.0) {
        for (y, wy) in g.mapped(0.0, 1.0) {
            // (x, y) in the unit square → (ξ, η) = (x, (1 − x)·y) in the unit triangle
            let xi = x;
            let eta = (1.0 - x) * y;
            let jac = 1.0 - x;
            let pu = a[0] + (b[0] - a[0]) * xi + (c[0] - a[0]) * eta;
            let pv = a[1] + (b[1] - a[1]) * xi + (c[1] - a[1]) * eta;
            s += wx * wy * jac * f(pu, pv);
        }
    }
    s * det.abs()
}

/// Symmetric quadrature points on the reference triangle (barycentric, weights summing to 1):
/// the classic 7-point rule of Strang and Fix, exact for degree 5.
pub const TRI7: [([f64; 3], f64); 7] = [
    ([1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], 0.225),
    ([0.797_426_985_353_087, 0.101_286_507_323_456, 0.101_286_507_323_456], 0.125_939_180_544_827),
    ([0.101_286_507_323_456, 0.797_426_985_353_087, 0.101_286_507_323_456], 0.125_939_180_544_827),
    ([0.101_286_507_323_456, 0.101_286_507_323_456, 0.797_426_985_353_087], 0.125_939_180_544_827),
    ([0.059_715_871_789_770, 0.470_142_064_105_115, 0.470_142_064_105_115], 0.132_394_152_788_506),
    ([0.470_142_064_105_115, 0.059_715_871_789_770, 0.470_142_064_105_115], 0.132_394_152_788_506),
    ([0.470_142_064_105_115, 0.470_142_064_105_115, 0.059_715_871_789_770], 0.132_394_152_788_506),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn gauss_rules_are_exact_for_polynomials() {
        for n in 1..=20 {
            let g = GaussRule::new(n);
            assert!((g.weights.iter().sum::<f64>() - 2.0).abs() < 1e-13, "n={}", n);
            // exact up to degree 2n − 1
            for deg in 0..2 * n {
                let got = g.integrate(|x| x.powi(deg as i32), -1.0, 1.0);
                let want = if deg % 2 == 1 { 0.0 } else { 2.0 / (deg as f64 + 1.0) };
                assert!((got - want).abs() < 1e-12, "n={} deg={} {} {}", n, deg, got, want);
            }
        }
        let g5 = GaussRule::new(5);
        assert!((g5.nodes[4] - 0.906_179_845_938_664).abs() < 1e-14);
        assert!((g5.weights[2] - 0.568_888_888_888_889).abs() < 1e-14);
    }

    #[test]
    fn adaptive_rules() {
        let exact = 2.0;
        assert!((gauss_adaptive(|x| x.sin(), 0.0, PI, 1e-12) - exact).abs() < 1e-12);
        assert!((simpson_adaptive(|x| x.sin(), 0.0, PI, 1e-12) - exact).abs() < 1e-10);
        // a peaked integrand
        let f = |x: f64| 1.0 / (1e-4 + x * x);
        let want = 2.0 * (1.0 / 1e-2) * (1.0 / 1e-2f64).atan();
        let got = gauss_adaptive(f, -1.0, 1.0, 1e-9);
        assert!((got - want).abs() < 1e-7 * want, "{} {}", got, want);
        assert!((gauss_composite(|x| x.exp(), 0.0, 1.0, 4, 3) - (1f64.exp() - 1.0)).abs() < 1e-12);
    }

    #[test]
    fn two_dimensional_rules() {
        let r = gauss_rect(|u, v| u * u * v, 0.0, 2.0, 1.0, 3.0, 3);
        assert!((r - 8.0 / 3.0 * 4.0).abs() < 1e-12);
        // area of a triangle and ∫ x over it
        let a = gauss_triangle(|_, _| 1.0, [0.0, 0.0], [2.0, 0.0], [0.0, 3.0], 3);
        assert!((a - 3.0).abs() < 1e-12);
        let mx = gauss_triangle(|x, _| x, [0.0, 0.0], [2.0, 0.0], [0.0, 3.0], 3);
        assert!((mx - 3.0 * 2.0 / 3.0).abs() < 1e-12);
        let w: f64 = TRI7.iter().map(|q| q.1).sum();
        assert!((w - 1.0).abs() < 1e-12);
        // degree-4 monomial over the reference triangle: ∫ ξ⁴ = 4!·1!·... = 1/30
        let s: f64 = TRI7.iter().map(|(b, w)| w * b[1].powi(4)).sum::<f64>() * 0.5;
        assert!((s - 1.0 / 30.0).abs() < 1e-12);
    }
}
