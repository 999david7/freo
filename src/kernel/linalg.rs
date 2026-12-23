//! Dense linear algebra for the kernel's small systems: fitting, projection, Newton steps on
//! curves and surfaces, inertia tensors and least-squares approximation.
//!
//! `Matrix` is a row-major m × n matrix of doubles with LU (partial pivoting), Cholesky,
//! Householder QR, one-sided Jacobi SVD and the symmetric Jacobi eigen-solver, plus least
//! squares and pseudo-inverse on top of them. Sizes are small (up to a few hundred), so the
//! algorithms favour accuracy and simplicity over blocking.

use super::math::V3;
use glam::DMat3;
use std::fmt;
use std::ops::{Add, Index, IndexMut, Mul, Neg, Sub};

#[derive(Clone, PartialEq)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl fmt::Debug for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Matrix {}×{} [", self.rows, self.cols)?;
        for r in 0..self.rows {
            write!(f, "  ")?;
            for c in 0..self.cols {
                write!(f, "{:>12.6} ", self[(r, c)])?;
            }
            writeln!(f)?;
        }
        write!(f, "]")
    }
}

impl Index<(usize, usize)> for Matrix {
    type Output = f64;
    #[inline]
    fn index(&self, (r, c): (usize, usize)) -> &f64 {
        &self.data[r * self.cols + c]
    }
}

impl IndexMut<(usize, usize)> for Matrix {
    #[inline]
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut f64 {
        &mut self.data[r * self.cols + c]
    }
}

impl Matrix {
    pub fn zeros(rows: usize, cols: usize) -> Matrix {
        Matrix { rows, cols, data: vec![0.0; rows * cols] }
    }

    pub fn identity(n: usize) -> Matrix {
        let mut m = Matrix::zeros(n, n);
        for i in 0..n {
            m[(i, i)] = 1.0;
        }
        m
    }

    pub fn from_rows(rows: &[Vec<f64>]) -> Matrix {
        let r = rows.len();
        let c = rows.first().map_or(0, |x| x.len());
        assert!(rows.iter().all(|x| x.len() == c), "ragged rows");
        Matrix { rows: r, cols: c, data: rows.concat() }
    }

    pub fn from_fn(rows: usize, cols: usize, f: impl Fn(usize, usize) -> f64) -> Matrix {
        let mut m = Matrix::zeros(rows, cols);
        for r in 0..rows {
            for c in 0..cols {
                m[(r, c)] = f(r, c);
            }
        }
        m
    }

    pub fn column(v: &[f64]) -> Matrix {
        Matrix { rows: v.len(), cols: 1, data: v.to_vec() }
    }

    pub fn diag(d: &[f64]) -> Matrix {
        let mut m = Matrix::zeros(d.len(), d.len());
        for (i, x) in d.iter().enumerate() {
            m[(i, i)] = *x;
        }
        m
    }

    pub fn from_dmat3(m: &DMat3) -> Matrix {
        Matrix::from_fn(3, 3, |r, c| m.col(c)[r])
    }

    pub fn to_dmat3(&self) -> DMat3 {
        assert!(self.rows == 3 && self.cols == 3);
        DMat3::from_cols(
            V3::new(self[(0, 0)], self[(1, 0)], self[(2, 0)]),
            V3::new(self[(0, 1)], self[(1, 1)], self[(2, 1)]),
            V3::new(self[(0, 2)], self[(1, 2)], self[(2, 2)]),
        )
    }

    pub fn is_square(&self) -> bool {
        self.rows == self.cols
    }

    pub fn row(&self, r: usize) -> &[f64] {
        &self.data[r * self.cols..(r + 1) * self.cols]
    }

    pub fn col(&self, c: usize) -> Vec<f64> {
        (0..self.rows).map(|r| self[(r, c)]).collect()
    }

    pub fn transpose(&self) -> Matrix {
        Matrix::from_fn(self.cols, self.rows, |r, c| self[(c, r)])
    }

    pub fn mul_vec(&self, v: &[f64]) -> Vec<f64> {
        assert_eq!(v.len(), self.cols);
        (0..self.rows).map(|r| self.row(r).iter().zip(v).map(|(a, b)| a * b).sum()).collect()
    }

    /// Aᵀ·v without forming the transpose.
    pub fn tmul_vec(&self, v: &[f64]) -> Vec<f64> {
        assert_eq!(v.len(), self.rows);
        let mut out = vec![0.0; self.cols];
        for r in 0..self.rows {
            let row = self.row(r);
            for c in 0..self.cols {
                out[c] += row[c] * v[r];
            }
        }
        out
    }

    /// AᵀA (the normal matrix), symmetric.
    pub fn gram(&self) -> Matrix {
        let n = self.cols;
        let mut g = Matrix::zeros(n, n);
        for r in 0..self.rows {
            let row = self.row(r);
            for i in 0..n {
                if row[i] == 0.0 {
                    continue;
                }
                for j in i..n {
                    g.data[i * n + j] += row[i] * row[j];
                }
            }
        }
        for i in 0..n {
            for j in 0..i {
                g.data[i * n + j] = g.data[j * n + i];
            }
        }
        g
    }

    pub fn scale(&self, s: f64) -> Matrix {
        Matrix { rows: self.rows, cols: self.cols, data: self.data.iter().map(|x| x * s).collect() }
    }

    pub fn trace(&self) -> f64 {
        (0..self.rows.min(self.cols)).map(|i| self[(i, i)]).sum()
    }

    /// Frobenius norm.
    pub fn norm(&self) -> f64 {
        self.data.iter().map(|x| x * x).sum::<f64>().sqrt()
    }

    /// Largest absolute entry.
    pub fn max_abs(&self) -> f64 {
        self.data.iter().fold(0.0, |m, x| m.max(x.abs()))
    }

    pub fn is_symmetric(&self, tol: f64) -> bool {
        self.is_square() && (0..self.rows).all(|i| (0..i).all(|j| (self[(i, j)] - self[(j, i)]).abs() <= tol))
    }

    pub fn swap_rows(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        for c in 0..self.cols {
            self.data.swap(a * self.cols + c, b * self.cols + c);
        }
    }

    /// LU decomposition with partial pivoting; None for a singular matrix.
    pub fn lu(&self) -> Option<Lu> {
        assert!(self.is_square());
        let n = self.rows;
        let mut a = self.clone();
        let mut perm: Vec<usize> = (0..n).collect();
        let mut sign = 1.0;
        let scale = self.max_abs().max(1e-300);
        for k in 0..n {
            let (mut p, mut best) = (k, a[(k, k)].abs());
            for r in k + 1..n {
                if a[(r, k)].abs() > best {
                    best = a[(r, k)].abs();
                    p = r;
                }
            }
            if best <= 1e-14 * scale {
                return None;
            }
            if p != k {
                a.swap_rows(p, k);
                perm.swap(p, k);
                sign = -sign;
            }
            let d = a[(k, k)];
            for r in k + 1..n {
                let f = a[(r, k)] / d;
                a[(r, k)] = f;
                if f != 0.0 {
                    for c in k + 1..n {
                        let v = a[(k, c)];
                        a[(r, c)] -= f * v;
                    }
                }
            }
        }
        Some(Lu { lu: a, perm, sign })
    }

    pub fn det(&self) -> f64 {
        self.lu().map_or(0.0, |l| l.det())
    }

    pub fn inverse(&self) -> Option<Matrix> {
        let lu = self.lu()?;
        let n = self.rows;
        let mut inv = Matrix::zeros(n, n);
        for c in 0..n {
            let mut e = vec![0.0; n];
            e[c] = 1.0;
            let x = lu.solve(&e);
            for r in 0..n {
                inv[(r, c)] = x[r];
            }
        }
        Some(inv)
    }

    pub fn solve(&self, b: &[f64]) -> Option<Vec<f64>> {
        Some(self.lu()?.solve(b))
    }

    /// Cholesky factor L (A = L·Lᵀ) of a symmetric positive definite matrix.
    pub fn cholesky(&self) -> Option<Matrix> {
        assert!(self.is_square());
        let n = self.rows;
        let mut l = Matrix::zeros(n, n);
        for j in 0..n {
            let mut s = self[(j, j)];
            for k in 0..j {
                s -= l[(j, k)] * l[(j, k)];
            }
            if s <= 0.0 || !s.is_finite() {
                return None;
            }
            let d = s.sqrt();
            l[(j, j)] = d;
            for i in j + 1..n {
                let mut s = self[(i, j)];
                for k in 0..j {
                    s -= l[(i, k)] * l[(j, k)];
                }
                l[(i, j)] = s / d;
            }
        }
        Some(l)
    }

    /// Solves A·x = b for symmetric positive definite A.
    pub fn solve_spd(&self, b: &[f64]) -> Option<Vec<f64>> {
        let l = self.cholesky()?;
        let n = self.rows;
        let mut y = b.to_vec();
        for i in 0..n {
            for k in 0..i {
                y[i] -= l[(i, k)] * y[k];
            }
            y[i] /= l[(i, i)];
        }
        for i in (0..n).rev() {
            for k in i + 1..n {
                y[i] -= l[(k, i)] * y[k];
            }
            y[i] /= l[(i, i)];
        }
        Some(y)
    }

    /// Householder QR of an m × n matrix (m ≥ n).
    pub fn qr(&self) -> Qr {
        let (m, n) = (self.rows, self.cols);
        let mut r = self.clone();
        let mut vs: Vec<Vec<f64>> = Vec::with_capacity(n.min(m));
        for k in 0..n.min(m) {
            let mut v: Vec<f64> = (k..m).map(|i| r[(i, k)]).collect();
            let alpha = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if alpha == 0.0 {
                vs.push(vec![0.0; m - k]);
                continue;
            }
            let s = if v[0] >= 0.0 { -alpha } else { alpha };
            v[0] -= s;
            let vn = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if vn > 0.0 {
                for x in &mut v {
                    *x /= vn;
                }
            }
            for c in k..n {
                let dot: f64 = (k..m).map(|i| v[i - k] * r[(i, c)]).sum();
                for i in k..m {
                    r[(i, c)] -= 2.0 * v[i - k] * dot;
                }
            }
            vs.push(v);
        }
        Qr { r, vs, m, n }
    }

    /// Least-squares solution of A·x ≈ b (A m × n, m ≥ n, full column rank) through QR.
    pub fn least_squares(&self, b: &[f64]) -> Option<Vec<f64>> {
        self.qr().solve(b)
    }

    /// Singular value decomposition A = U·diag(s)·Vᵀ by one-sided Jacobi rotations. U is
    /// m × k, V is n × k with k = min(m, n); singular values are sorted descending.
    pub fn svd(&self) -> Svd {
        let transpose = self.rows < self.cols;
        let a = if transpose { self.transpose() } else { self.clone() };
        let (m, n) = (a.rows, a.cols);
        let mut u = a.clone();
        let mut v = Matrix::identity(n);
        for _sweep in 0..60 {
            let mut off = 0.0;
            for p in 0..n {
                for q in p + 1..n {
                    let (mut alpha, mut beta, mut gamma) = (0.0, 0.0, 0.0);
                    for i in 0..m {
                        let (up, uq) = (u[(i, p)], u[(i, q)]);
                        alpha += up * up;
                        beta += uq * uq;
                        gamma += up * uq;
                    }
                    if gamma == 0.0 {
                        continue;
                    }
                    let conv = gamma.abs() / (alpha * beta).sqrt().max(1e-300);
                    off = f64::max(off, conv);
                    if conv < 1e-15 {
                        continue;
                    }
                    let zeta = (beta - alpha) / (2.0 * gamma);
                    let t = zeta.signum() / (zeta.abs() + (1.0 + zeta * zeta).sqrt());
                    let t = if zeta == 0.0 { 1.0 } else { t };
                    let c = 1.0 / (1.0 + t * t).sqrt();
                    let s = c * t;
                    for i in 0..m {
                        let (up, uq) = (u[(i, p)], u[(i, q)]);
                        u[(i, p)] = c * up - s * uq;
                        u[(i, q)] = s * up + c * uq;
                    }
                    for i in 0..n {
                        let (vp, vq) = (v[(i, p)], v[(i, q)]);
                        v[(i, p)] = c * vp - s * vq;
                        v[(i, q)] = s * vp + c * vq;
                    }
                }
            }
            if off < 1e-15 {
                break;
            }
        }
        let mut s: Vec<f64> = (0..n).map(|c| (0..m).map(|i| u[(i, c)] * u[(i, c)]).sum::<f64>().sqrt()).collect();
        for c in 0..n {
            if s[c] > 1e-300 {
                for i in 0..m {
                    u[(i, c)] /= s[c];
                }
            }
        }
        // sort descending
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| s[b].partial_cmp(&s[a]).unwrap_or(std::cmp::Ordering::Equal));
        let us = Matrix::from_fn(m, n, |r, c| u[(r, order[c])]);
        let vs = Matrix::from_fn(n, n, |r, c| v[(r, order[c])]);
        s = order.iter().map(|&i| s[i]).collect();
        if transpose {
            Svd { u: vs, s, v: us }
        } else {
            Svd { u: us, s, v: vs }
        }
    }

    /// Numerical rank: singular values above tol · the largest one.
    pub fn rank(&self, tol: f64) -> usize {
        let svd = self.svd();
        let top = svd.s.first().copied().unwrap_or(0.0);
        svd.s.iter().filter(|x| **x > tol * top.max(1e-300)).count()
    }

    /// Moore–Penrose pseudo-inverse (singular values below tol · the largest count as zero).
    pub fn pinv(&self, tol: f64) -> Matrix {
        let Svd { u, s, v } = self.svd();
        let top = s.first().copied().unwrap_or(0.0);
        let k = s.len();
        Matrix::from_fn(self.cols, self.rows, |r, c| {
            let mut acc = 0.0;
            for i in 0..k {
                if s[i] > tol * top && s[i] > 0.0 {
                    acc += v[(r, i)] * u[(c, i)] / s[i];
                }
            }
            acc
        })
    }

    /// Eigenvalues (ascending) and eigenvectors (columns) of a symmetric matrix by cyclic
    /// Jacobi rotations.
    pub fn sym_eigen(&self) -> (Vec<f64>, Matrix) {
        assert!(self.is_square());
        let n = self.rows;
        let mut a = self.clone();
        let mut v = Matrix::identity(n);
        for _sweep in 0..100 {
            let off: f64 = (0..n).flat_map(|i| (0..n).filter(move |j| *j != i).map(move |j| (i, j))).map(|(i, j)| a[(i, j)] * a[(i, j)]).sum();
            if off < 1e-30 * a.norm().max(1e-300).powi(2) {
                break;
            }
            for p in 0..n {
                for q in p + 1..n {
                    let apq = a[(p, q)];
                    if apq.abs() < 1e-300 {
                        continue;
                    }
                    let theta = (a[(q, q)] - a[(p, p)]) / (2.0 * apq);
                    let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                    let t = if theta == 0.0 { 1.0 } else { t };
                    let c = 1.0 / (t * t + 1.0).sqrt();
                    let s = t * c;
                    for k in 0..n {
                        let (akp, akq) = (a[(k, p)], a[(k, q)]);
                        a[(k, p)] = c * akp - s * akq;
                        a[(k, q)] = s * akp + c * akq;
                    }
                    for k in 0..n {
                        let (apk, aqk) = (a[(p, k)], a[(q, k)]);
                        a[(p, k)] = c * apk - s * aqk;
                        a[(q, k)] = s * apk + c * aqk;
                    }
                    for k in 0..n {
                        let (vkp, vkq) = (v[(k, p)], v[(k, q)]);
                        v[(k, p)] = c * vkp - s * vkq;
                        v[(k, q)] = s * vkp + c * vkq;
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&i, &j| a[(i, i)].partial_cmp(&a[(j, j)]).unwrap_or(std::cmp::Ordering::Equal));
        let vals = order.iter().map(|&i| a[(i, i)]).collect();
        let vecs = Matrix::from_fn(n, n, |r, c| v[(r, order[c])]);
        (vals, vecs)
    }
}

impl Add for &Matrix {
    type Output = Matrix;
    fn add(self, o: &Matrix) -> Matrix {
        assert!(self.rows == o.rows && self.cols == o.cols);
        Matrix { rows: self.rows, cols: self.cols, data: self.data.iter().zip(&o.data).map(|(a, b)| a + b).collect() }
    }
}

impl Sub for &Matrix {
    type Output = Matrix;
    fn sub(self, o: &Matrix) -> Matrix {
        assert!(self.rows == o.rows && self.cols == o.cols);
        Matrix { rows: self.rows, cols: self.cols, data: self.data.iter().zip(&o.data).map(|(a, b)| a - b).collect() }
    }
}

impl Neg for &Matrix {
    type Output = Matrix;
    fn neg(self) -> Matrix {
        self.scale(-1.0)
    }
}

impl Mul for &Matrix {
    type Output = Matrix;
    fn mul(self, o: &Matrix) -> Matrix {
        assert_eq!(self.cols, o.rows, "dimension mismatch");
        let mut out = Matrix::zeros(self.rows, o.cols);
        for r in 0..self.rows {
            for k in 0..self.cols {
                let a = self[(r, k)];
                if a == 0.0 {
                    continue;
                }
                for c in 0..o.cols {
                    out.data[r * o.cols + c] += a * o.data[k * o.cols + c];
                }
            }
        }
        out
    }
}

/// An LU factorisation P·A = L·U (L unit lower, stored below the diagonal of `lu`).
#[derive(Clone, Debug)]
pub struct Lu {
    pub lu: Matrix,
    pub perm: Vec<usize>,
    pub sign: f64,
}

impl Lu {
    pub fn det(&self) -> f64 {
        (0..self.lu.rows).fold(self.sign, |d, i| d * self.lu[(i, i)])
    }

    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.lu.rows;
        let mut x: Vec<f64> = self.perm.iter().map(|&p| b[p]).collect();
        for i in 0..n {
            for k in 0..i {
                x[i] -= self.lu[(i, k)] * x[k];
            }
        }
        for i in (0..n).rev() {
            for k in i + 1..n {
                x[i] -= self.lu[(i, k)] * x[k];
            }
            x[i] /= self.lu[(i, i)];
        }
        x
    }
}

/// A Householder QR factorisation: R in the upper triangle of `r`, the reflectors in `vs`.
#[derive(Clone, Debug)]
pub struct Qr {
    pub r: Matrix,
    vs: Vec<Vec<f64>>,
    m: usize,
    n: usize,
}

impl Qr {
    /// Qᵀ·b.
    pub fn qt_mul(&self, b: &[f64]) -> Vec<f64> {
        let mut y = b.to_vec();
        for (k, v) in self.vs.iter().enumerate() {
            let dot: f64 = (k..self.m).map(|i| v[i - k] * y[i]).sum();
            for i in k..self.m {
                y[i] -= 2.0 * v[i - k] * dot;
            }
        }
        y
    }

    /// The explicit m × n thin Q.
    pub fn q(&self) -> Matrix {
        let mut q = Matrix::zeros(self.m, self.n);
        for c in 0..self.n {
            let mut e = vec![0.0; self.m];
            e[c] = 1.0;
            // Q·e = H0·H1·…·e
            for (k, v) in self.vs.iter().enumerate().rev() {
                let dot: f64 = (k..self.m).map(|i| v[i - k] * e[i]).sum();
                for i in k..self.m {
                    e[i] -= 2.0 * v[i - k] * dot;
                }
            }
            for r in 0..self.m {
                q[(r, c)] = e[r];
            }
        }
        q
    }

    /// Least-squares solution; None when R is (numerically) singular.
    pub fn solve(&self, b: &[f64]) -> Option<Vec<f64>> {
        let y = self.qt_mul(b);
        let n = self.n;
        let scale = (0..n).map(|i| self.r[(i, i)].abs()).fold(0.0, f64::max).max(1e-300);
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let d = self.r[(i, i)];
            if d.abs() <= 1e-13 * scale {
                return None;
            }
            let mut s = y[i];
            for k in i + 1..n {
                s -= self.r[(i, k)] * x[k];
            }
            x[i] = s / d;
        }
        Some(x)
    }
}

#[derive(Clone, Debug)]
pub struct Svd {
    pub u: Matrix,
    pub s: Vec<f64>,
    pub v: Matrix,
}

impl Svd {
    /// The condition number σmax / σmin (infinite when singular).
    pub fn condition(&self) -> f64 {
        let lo = self.s.last().copied().unwrap_or(0.0);
        let hi = self.s.first().copied().unwrap_or(0.0);
        if lo <= 0.0 {
            f64::INFINITY
        } else {
            hi / lo
        }
    }

    pub fn reconstruct(&self) -> Matrix {
        let k = self.s.len();
        Matrix::from_fn(self.u.rows, self.v.rows, |r, c| (0..k).map(|i| self.u[(r, i)] * self.s[i] * self.v[(c, i)]).sum())
    }
}

// ---------------------------------------------------------------------------------------------
// 3 × 3 helpers on glam matrices
// ---------------------------------------------------------------------------------------------

/// Polar decomposition M = R·S of a 3 × 3 matrix: R the nearest rotation (det +1), S symmetric.
pub fn polar3(m: &DMat3) -> (DMat3, DMat3) {
    let svd = Matrix::from_dmat3(m).svd();
    let mut u = svd.u.to_dmat3();
    let v = svd.v.to_dmat3();
    let mut r = u * v.transpose();
    if r.determinant() < 0.0 {
        // flip the axis of the smallest singular value
        u = DMat3::from_cols(u.x_axis, u.y_axis, -u.z_axis);
        r = u * v.transpose();
    }
    let s = r.transpose() * *m;
    (r, s)
}

/// The rotation best mapping the points `from` onto `to` (Kabsch), with the translation:
/// to ≈ R·from + t. Returns (R, t, rms residual).
pub fn kabsch(from: &[V3], to: &[V3]) -> Option<(DMat3, V3, f64)> {
    if from.len() != to.len() || from.is_empty() {
        return None;
    }
    let n = from.len() as f64;
    let ca = from.iter().fold(V3::ZERO, |s, p| s + *p) / n;
    let cb = to.iter().fold(V3::ZERO, |s, p| s + *p) / n;
    let mut h = Matrix::zeros(3, 3);
    for (a, b) in from.iter().zip(to) {
        let (a, b) = (*a - ca, *b - cb);
        let (aa, bb) = ([a.x, a.y, a.z], [b.x, b.y, b.z]);
        for r in 0..3 {
            for c in 0..3 {
                h[(r, c)] += aa[r] * bb[c];
            }
        }
    }
    let svd = h.svd();
    let u = svd.u.to_dmat3();
    let v = svd.v.to_dmat3();
    let mut r = v * u.transpose();
    if r.determinant() < 0.0 {
        let v2 = DMat3::from_cols(v.x_axis, v.y_axis, -v.z_axis);
        r = v2 * u.transpose();
    }
    let t = cb - r * ca;
    let rms = (from.iter().zip(to).map(|(a, b)| (r * *a + t - *b).length_squared()).sum::<f64>() / n).sqrt();
    Some((r, t, rms))
}

/// Best-fit plane through points (centroid, unit normal, rms distance): the normal is the
/// direction of least spread.
pub fn fit_plane(pts: &[V3]) -> Option<(V3, V3, f64)> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let c = pts.iter().fold(V3::ZERO, |s, p| s + *p) / n;
    let mut cov = Matrix::zeros(3, 3);
    for p in pts {
        let d = *p - c;
        let dd = [d.x, d.y, d.z];
        for r in 0..3 {
            for k in 0..3 {
                cov[(r, k)] += dd[r] * dd[k];
            }
        }
    }
    let (_, vecs) = cov.sym_eigen();
    let nrm = V3::new(vecs[(0, 0)], vecs[(1, 0)], vecs[(2, 0)]).normalize_or_zero();
    if nrm == V3::ZERO {
        return None;
    }
    let rms = (pts.iter().map(|p| (*p - c).dot(nrm).powi(2)).sum::<f64>() / n).sqrt();
    Some((c, nrm, rms))
}

/// Best-fit sphere through points (algebraic fit, then a few Gauss–Newton steps on the
/// geometric distance): (centre, radius, rms).
pub fn fit_sphere(pts: &[V3]) -> Option<(V3, f64, f64)> {
    if pts.len() < 4 {
        return None;
    }
    // |p|² = 2 c·p + (r² − |c|²)  →  linear in (cx, cy, cz, k)
    let a = Matrix::from_fn(pts.len(), 4, |r, c| if c < 3 { 2.0 * pts[r][c] } else { 1.0 });
    let b: Vec<f64> = pts.iter().map(|p| p.length_squared()).collect();
    let x = a.least_squares(&b)?;
    let mut c = V3::new(x[0], x[1], x[2]);
    let mut r = (x[3] + c.length_squared()).max(0.0).sqrt();
    for _ in 0..20 {
        // residual d_i = |p_i − c| − r, jacobian [−(p−c)/|p−c|, −1]
        let j = Matrix::from_fn(pts.len(), 4, |i, k| {
            let d = pts[i] - c;
            let l = d.length().max(1e-300);
            if k < 3 {
                -d[k] / l
            } else {
                -1.0
            }
        });
        let res: Vec<f64> = pts.iter().map(|p| -((*p - c).length() - r)).collect();
        let Some(dx) = j.least_squares(&res) else { break };
        c += V3::new(dx[0], dx[1], dx[2]);
        r += dx[3];
        if dx.iter().map(|x| x.abs()).fold(0.0, f64::max) < 1e-14 * (1.0 + r) {
            break;
        }
    }
    let rms = (pts.iter().map(|p| ((*p - c).length() - r).powi(2)).sum::<f64>() / pts.len() as f64).sqrt();
    Some((c, r.abs(), rms))
}

/// Best-fit circle in 2D (Kåsa fit refined by Gauss–Newton): (centre, radius, rms).
pub fn fit_circle2(pts: &[glam::DVec2]) -> Option<(glam::DVec2, f64, f64)> {
    use glam::DVec2;
    if pts.len() < 3 {
        return None;
    }
    let a = Matrix::from_fn(pts.len(), 3, |r, c| if c < 2 { 2.0 * pts[r][c] } else { 1.0 });
    let b: Vec<f64> = pts.iter().map(|p| p.length_squared()).collect();
    let x = a.least_squares(&b)?;
    let mut c = DVec2::new(x[0], x[1]);
    let mut r = (x[2] + c.length_squared()).max(0.0).sqrt();
    for _ in 0..20 {
        let j = Matrix::from_fn(pts.len(), 3, |i, k| {
            let d = pts[i] - c;
            let l = d.length().max(1e-300);
            if k < 2 {
                -d[k] / l
            } else {
                -1.0
            }
        });
        let res: Vec<f64> = pts.iter().map(|p| -((*p - c).length() - r)).collect();
        let Some(dx) = j.least_squares(&res) else { break };
        c += DVec2::new(dx[0], dx[1]);
        r += dx[2];
        if dx.iter().map(|x| x.abs()).fold(0.0, f64::max) < 1e-14 * (1.0 + r) {
            break;
        }
    }
    let rms = (pts.iter().map(|p| ((*p - c).length() - r).powi(2)).sum::<f64>() / pts.len() as f64).sqrt();
    Some((c, r.abs(), rms))
}

/// Best-fit line through points (centroid, unit direction, rms distance).
pub fn fit_line(pts: &[V3]) -> Option<(V3, V3, f64)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let c = pts.iter().fold(V3::ZERO, |s, p| s + *p) / n;
    let mut cov = Matrix::zeros(3, 3);
    for p in pts {
        let d = *p - c;
        let dd = [d.x, d.y, d.z];
        for r in 0..3 {
            for k in 0..3 {
                cov[(r, k)] += dd[r] * dd[k];
            }
        }
    }
    let (_, vecs) = cov.sym_eigen();
    let dir = V3::new(vecs[(0, 2)], vecs[(1, 2)], vecs[(2, 2)]).normalize_or_zero();
    if dir == V3::ZERO {
        return None;
    }
    let rms = (pts.iter().map(|p| (*p - c).cross(dir).length_squared()).sum::<f64>() / n).sqrt();
    Some((c, dir, rms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    fn approx(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
    }

    fn sample() -> Matrix {
        Matrix::from_rows(&[vec![4.0, -2.0, 1.0], vec![-2.0, 4.0, -2.0], vec![1.0, -2.0, 4.0]])
    }

    #[test]
    fn lu_solves_and_inverts() {
        let a = Matrix::from_rows(&[vec![0.0, 2.0, 1.0], vec![1.0, 1.0, 0.0], vec![3.0, 0.0, 1.0]]);
        let x = a.solve(&[3.0, 2.0, 4.0]).unwrap();
        let back = a.mul_vec(&x);
        for (p, q) in back.iter().zip([3.0, 2.0, 4.0]) {
            assert!(approx(*p, q, 1e-12));
        }
        let inv = a.inverse().unwrap();
        let id = &a * &inv;
        assert!((&id - &Matrix::identity(3)).max_abs() < 1e-12);
        assert!(approx(a.det(), -5.0, 1e-12));
        let sing = Matrix::from_rows(&[vec![1.0, 2.0], vec![2.0, 4.0]]);
        assert!(sing.lu().is_none());
        assert_eq!(sing.det(), 0.0);
    }

    #[test]
    fn cholesky_matches_lu() {
        let a = sample();
        let l = a.cholesky().unwrap();
        assert!((&(&l * &l.transpose()) - &a).max_abs() < 1e-12);
        let b = [1.0, 2.0, 3.0];
        let x1 = a.solve_spd(&b).unwrap();
        let x2 = a.solve(&b).unwrap();
        for (p, q) in x1.iter().zip(&x2) {
            assert!(approx(*p, *q, 1e-12));
        }
        assert!(Matrix::from_rows(&[vec![1.0, 2.0], vec![2.0, 1.0]]).cholesky().is_none());
    }

    #[test]
    fn qr_least_squares_fits_a_line() {
        // y = 2x + 1 with noise-free samples
        let xs = [0.0, 1.0, 2.0, 3.0, 4.0];
        let a = Matrix::from_fn(5, 2, |r, c| if c == 0 { xs[r] } else { 1.0 });
        let b: Vec<f64> = xs.iter().map(|x| 2.0 * x + 1.0).collect();
        let x = a.least_squares(&b).unwrap();
        assert!(approx(x[0], 2.0, 1e-12) && approx(x[1], 1.0, 1e-12));
        let qr = a.qr();
        let q = qr.q();
        // Q has orthonormal columns
        let qtq = &q.transpose() * &q;
        assert!((&qtq - &Matrix::identity(2)).max_abs() < 1e-12);
    }

    #[test]
    fn svd_reconstructs_and_ranks() {
        let a = Matrix::from_rows(&[vec![3.0, 2.0, 2.0], vec![2.0, 3.0, -2.0]]);
        let svd = a.svd();
        assert!(approx(svd.s[0], 5.0, 1e-12) && approx(svd.s[1], 3.0, 1e-12));
        assert!((&svd.reconstruct() - &a).max_abs() < 1e-12);
        let low = Matrix::from_rows(&[vec![1.0, 2.0, 3.0], vec![2.0, 4.0, 6.0], vec![1.0, 0.0, 1.0]]);
        assert_eq!(low.rank(1e-12), 2);
        let p = low.pinv(1e-12);
        // A·A⁺·A = A
        let back = &(&low * &p) * &low;
        assert!((&back - &low).max_abs() < 1e-10);
    }

    #[test]
    fn symmetric_eigen() {
        let a = sample();
        let (vals, vecs) = a.sym_eigen();
        assert!(vals.windows(2).all(|w| w[0] <= w[1]));
        for k in 0..3 {
            let v = vecs.col(k);
            let av = a.mul_vec(&v);
            for i in 0..3 {
                assert!(approx(av[i], vals[k] * v[i], 1e-10));
            }
        }
        assert!(approx(vals.iter().sum::<f64>(), a.trace(), 1e-12));
    }

    #[test]
    fn polar_and_kabsch() {
        let r = DMat3::from_axis_angle(V3::new(1.0, 2.0, 3.0).normalize(), 0.7);
        let s = DMat3::from_cols(V3::new(2.0, 0.1, 0.0), V3::new(0.1, 1.5, 0.2), V3::new(0.0, 0.2, 1.0));
        let (r2, s2) = polar3(&(r * s));
        assert!((r2 - r).to_cols_array().iter().all(|x| x.abs() < 1e-9));
        assert!((s2 - s).to_cols_array().iter().all(|x| x.abs() < 1e-9));
        let pts = [V3::ZERO, V3::X, V3::Y, V3::Z, V3::new(1.0, 2.0, 3.0)];
        let t = V3::new(5.0, -1.0, 2.0);
        let moved: Vec<V3> = pts.iter().map(|p| r * *p + t).collect();
        let (rr, tt, rms) = kabsch(&pts, &moved).unwrap();
        assert!(rms < 1e-10);
        assert!((tt - t).length() < 1e-9);
        assert!((rr - r).to_cols_array().iter().all(|x| x.abs() < 1e-9));
    }

    #[test]
    fn fits() {
        let pts: Vec<V3> = (0..20).map(|i| {
            let a = i as f64 * 0.7;
            let b = i as f64 * 0.31;
            V3::new(1.0, 2.0, 3.0) + V3::new(a.cos() * b.cos(), a.sin() * b.cos(), b.sin()) * 4.0
        }).collect();
        let (c, r, rms) = fit_sphere(&pts).unwrap();
        assert!((c - V3::new(1.0, 2.0, 3.0)).length() < 1e-9 && approx(r, 4.0, 1e-10) && rms < 1e-9);
        let plane: Vec<V3> = (0..10).map(|i| V3::new(i as f64, (i * i % 7) as f64, 2.0)).collect();
        let (_, n, rms) = fit_plane(&plane).unwrap();
        assert!(n.z.abs() > 1.0 - 1e-12 && rms < 1e-12);
        let line: Vec<V3> = (0..10).map(|i| V3::new(1.0, 1.0, 1.0) * i as f64).collect();
        let (_, d, rms) = fit_line(&line).unwrap();
        assert!(d.dot(V3::ONE.normalize()).abs() > 1.0 - 1e-12 && rms < 1e-9);
        let circ: Vec<DVec2> = (0..8).map(|i| DVec2::new(3.0, -1.0) + DVec2::from_angle(i as f64 * 0.4) * 2.5).collect();
        let (c, r, _) = fit_circle2(&circ).unwrap();
        assert!((c - DVec2::new(3.0, -1.0)).length() < 1e-9 && approx(r, 2.5, 1e-10));
    }
}
