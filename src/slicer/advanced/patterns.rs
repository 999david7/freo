//! Advanced sparse infill (C01, C02, C04, C05, C07, C10, C11, C12, C13, C14, A08, A12):
//! implicit-surface (TPMS) sections, seeded Voronoi cells, strut lattices, re-entrant
//! auxetic cells, user equations, directional and stress-aligned lines, density fields and
//! modifier volumes. Every generator returns centre lines clipped to the fill region.
//!
//! Density calibration: line patterns are scaled so that line length per area L/A gives the
//! requested extruded fraction d = L·s/A (s = line spacing of a solid fill). For the TPMS the
//! constant L/A of a unit cell is measured once from the generated contours themselves
//! (averaged over the cell height); for Voronoi it is measured on the actual seed set; for
//! lattices the strut cross-sections are filled solid and their area fraction is used.

use super::expr::Expr;
use super::settings::{Advanced, DensityField, InfillExt, Modifier};
use crate::slicer::config::{InfillPattern, Process};
use crate::slicer::infill::{self, Line};
use crate::slicer::poly::{self, Pt, Shapes};
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// Zero set of f over a rectangle by marching squares (grid step `g`), as polylines.
pub fn contour(lo: Pt, hi: Pt, g: f64, f: &dyn Fn(f64, f64) -> f64) -> Vec<Vec<Pt>> {
    let nx = (((hi[0] - lo[0]) / g).ceil() as usize + 2).min(4000);
    let ny = (((hi[1] - lo[1]) / g).ceil() as usize + 2).min(4000);
    let x0 = lo[0] - g;
    let y0 = lo[1] - g;
    let w = nx + 1;
    let mut val = vec![0.0; w * (ny + 1)];
    for j in 0..=ny {
        for i in 0..=nx {
            let v = f(x0 + i as f64 * g, y0 + j as f64 * g);
            val[j * w + i] = if v.is_finite() { v } else { 1.0 };
        }
    }
    let at = |i: usize, j: usize| val[j * w + i];
    let hid = |i: usize, j: usize| 2 * (j * w + i);
    let vid = |i: usize, j: usize| 2 * (j * w + i) + 1;
    let point = |e: usize| -> Pt {
        let cell = e / 2;
        let (i, j) = (cell % w, cell / w);
        let (a, b, pa, pb) = if e.is_multiple_of(2) {
            (at(i, j), at(i + 1, j), [x0 + i as f64 * g, y0 + j as f64 * g], [x0 + (i + 1) as f64 * g, y0 + j as f64 * g])
        } else {
            (at(i, j), at(i, j + 1), [x0 + i as f64 * g, y0 + j as f64 * g], [x0 + i as f64 * g, y0 + (j + 1) as f64 * g])
        };
        let t = if (b - a).abs() > 1e-15 { (a / (a - b)).clamp(0.0, 1.0) } else { 0.5 };
        [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t]
    };
    let mut adj: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    let mut link = |a: usize, b: usize| {
        adj.entry(a).or_default().push(b);
        adj.entry(b).or_default().push(a);
    };
    for j in 0..ny {
        for i in 0..nx {
            let c = [at(i, j) >= 0.0, at(i + 1, j) >= 0.0, at(i + 1, j + 1) >= 0.0, at(i, j + 1) >= 0.0];
            let e = [hid(i, j), vid(i + 1, j), hid(i, j + 1), vid(i, j)];
            let cut: Vec<usize> = (0..4).filter(|&q| c[q] != c[(q + 1) % 4]).collect();
            match cut.len() {
                2 => link(e[cut[0]], e[cut[1]]),
                4 => {
                    let centre = (at(i, j) + at(i + 1, j) + at(i + 1, j + 1) + at(i, j + 1)) >= 0.0;
                    if centre == c[0] {
                        link(e[0], e[1]);
                        link(e[2], e[3]);
                    } else {
                        link(e[3], e[0]);
                        link(e[1], e[2]);
                    }
                }
                _ => {}
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut keys: Vec<usize> = adj.keys().cloned().collect();
    keys.sort_unstable();
    keys.sort_by_key(|k| adj[k].len());
    let mut out = vec![];
    for s in keys {
        if !seen.insert(s) {
            continue;
        }
        let mut line = vec![point(s)];
        let (mut cur, mut prev) = (s, usize::MAX);
        loop {
            match adj[&cur].iter().find(|&&n| n != prev && !seen.contains(&n)).cloned() {
                Some(n) => {
                    seen.insert(n);
                    line.push(point(n));
                    prev = cur;
                    cur = n;
                }
                None => {
                    if adj[&cur].contains(&s) && line.len() > 2 {
                        line.push(line[0]);
                    }
                    break;
                }
            }
        }
        if line.len() >= 2 {
            out.push(line);
        }
    }
    out
}

/// Implicit surfaces with period 1 (x, y, z in cells).
pub fn tpms(kind: InfillExt, x: f64, y: f64, z: f64) -> f64 {
    let (x, y, z) = (x * TAU, y * TAU, z * TAU);
    match kind {
        // Schwarz Primitive: cos x + cos y + cos z
        InfillExt::SchwarzP => x.cos() + y.cos() + z.cos(),
        // Schwarz Diamond
        InfillExt::SchwarzD => {
            let (sx, cx) = x.sin_cos();
            let (sy, cy) = y.sin_cos();
            let (sz, cz) = z.sin_cos();
            sx * sy * sz + sx * cy * cz + cx * sy * cz + cx * cy * sz
        }
        // Neovius: 3(cos x + cos y + cos z) + 4 cos x cos y cos z
        InfillExt::Neovius => 3.0 * (x.cos() + y.cos() + z.cos()) + 4.0 * x.cos() * y.cos() * z.cos(),
        _ => 0.0,
    }
}

/// Line length per area of a TPMS section at period 1, measured from the generated contours
/// over a 4×4-cell patch, averaged over 8 heights in the cell (computed once per surface).
pub fn tpms_la(kind: InfillExt) -> f64 {
    static P: OnceLock<f64> = OnceLock::new();
    static D: OnceLock<f64> = OnceLock::new();
    static N: OnceLock<f64> = OnceLock::new();
    let cell = match kind {
        InfillExt::SchwarzP => &P,
        InfillExt::SchwarzD => &D,
        _ => &N,
    };
    *cell.get_or_init(|| {
        let mut total = 0.0;
        let k = 8;
        for s in 0..k {
            let z = (s as f64 + 0.5) / k as f64;
            let lines = contour([0.0, 0.0], [4.0, 4.0], 1.0 / 48.0, &|x, y| tpms(kind, x, y, z));
            let clipped = poly::clip_lines(&lines, &poly::rect(0.0, 0.0, 4.0, 4.0));
            total += clipped.iter().map(|l| poly::polyline_len(l)).sum::<f64>();
        }
        total / k as f64 / 16.0
    })
}

/// Deterministic hash → [0, 1).
fn hash01(seed: u64, a: i64, b: i64, c: u64) -> f64 {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    for v in [a as u64, b as u64, c] {
        h ^= v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = h.rotate_left(31).wrapping_mul(0x94D0_49BB_1331_11EB);
    }
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Voronoi edges of a jittered grid of seeds (cell `a`, seeded) over a rectangle: each edge
/// once. Exact construction by half-plane clipping of each seed's cell against its
/// neighbours (seeds within two grid cells).
pub fn voronoi_raw(lo: Pt, hi: Pt, a: f64, seed: u64) -> Vec<Vec<Pt>> {
    let i0 = (lo[0] / a).floor() as i64 - 2;
    let i1 = (hi[0] / a).ceil() as i64 + 2;
    let j0 = (lo[1] / a).floor() as i64 - 2;
    let j1 = (hi[1] / a).ceil() as i64 + 2;
    if (i1 - i0) * (j1 - j0) > 400_000 {
        return vec![];
    }
    let site = |i: i64, j: i64| -> Pt { [(i as f64 + 0.15 + 0.7 * hash01(seed, i, j, 1)) * a, (j as f64 + 0.15 + 0.7 * hash01(seed, i, j, 2)) * a] };
    let mut out = vec![];
    for j in j0 + 2..j1 - 1 {
        for i in i0 + 2..i1 - 1 {
            let s = site(i, j);
            // the cell as a polygon with the neighbour that made every edge
            let big = a * 4.0;
            let mut cell: Vec<(Pt, Option<(i64, i64)>)> = vec![([s[0] - big, s[1] - big], None), ([s[0] + big, s[1] - big], None), ([s[0] + big, s[1] + big], None), ([s[0] - big, s[1] + big], None)];
            for dj in -2..=2 {
                for di in -2..=2 {
                    if di == 0 && dj == 0 {
                        continue;
                    }
                    let t = site(i + di, j + dj);
                    let m = [(s[0] + t[0]) / 2.0, (s[1] + t[1]) / 2.0];
                    let n = [t[0] - s[0], t[1] - s[1]];
                    let side = |p: Pt| (p[0] - m[0]) * n[0] + (p[1] - m[1]) * n[1];
                    let mut next = vec![];
                    let k = cell.len();
                    for e in 0..k {
                        let (p, tag) = cell[e];
                        let (q, _) = cell[(e + 1) % k];
                        let (sp, sq) = (side(p), side(q));
                        if sp <= 0.0 {
                            next.push((p, tag));
                        }
                        if (sp <= 0.0) != (sq <= 0.0) {
                            let u = sp / (sp - sq);
                            let x = [p[0] + (q[0] - p[0]) * u, p[1] + (q[1] - p[1]) * u];
                            // entering the clipped side: the new edge runs along the bisector
                            next.push((x, if sp <= 0.0 { Some((i + di, j + dj)) } else { tag }));
                        }
                    }
                    cell = next;
                }
            }
            let k = cell.len();
            for e in 0..k {
                if let Some((ti, tj)) = cell[e].1 {
                    // each shared edge from the lower-indexed side only
                    if (tj, ti) > (j, i) {
                        out.push(vec![cell[e].0, cell[(e + 1) % k].0]);
                    }
                }
            }
        }
    }
    out
}

/// Re-entrant ("bow-tie") honeycomb with cell width `a`: zig-zag rows of alternating phase
/// joined by vertical ribs (negative Poisson ratio in the plane). Re-entrant depth 0.25 a,
/// row pitch 0.6 a, so every rib is at least 0.25 a long.
pub fn auxetic_raw(lo: Pt, hi: Pt, a: f64) -> Vec<Vec<Pt>> {
    let (hw, d, hrow) = (a / 2.0, 0.25 * a, 0.6 * a);
    let k0 = ((lo[0] - a) / hw).floor() as i64;
    let k1 = ((hi[0] + a) / hw).ceil() as i64;
    let j0 = ((lo[1] - a) / hrow).floor() as i64;
    let j1 = ((hi[1] + a) / hrow).ceil() as i64;
    if (k1 - k0) * (j1 - j0) > 2_000_000 {
        return vec![];
    }
    let mut out = vec![];
    for j in j0..=j1 {
        let y = j as f64 * hrow;
        let phase = j.rem_euclid(2);
        let pt = |k: i64| -> Pt { [k as f64 * hw, if k.rem_euclid(2) == phase { y } else { y - d }] };
        out.push((k0..=k1).map(pt).collect::<Vec<_>>());
        // ribs up from this row's low points to the next row's high points
        for k in k0..=k1 {
            if k.rem_euclid(2) != phase {
                let p = pt(k);
                out.push(vec![p, [p[0], (j + 1) as f64 * hrow]]);
            }
        }
    }
    out
}

/// Line length per area of the auxetic pattern for a = 1.
pub fn auxetic_la() -> f64 {
    // per period (width 1, height 0.6): zig-zag 2·√(0.5² + 0.25²) + one rib 0.6 + 0.25
    (2.0 * (0.25f64 + 0.0625).sqrt() + 0.85) / 0.6
}

/// Strut lattice cut at height z: vertical posts at the cell corners and ±45° braces in both
/// vertical cell faces. Returns the strut cross-sections (to be filled solid).
pub fn lattice_sections(lo: Pt, hi: Pt, a: f64, r: f64, z: f64) -> Shapes {
    let i0 = (lo[0] / a).floor() as i64 - 1;
    let i1 = (hi[0] / a).ceil() as i64 + 1;
    let j0 = (lo[1] / a).floor() as i64 - 1;
    let j1 = (hi[1] / a).ceil() as i64 + 1;
    if (i1 - i0) * (j1 - j0) > 200_000 {
        return vec![];
    }
    let ell = |c: Pt, rx: f64, ry: f64| -> poly::Contour { (0..16).map(|k| { let t = TAU * k as f64 / 16.0; [c[0] + rx * t.cos(), c[1] + ry * t.sin()] }).collect() };
    let mut loops = vec![];
    let f = (z / a).rem_euclid(1.0) * a; // height within the cell
    for j in j0..=j1 {
        for i in i0..=i1 {
            let (x, y) = (i as f64 * a, j as f64 * a);
            loops.push(ell([x, y], r, r));
            // braces in the face y = const: from (x, z0) up to (x + a, z0 + a) and back down
            for (xa, dir) in [(x + f, 0), (x + a - f, 0)] {
                let _ = dir;
                loops.push(ell([xa, y], r * std::f64::consts::SQRT_2, r));
            }
            // braces in the face x = const
            for ya in [y + f, y + a - f] {
                loops.push(ell([x, ya], r, r * std::f64::consts::SQRT_2));
            }
        }
    }
    poly::from_loops(&loops)
}

/// A stress field imported from CSV (x, y, z, sx, sy, sz, txy, tyz, tzx; mm and MPa), with
/// nearest-sample lookup on a spatial hash.
#[derive(Clone, Debug, Default)]
pub struct StressField {
    pub pts: Vec<[f64; 3]>,
    /// (sx, sy, txy) of the in-plane stress and the von Mises stress
    pub val: Vec<[f64; 4]>,
    cell: f64,
    hash: std::collections::HashMap<(i64, i64, i64), Vec<u32>>,
    pub max_vm: f64,
}

impl StressField {
    pub fn parse(text: &str) -> Result<StressField, String> {
        let mut f = StressField::default();
        for (n, line) in text.lines().enumerate() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.chars().next().is_some_and(|c| c.is_alphabetic()) {
                continue;
            }
            let v: Vec<f64> = t.split([',', ';', '\t', ' ']).filter(|s| !s.is_empty()).map(|s| s.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("Spannungsfeld Zeile {}: Zahl erwartet", n + 1))?;
            if v.len() < 9 {
                return Err(format!("Spannungsfeld Zeile {}: 9 Werte erwartet (x,y,z,sx,sy,sz,txy,tyz,tzx)", n + 1));
            }
            if v.iter().any(|x| !x.is_finite()) {
                return Err(format!("Spannungsfeld Zeile {}: ungültige Zahl", n + 1));
            }
            let (sx, sy, sz, txy, tyz, tzx) = (v[3], v[4], v[5], v[6], v[7], v[8]);
            let vm = (0.5 * ((sx - sy).powi(2) + (sy - sz).powi(2) + (sz - sx).powi(2)) + 3.0 * (txy * txy + tyz * tyz + tzx * tzx)).sqrt();
            f.pts.push([v[0], v[1], v[2]]);
            f.val.push([sx, sy, txy, vm]);
            f.max_vm = f.max_vm.max(vm);
            if f.pts.len() > 2_000_000 {
                return Err("Spannungsfeld: mehr als 2 Millionen Punkte".into());
            }
        }
        if f.pts.is_empty() {
            return Err("Spannungsfeld: keine Punkte".into());
        }
        // hash cell from the mean spacing
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in &f.pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let vol = (0..3).map(|k| (hi[k] - lo[k]).max(1.0)).product::<f64>();
        f.cell = (vol / f.pts.len() as f64).cbrt().max(0.5) * 2.0;
        for (i, p) in f.pts.iter().enumerate() {
            f.hash.entry(f.key(*p)).or_default().push(i as u32);
        }
        Ok(f)
    }
    fn key(&self, p: [f64; 3]) -> (i64, i64, i64) {
        ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64, (p[2] / self.cell).floor() as i64)
    }
    /// Nearest sample within two hash cells.
    pub fn at(&self, p: [f64; 3]) -> Option<[f64; 4]> {
        let k = self.key(p);
        let mut best: Option<(f64, usize)> = None;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(v) = self.hash.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                        for &i in v {
                            let q = self.pts[i as usize];
                            let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2);
                            if best.is_none_or(|b| d < b.0) {
                                best = Some((d, i as usize));
                            }
                        }
                    }
                }
            }
        }
        best.map(|(_, i)| self.val[i])
    }
    /// Direction (radians) of the larger in-plane principal stress and its anisotropy
    /// |σ1 − σ2| (MPa). None where the field has no sample.
    pub fn principal(&self, p: [f64; 3]) -> Option<(f64, f64)> {
        let v = self.at(p)?;
        let (sx, sy, txy) = (v[0], v[1], v[2]);
        let theta = 0.5 * (2.0 * txy).atan2(sx - sy);
        let r = (((sx - sy) / 2.0).powi(2) + txy * txy).sqrt();
        Some((theta, 2.0 * r))
    }
}

/// Evenly spaced streamlines of the principal stress direction (Jobard & Lefer 1997, "Creating
/// evenly-spaced streamlines of arbitrary density"): seeds on a grid, RK2 tracing in both
/// directions, stopped at the region boundary, next to existing lines (occupancy grid),
/// and at singular points (anisotropy below `eps`). Areas the streamlines leave empty are
/// filled with straight lines (fallback), so coverage never depends on the field.
pub fn stress_lines(field: &StressField, region: &Shapes, z: f64, spacing: f64, fallback_angle: f64) -> Vec<Vec<Pt>> {
    let Some((lo, hi)) = poly::bbox(region) else { return vec![] };
    let occ_cell = spacing * 0.5;
    let nx = ((hi[0] - lo[0]) / occ_cell).ceil() as usize + 1;
    let ny = ((hi[1] - lo[1]) / occ_cell).ceil() as usize + 1;
    if nx * ny > 8_000_000 {
        return vec![];
    }
    let mut occ = vec![false; nx * ny];
    let cell_of = |p: Pt| -> Option<usize> {
        let i = ((p[0] - lo[0]) / occ_cell).floor();
        let j = ((p[1] - lo[1]) / occ_cell).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < nx && (j as usize) < ny).then(|| j as usize * nx + i as usize)
    };
    let eps = field.max_vm * 0.02;
    let step = (spacing * 0.25).max(0.2);
    let free = |occ: &Vec<bool>, p: Pt, own: &[usize]| -> bool {
        let r = 1i64;
        let Some(c) = cell_of(p) else { return false };
        let (ci, cj) = ((c % nx) as i64, (c / nx) as i64);
        for dj in -r..=r {
            for di in -r..=r {
                let (i, j) = (ci + di, cj + dj);
                if i < 0 || j < 0 || i >= nx as i64 || j >= ny as i64 {
                    continue;
                }
                let k = j as usize * nx + i as usize;
                if occ[k] && !own.contains(&k) {
                    return false;
                }
            }
        }
        true
    };
    let dir_at = |p: Pt, prev: Option<Pt>| -> Option<Pt> {
        let (th, aniso) = field.principal([p[0], p[1], z])?;
        if aniso < eps {
            return None; // singular / isotropic: direction undefined
        }
        let mut d = [th.cos(), th.sin()];
        if let Some(pv) = prev {
            if d[0] * pv[0] + d[1] * pv[1] < 0.0 {
                d = [-d[0], -d[1]];
            }
        }
        Some(d)
    };
    let mut lines = vec![];
    let mut sy = lo[1] + spacing * 0.5;
    while sy < hi[1] {
        let mut sx = lo[0] + spacing * 0.5;
        while sx < hi[0] {
            let seed = [sx, sy];
            sx += spacing;
            if !poly::in_shapes(region, seed) || !free(&occ, seed, &[]) || dir_at(seed, None).is_none() {
                continue;
            }
            let mut halves: Vec<Vec<Pt>> = vec![];
            for sign in [1.0, -1.0] {
                let mut pts = vec![seed];
                let mut own: Vec<usize> = cell_of(seed).into_iter().collect();
                let mut d0 = dir_at(seed, None).map(|d| [d[0] * sign, d[1] * sign]);
                for _ in 0..4000 {
                    let p = *pts.last().unwrap();
                    let Some(d) = d0 else { break };
                    let mid = [p[0] + d[0] * step * 0.5, p[1] + d[1] * step * 0.5];
                    let Some(dm) = dir_at(mid, Some(d)) else { break };
                    let q = [p[0] + dm[0] * step, p[1] + dm[1] * step];
                    if !poly::in_shapes(region, q) || !free(&occ, q, &own[own.len().saturating_sub(6)..]) {
                        break;
                    }
                    if let Some(c) = cell_of(q) {
                        if own.last() != Some(&c) {
                            own.push(c);
                        }
                    }
                    pts.push(q);
                    d0 = Some(dm);
                }
                halves.push(pts);
            }
            let mut back = halves.remove(1);
            back.reverse();
            back.pop();
            back.extend(halves.remove(0));
            if poly::polyline_len(&back) >= spacing * 2.0 {
                for p in &back {
                    if let Some(c) = cell_of(*p) {
                        occ[c] = true;
                    }
                }
                lines.push(poly::simplify_polyline(&back, 0.02));
            }
        }
        sy += spacing;
    }
    // fallback where the field left gaps: everything farther than half a spacing from a
    // streamline gets straight lines
    let mut thick: Shapes = vec![];
    for l in &lines {
        for w in l.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = poly::dist(a, b).max(1e-9);
            let n = [-(b[1] - a[1]) / len * spacing * 0.5, (b[0] - a[0]) / len * spacing * 0.5];
            thick.push(vec![vec![[a[0] - n[0], a[1] - n[1]], [b[0] - n[0], b[1] - n[1]], [b[0] + n[0], b[1] + n[1]], [a[0] + n[0], a[1] + n[1]]]]);
        }
    }
    let cover = poly::union_all(&[&thick]);
    let gaps = poly::open(&poly::diff(region, &cover), spacing * 0.5);
    if !gaps.is_empty() {
        lines.extend(infill::parallel(&gaps, fallback_angle, spacing, 0.0));
    }
    lines
}

/// Everything the advanced sparse fill of one layer needs.
pub struct Ctx<'a> {
    pub q: &'a Process,
    pub z: f64,
    pub layer: usize,
    /// line spacing of a solid fill with the sparse width
    pub ls: f64,
    pub solid_ls: f64,
    pub stress: Option<&'a StressField>,
}

/// One part of a layer's sparse fill.
pub struct Part {
    pub lines: Vec<Line>,
    pub solid: bool,
    pub density: f64,
    pub tool: u8,
}

/// The pattern of a region at a density.
pub fn pattern_lines(c: &Ctx, pat: InfillPattern, ext: InfillExt, region: &Shapes, d: f64) -> Vec<Line> {
    let a = &c.q.adv;
    if d <= 1e-4 || region.is_empty() {
        return vec![];
    }
    let d = d.min(1.0);
    let open = |v: Vec<Vec<Pt>>| v.into_iter().filter(|l| l.len() >= 2).map(Line::open).collect::<Vec<_>>();
    let Some((lo, hi)) = poly::bbox(region) else { return vec![] };
    match ext {
        InfillExt::Classic => infill::sparse(pat, region, c.ls, d, c.q.infill_angle, c.z, c.layer),
        InfillExt::SchwarzP | InfillExt::SchwarzD | InfillExt::Neovius => {
            let cell = if a.cell_size > 0.0 { a.cell_size } else { tpms_la(ext) * c.ls / d };
            let g = (cell / 24.0).max(0.05);
            let raw = contour(lo, hi, g, &|x, y| tpms(ext, x / cell, y / cell, c.z / cell));
            let raw: Vec<Vec<Pt>> = raw.into_iter().map(|l| poly::simplify_polyline(&l, 0.03)).collect();
            open(poly::clip_lines(&raw, region))
        }
        InfillExt::Voronoi => {
            // measure L/A of the actual seed set at a = 1 mm-scaled cell, then size the cells
            let a0 = if a.cell_size > 0.0 { a.cell_size } else { 10.0 };
            let mut cell = a0;
            if a.cell_size <= 0.0 {
                let probe = voronoi_raw([0.0, 0.0], [a0 * 8.0, a0 * 8.0], a0, a.voronoi_seed);
                let la = poly::clip_lines(&probe, &poly::rect(0.0, 0.0, a0 * 8.0, a0 * 8.0)).iter().map(|l| poly::polyline_len(l)).sum::<f64>() / (64.0 * a0 * a0);
                // L/A scales with 1/a: want L/A = d / ls
                cell = a0 * la * c.ls / d;
            }
            open(poly::clip_lines(&voronoi_raw(lo, hi, cell, a.voronoi_seed), region))
        }
        InfillExt::Auxetic => {
            let cell = if a.cell_size > 0.0 { a.cell_size } else { auxetic_la() * c.ls / d };
            let cell = cell.max(c.ls * 6.0); // ribs at least 1.5 lines long
            open(poly::clip_lines(&auxetic_raw(lo, hi, cell), region))
        }
        InfillExt::Lattice => {
            let cell = if a.cell_size > 0.0 { a.cell_size } else { (c.ls * 12.0).max(6.0) };
            // area fraction of the sections ≈ (1 + 4√2)·π r² / a² (overlaps at nodes ignored)
            let r = (cell * (d / ((1.0 + 4.0 * std::f64::consts::SQRT_2) * std::f64::consts::PI)).sqrt()).max(c.ls * 0.75);
            let secs = poly::inter(&lattice_sections(lo, hi, cell, r, c.z), region);
            infill::concentric(&secs, c.solid_ls)
        }
        InfillExt::Equation => {
            let Ok(e) = Expr::parse(&a.equation) else { return vec![] };
            let cell = if a.cell_size > 0.0 { a.cell_size } else { 10.0 * c.ls / d.max(0.05) * 0.25 };
            let g = (cell / 24.0).clamp(0.1, 2.0);
            let raw = contour(lo, hi, g, &|x, y| e.eval(&[x, y, c.z, cell]));
            open(poly::clip_lines(&raw.into_iter().map(|l| poly::simplify_polyline(&l, 0.03)).collect::<Vec<_>>(), region))
        }
        InfillExt::Directional => open(infill::parallel(region, a.directional_angle, c.ls / d, 0.0)),
        InfillExt::Stress => match c.stress {
            Some(f) => open(stress_lines(f, region, c.z, c.ls / d, c.q.infill_angle)),
            None => infill::sparse(pat, region, c.ls, d, c.q.infill_angle, c.z, c.layer),
        },
    }
}

/// Density at a point by the density field of the settings.
fn field_density(a: &Advanced, stress: Option<&StressField>, p: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> f64 {
    match a.density_field {
        DensityField::Uniform | DensityField::WallDistance => a.density_max,
        DensityField::Linear => {
            let k = match a.gradient_axis {
                super::settings::Axis::X => 0,
                super::settings::Axis::Y => 1,
                super::settings::Axis::Z => 2,
            };
            let t = ((p[k] - lo[k]) / (hi[k] - lo[k]).max(1e-9)).clamp(0.0, 1.0);
            a.density_min + (a.density_max - a.density_min) * t
        }
        DensityField::Stress => match stress.and_then(|f| f.at(p).map(|v| v[3] / f.max_vm.max(1e-9))) {
            Some(t) => a.density_min + (a.density_max - a.density_min) * t.clamp(0.0, 1.0),
            None => a.density_min,
        },
    }
}

/// The sparse fill of a layer: hybrid bands, density fields and modifiers applied, in that
/// precedence (a later modifier wins over an earlier one).
pub fn sparse_layer(c: &Ctx, region: &Shapes, part_lo: [f64; 3], part_hi: [f64; 3], modifiers: &[Modifier]) -> Vec<Part> {
    let q = c.q;
    let a = &q.adv;
    let mut pat = q.infill_pattern;
    let mut ext = a.infill_ext;
    for b in &a.infill_bands {
        if c.z >= b.z_from && c.z < b.z_to {
            pat = b.pattern;
            ext = b.ext;
        }
    }
    let mut out = vec![];
    // modifier regions, last one first
    let mut claimed: Shapes = vec![];
    let mut mods: Vec<(Shapes, &Modifier)> = vec![];
    for m in modifiers.iter().rev() {
        let Some(sec) = m.section(c.z) else { continue };
        let mine = poly::diff(&poly::inter(region, &sec), &claimed);
        claimed = poly::union(&claimed, &sec);
        if !mine.is_empty() {
            mods.push((mine, m));
        }
    }
    let base = poly::diff(region, &claimed);
    let tool0 = 0u8;
    // base region with the density field
    if !base.is_empty() {
        match a.density_field {
            DensityField::Uniform => out.push(Part { lines: pattern_lines(c, pat, ext, &base, q.infill_density), solid: false, density: q.infill_density, tool: tool0 }),
            DensityField::WallDistance => {
                // bands inward from the walls: dense next to them, sparse in the core
                let n = 5;
                let step = a.gradient_distance.max(c.ls) / n as f64;
                let mut outer = base.clone();
                for k in 0..=n {
                    let inner = if k == n { vec![] } else { poly::offset(&base, -(k as f64 + 1.0) * step) };
                    let band = poly::diff(&outer, &inner);
                    let t = k as f64 / n as f64;
                    let d = a.density_max + (a.density_min - a.density_max) * t;
                    if !band.is_empty() {
                        out.push(Part { lines: pattern_lines(c, pat, ext, &band, d), solid: false, density: d, tool: tool0 });
                    }
                    outer = inner;
                    if outer.is_empty() {
                        break;
                    }
                }
            }
            DensityField::Linear | DensityField::Stress => {
                // quantise the field into levels on a grid and fill each level's area
                let levels = 6usize;
                let Some((blo, bhi)) = poly::bbox(&base) else { return out };
                let g = super::field::Grid::cover(blo, bhi, (c.ls * 2.0).max(1.0), 0.0, 250_000);
                let mut lvl = vec![0usize; g.len()];
                for j in 0..g.ny {
                    for i in 0..g.nx {
                        let p = g.centre(i, j);
                        let d = field_density(a, c.stress, [p[0], p[1], c.z], part_lo, part_hi);
                        let t = ((d - a.density_min) / (a.density_max - a.density_min).abs().max(1e-9)).clamp(0.0, 1.0);
                        lvl[j * g.nx + i] = ((t * (levels - 1) as f64).round() as usize).min(levels - 1);
                    }
                }
                for l in 0..levels {
                    let mask: Vec<bool> = lvl.iter().map(|&v| v == l).collect();
                    if !mask.iter().any(|b| *b) {
                        continue;
                    }
                    let area = poly::inter(&super::field::mask_to_shapes(&g, &mask), &base);
                    let d = a.density_min + (a.density_max - a.density_min) * l as f64 / (levels - 1) as f64;
                    if !area.is_empty() && d > 1e-4 {
                        out.push(Part { lines: pattern_lines(c, pat, ext, &area, d), solid: false, density: d, tool: tool0 });
                    }
                }
            }
        }
    }
    for (reg, m) in mods {
        let tool = m.tool.unwrap_or(0);
        if m.solid {
            let lines = infill::solid(InfillPattern::Rectilinear, &reg, c.solid_ls, q.infill_angle + 90.0 * (c.layer % 2) as f64);
            out.push(Part { lines, solid: true, density: 1.0, tool });
        } else {
            let d = m.infill_density.unwrap_or(q.infill_density);
            let lines = pattern_lines(c, m.infill_pattern.unwrap_or(pat), m.infill_ext.unwrap_or(ext), &reg, d);
            out.push(Part { lines, solid: false, density: d, tool });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn len(v: &[Line]) -> f64 {
        v.iter().map(|l| l.len()).sum()
    }

    fn ctx(q: &Process, z: f64, layer: usize) -> Ctx<'_> {
        Ctx { q, z, layer, ls: 0.45, solid_ls: 0.45, stress: None }
    }

    #[test]
    fn tpms_and_voronoi_hit_the_density() {
        let region = poly::rect(0.0, 0.0, 60.0, 60.0);
        let q = Process::default();
        for ext in [InfillExt::SchwarzP, InfillExt::SchwarzD, InfillExt::Neovius, InfillExt::Voronoi, InfillExt::Auxetic, InfillExt::Directional] {
            for d in [0.15, 0.3] {
                let mut acc = 0.0;
                for k in 0..6 {
                    let c = ctx(&q, 0.4 + k as f64 * 1.37, k);
                    acc += len(&pattern_lines(&c, InfillPattern::Grid, ext, &region, d));
                }
                let got = acc / 6.0 * 0.45 / 3600.0;
                assert!((got - d).abs() / d < 0.12, "{:?} {}: {:.3}", ext, d, got);
            }
        }
    }

    #[test]
    fn voronoi_is_reproducible_and_seeded() {
        let a = voronoi_raw([0.0, 0.0], [30.0, 30.0], 5.0, 7);
        let b = voronoi_raw([0.0, 0.0], [30.0, 30.0], 5.0, 7);
        let c = voronoi_raw([0.0, 0.0], [30.0, 30.0], 5.0, 8);
        assert_eq!(a, b);
        assert_ne!(a, c);
        // every edge once: no duplicated segment
        let mut keys: Vec<[i64; 4]> = a.iter().map(|l| {
            let (p, q) = (l[0], l[1]);
            let k = |v: f64| (v * 1e6).round() as i64;
            let (p, q) = if (k(p[0]), k(p[1])) < (k(q[0]), k(q[1])) { (p, q) } else { (q, p) };
            [k(p[0]), k(p[1]), k(q[0]), k(q[1])]
        }).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }

    #[test]
    fn modifiers_override_with_precedence() {
        let q = Process { infill_density: 0.1, ..Default::default() };
        let region = poly::rect(0.0, 0.0, 40.0, 20.0);
        let m1 = Modifier { center: [10.0, 10.0, 1.0], size: [10.0, 10.0, 5.0], infill_density: Some(0.5), ..Default::default() };
        let m2 = Modifier { center: [15.0, 10.0, 1.0], size: [5.0, 10.0, 5.0], infill_density: None, solid: true, tool: Some(1), ..Default::default() };
        let c = ctx(&q, 1.0, 0);
        let parts = sparse_layer(&c, &region, [0.0; 3], [40.0, 20.0, 10.0], &[m1, m2]);
        assert_eq!(parts.len(), 3);
        // the later solid modifier owns its area, the first keeps the rest of its box
        assert!(parts.iter().any(|p| p.solid && p.tool == 1));
        assert!(parts.iter().any(|p| !p.solid && (p.density - 0.5).abs() < 1e-9));
    }

    #[test]
    fn stress_lines_follow_the_field_and_fall_back() {
        // uniaxial stress along x in the left half, nothing (isotropic zero) on the right
        let mut csv = String::new();
        for i in 0..21 {
            for j in 0..11 {
                let (x, y) = (i as f64 * 2.0, j as f64 * 2.0);
                let sx = if x < 20.0 { 10.0 } else { 0.0 };
                csv.push_str(&format!("{},{},1,{},0,0,0,0,0\n", x, y, sx));
            }
        }
        let f = StressField::parse(&csv).unwrap();
        let region = poly::rect(0.0, 0.0, 40.0, 20.0);
        let lines = stress_lines(&f, &region, 1.0, 2.0, 90.0);
        // left half: the streamlines run along x; straight fallback lines (vertical here) only
        // fill the narrow gaps at the edges
        let (mut along, mut across) = (0.0, 0.0);
        for l in lines.iter().filter(|l| l.iter().all(|p| p[0] < 21.0)) {
            let (a, b) = (l[0], *l.last().unwrap());
            if (b[0] - a[0]).abs() > (b[1] - a[1]).abs() {
                along += poly::polyline_len(l);
            } else {
                across += poly::polyline_len(l);
            }
        }
        assert!(along > 4.0 * across && along > 100.0, "{} {}", along, across);
        // right half covered by the fallback
        assert!(lines.iter().any(|l| l.iter().all(|p| p[0] > 21.0)));
        assert!(StressField::parse("1,2,3").is_err());
    }
}
