//! Wall and surface features: scarf seams (D01), seam scoring (D08), staggered seams (D09),
//! texture displacement incl. images and engraving (D03..D06), variable-width gap fill (A04),
//! arc overhangs (B03 / I03) and the brick-layer offsets (B02 / A10 / I02).

use super::ir::{densify, ensure, open_closed, Source};
use super::settings::{Advanced, Texture};
use crate::slicer::plan::Path;
use crate::slicer::poly::{self, Contour, Pt, Shape, Shapes};

// ------------------------------------------------------------------ seams

/// Seam candidate with the lowest weighted cost (D08): visibility (the front, −Y, is seen;
/// convex corners show the blob), curvature (sharp concave corners hide it) and the travel
/// from the nozzle. Costs are normalised to 0..1 before weighting.
pub fn seam_scored(c: &Contour, pos: Pt, a: &Advanced) -> usize {
    let n = c.len();
    if n < 3 {
        return 0;
    }
    let ccw = poly::contour_area(c) > 0.0;
    let (ymin, ymax) = c.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p[1]), m.1.max(p[1])));
    let dmax = c.iter().map(|p| poly::dist(*p, pos)).fold(1e-9, f64::max);
    let mut best = (0, f64::INFINITY);
    for i in 0..n {
        let (pa, pb, pc) = (c[(i + n - 1) % n], c[i], c[(i + 1) % n]);
        let (u, v) = ([pb[0] - pa[0], pb[1] - pa[1]], [pc[0] - pb[0], pc[1] - pb[1]]);
        let (lu, lv) = ((u[0] * u[0] + u[1] * u[1]).sqrt(), (v[0] * v[0] + v[1] * v[1]).sqrt());
        let turn = if lu > 1e-9 && lv > 1e-9 { (u[0] * v[1] - u[1] * v[0]) / (lu * lv) } else { 0.0 };
        let concave = if ccw { -turn } else { turn };
        let vis = 1.0 - (pb[1] - ymin) / (ymax - ymin).max(1e-9);
        // concave corners hide best (cost 0), straight walls are neutral (0.5), convex corners
        // show the seam (1)
        let curv = 0.5 - 0.5 * concave.clamp(-1.0, 1.0);
        let trav = poly::dist(pb, pos) / dmax;
        let cost = a.seam_w_visibility * vis + a.seam_w_curvature * curv + a.seam_w_travel * trav;
        if cost < best.1 - 1e-12 {
            best = (i, cost);
        }
    }
    best.0
}

/// Moves a seam index along the loop by `(layer · step) mod perimeter` (D09).
pub fn stagger(c: &Contour, si: usize, layer: usize, step: f64) -> usize {
    let n = c.len();
    if n < 3 || step <= 0.0 {
        return si;
    }
    let per = poly::contour_len(c);
    let mut left = (layer as f64 * step).rem_euclid(per.max(1e-9));
    let mut i = si;
    for _ in 0..n {
        let d = poly::dist(c[i], c[(i + 1) % n]);
        if left < d * 0.5 {
            break;
        }
        left -= d;
        i = (i + 1) % n;
        if left <= 0.0 {
            break;
        }
    }
    i
}

/// Scarf seam (D01): the loop starts low and thin and climbs to the layer height over
/// `scarf_length`; at the end the nozzle runs over the ramp again at full height with the
/// complementary bead height. The two beads add up to exactly one layer everywhere on the
/// overlap, so the seam has neither a gap nor a blob. `path` must be a closed loop starting
/// at the seam; it becomes an open path with per-point Z and height.
pub fn scarf(path: &mut Path, layer_z: f64, a: &Advanced) {
    if !path.closed || path.pts.len() < 3 {
        return;
    }
    let h = path.height;
    let per = path.len();
    let len = a.scarf_length.min(per * 0.5);
    if len < path.width {
        return;
    }
    let s0 = a.scarf_start.clamp(0.0, 0.95);
    open_closed(path);
    densify(path, (len / 10.0).clamp(0.2, 1.0));
    // the overlap: the first `len` again
    let mut acc = 0.0;
    let mut extra = vec![];
    for i in 1..path.pts.len() {
        let d = poly::dist(path.pts[i - 1], path.pts[i]);
        if acc + d >= len {
            let t = (len - acc) / d.max(1e-12);
            extra.push([path.pts[i - 1][0] + (path.pts[i][0] - path.pts[i - 1][0]) * t, path.pts[i - 1][1] + (path.pts[i][1] - path.pts[i - 1][1]) * t]);
            break;
        }
        acc += d;
        extra.push(path.pts[i]);
    }
    let n_main = path.pts.len();
    let mut z = vec![0.0; n_main];
    let mut hh = vec![h; n_main];
    let mut run = 0.0;
    for i in 0..n_main {
        if i > 0 {
            run += poly::dist(path.pts[i - 1], path.pts[i]);
        }
        let t = (run / len).min(1.0);
        let th = h * (s0 + (1.0 - s0) * t);
        z[i] = layer_z - h + th;
        hh[i] = th.max(h * 0.05);
    }
    // overlap at full height, bead height h − ramp height underneath
    let mut run = 0.0;
    let mut prev = path.pts[0];
    for p in extra {
        run += poly::dist(prev, p);
        prev = p;
        let t = (run / len).min(1.0);
        let below = h * (s0 + (1.0 - s0) * t);
        path.pts.push(p);
        z.push(layer_z);
        hh.push((h - below).max(h * 0.02));
    }
    path.ext.z = z;
    path.ext.h = hh;
    path.ext.w.clear();
    path.ext.flow.clear();
    path.ext.source = Source::Scarf;
}

// ------------------------------------------------------------------ textures

/// A grayscale image for image textures (row-major, 0 = black).
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn load(path: &str) -> Result<Gray, String> {
        let img = image::open(path).map_err(|e| format!("Texturbild „{}“: {}", path, e))?.to_luma8();
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 || (w as u64 * h as u64) > 16_000_000 {
            return Err("Texturbild: Größe ungültig (höchstens 16 Megapixel).".into());
        }
        Ok(Gray { w: w as usize, h: h as usize, px: img.into_raw() })
    }
    /// Bilinear value in 0..1 at (u, v) in 0..1 (v = 0 is the image's bottom row).
    pub fn sample(&self, u: f64, v: f64) -> f64 {
        let x = (u.clamp(0.0, 1.0) * (self.w - 1) as f64).max(0.0);
        let y = ((1.0 - v.clamp(0.0, 1.0)) * (self.h - 1) as f64).max(0.0);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (x - x0 as f64, y - y0 as f64);
        let g = |x: usize, y: usize| self.px[y * self.w + x] as f64 / 255.0;
        g(x0, y0) * (1.0 - tx) * (1.0 - ty) + g(x1, y0) * tx * (1.0 - ty) + g(x0, y1) * (1.0 - tx) * ty + g(x1, y1) * tx * ty
    }
}

/// Displacement (mm, + = outward) of the texture at perimeter coordinate `u` and height `z`.
pub fn texture_depth(a: &Advanced, img: Option<&Gray>, u: f64, z: f64) -> f64 {
    let p = a.texture_period.max(1e-3);
    let amp = a.texture_depth;
    let tau = std::f64::consts::TAU;
    match a.texture {
        Texture::None => 0.0,
        Texture::Brushed => {
            let (s, c) = a.texture_angle.to_radians().sin_cos();
            amp * 0.5 * (1.0 + (tau * (u * c + z * s) / p).sin())
        }
        Texture::Woven => amp * 0.5 * (1.0 + (tau * u / p).sin() * (tau * z / p).sin()),
        Texture::Knurl => {
            let tri = |x: f64| 1.0 - 2.0 * (x.rem_euclid(1.0) - 0.5).abs();
            amp * tri((u + z) / p).min(tri((u - z) / p))
        }
        Texture::Ripple => amp * 0.5 * (1.0 + (tau * z / p).sin()),
        Texture::Image => match img {
            Some(g) => {
                let [w, h] = a.texture_image_size;
                if u < 0.0 || u > w || z - a.texture_z_from < 0.0 || z - a.texture_z_from > h {
                    0.0
                } else {
                    amp * g.sample(u / w.max(1e-9), (z - a.texture_z_from) / h.max(1e-9))
                }
            }
            None => 0.0,
        },
    }
}

/// Displaces a closed outer wall loop along its outward normal (D03..D06). The perimeter
/// coordinate is the angle around `centre` times the loop's mean radius, so the pattern lines
/// up from layer to layer. Points are spaced no finer than half the nozzle: finer detail
/// cannot be printed and is not generated. Inward displacement (engraving) is limited to
/// `max_in`, so the wall keeps material behind it.
pub fn texture_loop(c: &Contour, z: f64, centre: Pt, a: &Advanced, img: Option<&Gray>, nozzle: f64, max_in: f64) -> Contour {
    let n = c.len();
    if n < 3 || a.texture == Texture::None || z < a.texture_z_from {
        return c.clone();
    }
    let ccw = poly::contour_area(c) > 0.0;
    let r_mean = c.iter().map(|p| poly::dist(*p, centre)).sum::<f64>() / n as f64;
    let step = (a.texture_period / 8.0).max(nozzle * 0.5);
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let (p, q) = (c[i], c[(i + 1) % n]);
        let l = poly::dist(p, q);
        if l < 1e-9 {
            continue;
        }
        let (dx, dy) = ((q[0] - p[0]) / l, (q[1] - p[1]) / l);
        let (nx, ny) = if ccw { (dy, -dx) } else { (-dy, dx) };
        let k = (l / step).ceil().max(1.0) as usize;
        for j in 0..k {
            let t = j as f64 / k as f64 * l;
            let pt = [p[0] + dx * t, p[1] + dy * t];
            let ang = (pt[1] - centre[1]).atan2(pt[0] - centre[0]);
            let u = (ang + std::f64::consts::PI) * r_mean;
            let d = texture_depth(a, img, u, z).max(-max_in);
            out.push([pt[0] + nx * d, pt[1] + ny * d]);
        }
    }
    out
}

// ------------------------------------------------------------------ gap fill

/// Direction (degrees) of the principal (long) axis of a shape's outline.
pub fn principal_angle(s: &Shape) -> f64 {
    let pts = &s[0];
    let n = pts.len().max(1) as f64;
    let c = [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n];
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    (0.5 * (2.0 * sxy).atan2(sxx - syy)).to_degrees()
}

/// Areas of an island that neither the wall beads nor the infill cover and that are at least
/// `min_w` wide (A04). `loops`: (inset of the loop's centre line, bead width) per wall.
pub fn gap_regions(island: &Shapes, loops: &[(f64, f64)], fill_area: &Shapes, min_w: f64) -> Shapes {
    let mut covered = fill_area.clone();
    for &(d, w) in loops {
        let r = poly::offset(island, -d);
        if r.is_empty() {
            break;
        }
        let band = poly::diff(&poly::offset(&r, w * 0.5), &poly::offset(&r, -w * 0.5));
        covered = poly::union(&covered, &band);
    }
    let gaps = poly::diff(island, &covered);
    poly::open(&gaps, min_w * 0.5)
}

/// Centre line of an elongated gap with the local width at every point: cross-sections
/// across the gap's principal axis every `step`. Widths outside `wmin..wmax` end the line
/// (wider parts are filled by the infill, narrower ones cannot be printed).
pub fn medial(gap: &Shape, step: f64, wmin: f64, wmax: f64) -> Vec<(Vec<Pt>, Vec<f64>)> {
    let pts = &gap[0];
    let n = pts.len() as f64;
    if n < 3.0 {
        return vec![];
    }
    let c = [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n];
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    let ang = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (u, v) = ([ang.cos(), ang.sin()], [-ang.sin(), ang.cos()]);
    let pu: Vec<f64> = pts.iter().map(|p| (p[0] - c[0]) * u[0] + (p[1] - c[1]) * u[1]).collect();
    let (umin, umax) = (pu.iter().cloned().fold(f64::INFINITY, f64::min), pu.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let reach = pts.iter().map(|p| poly::dist(*p, c)).fold(0.0, f64::max) + 1.0;
    let region: Shapes = vec![gap.clone()];
    let mut out = vec![];
    let mut cur: (Vec<Pt>, Vec<f64>) = (vec![], vec![]);
    let mut t = umin + step * 0.5;
    while t < umax {
        let o = [c[0] + u[0] * t, c[1] + u[1] * t];
        let cut = poly::clip_lines(&[vec![[o[0] - v[0] * reach, o[1] - v[1] * reach], [o[0] + v[0] * reach, o[1] + v[1] * reach]]], &region);
        let best = cut.iter().max_by(|a, b| poly::polyline_len(a).partial_cmp(&poly::polyline_len(b)).unwrap());
        match best {
            Some(s) if (wmin..=wmax).contains(&poly::polyline_len(s)) => {
                let m = [(s[0][0] + s[s.len() - 1][0]) / 2.0, (s[0][1] + s[s.len() - 1][1]) / 2.0];
                cur.0.push(m);
                cur.1.push(poly::polyline_len(s));
            }
            _ => {
                if cur.0.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                } else {
                    cur = (vec![], vec![]);
                }
            }
        }
        t += step;
    }
    if cur.0.len() >= 2 {
        out.push(cur);
    }
    out
}

// ------------------------------------------------------------------ arc overhangs

/// Expanding arc fronts over an overhang `piece` (B03, I03; after the "arc overhang" method
/// published by S. McCulloch, 2022): front k is the boundary of the supported area grown by
/// k·spacing with round joins, inside the overhang. Every front is anchored on the one before
/// (or on the material below for the first). Refused (None) when the piece is not anchored,
/// when its area exceeds `max_area`, or when it needs more than 400 fronts.
pub fn arc_fronts(piece: &Shape, supported: &Shapes, spacing: f64, width: f64, max_area: f64) -> Option<Vec<Vec<Pt>>> {
    let one: Shapes = vec![piece.clone()];
    let area = poly::shape_area(piece);
    if area > max_area || area < width * width * 4.0 {
        return None;
    }
    let anchor = poly::inter(&poly::offset(&one, width), supported);
    if poly::area(&anchor) < width * width {
        return None;
    }
    let inside = poly::offset(&one, -width * 0.5);
    if inside.is_empty() {
        return None;
    }
    let mut fronts = vec![];
    for k in 1..=400 {
        let grown = poly::offset_join(&anchor, k as f64 * spacing, true);
        let mut lines = vec![];
        for sh in &grown {
            for c in sh {
                let mut ring = c.clone();
                ring.push(c[0]);
                lines.push(ring);
            }
        }
        let parts = poly::clip_lines(&lines, &inside);
        if parts.is_empty() && poly::area(&poly::diff(&inside, &grown)) < width * width {
            return Some(fronts);
        }
        fronts.extend(parts.into_iter().filter(|p| p.len() >= 2 && poly::polyline_len(p) > width));
    }
    None
}

// ------------------------------------------------------------------ brick layers

/// Brick-layer shift of an inner wall loop (B02, I02): every second inner loop is printed
/// half a layer higher, so its bead interlocks with the layers above and below like bricks.
/// The bead of layer i spans from the shifted top of layer i−1 (z_i − h_i/2; the bed on the
/// first layer) to z_i + h_{i+1}/2; on the part's top (`h_next` None) it ends at z_i, so the
/// top stays flat. This also holds for varying layer heights. Returns (nozzle Z, bead height).
pub fn brick(depth: usize, z: f64, h: f64, first: bool, h_next: Option<f64>) -> Option<(f64, f64)> {
    if depth.is_multiple_of(2) {
        return None;
    }
    let bottom = if first { 0.0 } else { z - h * 0.5 };
    let top = z + h_next.map(|hn| hn * 0.5).unwrap_or(0.0);
    Some((top, top - bottom))
}

/// Applies the brick shift point by point: `above(p)` says whether the layer above covers p.
pub fn apply_brick(p: &mut Path, depth: usize, z: f64, h: f64, first: bool, h_next: Option<f64>, above: &dyn Fn(Pt) -> bool) -> bool {
    if depth.is_multiple_of(2) {
        return false;
    }
    let n = p.pts.len();
    ensure(&mut p.ext.z, n, z);
    ensure(&mut p.ext.h, n, h);
    for k in 0..n {
        let hn = if above(p.pts[k]) { h_next } else { None };
        if let Some((zz, hh)) = brick(depth, z, h, first, hn) {
            p.ext.z[k] = zz;
            p.ext.h[k] = hh;
        }
    }
    p.ext.source = Source::Brick;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::ir;
    use crate::slicer::plan::Role;

    fn wall(pts: Vec<Pt>) -> Path {
        Path { role: Role::OuterWall, pts, closed: true, width: 0.42, height: 0.2, flow: 1.0, speed: 50.0, accel: 1000.0, spiral: false, ext: ir::PathExt::default() }
    }

    #[test]
    fn scarf_keeps_the_volume() {
        let sq = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
        let plain = wall(sq.clone());
        let v0 = ir::path_volume(&plain, 1.0);
        let mut p = wall(sq);
        let a = Advanced { scarf_seam: true, scarf_length: 10.0, scarf_start: 0.3, ..Default::default() };
        scarf(&mut p, 1.0, &a);
        assert!(!p.closed && p.ext.z.len() == p.pts.len());
        assert!((p.ext.z[0] - (1.0 - 0.2 * 0.7)).abs() < 1e-9);
        // volume of the loop plus overlap equals the plain loop (rounded rectangle model:
        // within the cap term of the thinner beads)
        let v1 = ir::path_volume(&p, 1.0);
        assert!((v1 - v0).abs() / v0 < 0.03, "{} vs {}", v1, v0);
        // the overlap ends at the start of the ramp + scarf length
        assert!((poly::dist(*p.pts.last().unwrap(), [10.0, 0.0])) < 1e-6);
    }

    #[test]
    fn seams_score_and_stagger() {
        // an L-shaped loop: its one concave corner at (10, 10) hides the seam
        let l = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0]];
        let a = Advanced { seam_w_visibility: 0.0, seam_w_curvature: 1.0, seam_w_travel: 0.0, ..Default::default() };
        assert_eq!(seam_scored(&l, [0.0, 0.0], &a), 3);
        let sq = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(stagger(&sq, 0, 0, 10.0), 0);
        assert_eq!(stagger(&sq, 0, 1, 10.0), 1);
        assert_eq!(stagger(&sq, 0, 5, 10.0), 1);
    }

    #[test]
    fn textures_are_bounded_and_deterministic() {
        let c: Contour = (0..64).map(|i| { let t = std::f64::consts::TAU * i as f64 / 64.0; [10.0 * t.cos(), 10.0 * t.sin()] }).collect();
        for tex in [Texture::Brushed, Texture::Woven, Texture::Knurl, Texture::Ripple] {
            let a = Advanced { texture: tex, texture_depth: 0.4, texture_period: 2.0, ..Default::default() };
            let t1 = texture_loop(&c, 3.0, [0.0, 0.0], &a, None, 0.4, 0.2);
            let t2 = texture_loop(&c, 3.0, [0.0, 0.0], &a, None, 0.4, 0.2);
            assert_eq!(t1, t2);
            let r: Vec<f64> = t1.iter().map(|p| (p[0] * p[0] + p[1] * p[1]).sqrt()).collect();
            assert!(r.iter().all(|x| *x > 9.85 - 0.02 && *x < 10.41), "{:?}", tex);
        }
        // engraving (negative depth) stops at max_in
        let a = Advanced { texture: Texture::Ripple, texture_depth: -1.0, texture_period: 2.0, ..Default::default() };
        let t = texture_loop(&c, 0.5, [0.0, 0.0], &a, None, 0.4, 0.3);
        assert!(t.iter().all(|p| (p[0] * p[0] + p[1] * p[1]).sqrt() > 9.95 - 0.3 - 0.01));
        let g = Gray { w: 2, h: 1, px: vec![0, 255] };
        assert!((g.sample(0.5, 0.0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn gap_fill_finds_a_thin_strip() {
        // a 0.6 mm strip between two loops that do not fit
        let island = poly::rect(0.0, 0.0, 30.0, 1.4);
        let loops = vec![(0.21, 0.42)];
        let gaps = gap_regions(&island, &loops, &vec![], 0.12);
        assert!(!gaps.is_empty());
        let m = medial(&gaps[0], 0.3, 0.12, 0.9);
        assert_eq!(m.len(), 1);
        let (pts, ws) = &m[0];
        assert!(poly::polyline_len(pts) > 25.0);
        assert!(ws.iter().all(|w| (*w - 0.56).abs() < 0.05), "{:?}", &ws[..3]);
    }

    #[test]
    fn arcs_grow_from_the_anchor() {
        // supported square, overhang 10 mm to the right
        let supported = poly::rect(0.0, 0.0, 10.0, 10.0);
        let piece = poly::rect(10.0, 0.0, 20.0, 10.0).remove(0);
        let f = arc_fronts(&piece, &supported, 0.4, 0.45, 2500.0).unwrap();
        assert!(f.len() > 15);
        // the first front lies next to the anchor, later ones further out
        let x0 = f[0].iter().map(|p| p[0]).sum::<f64>() / f[0].len() as f64;
        let xl = f.last().unwrap().iter().map(|p| p[0]).sum::<f64>() / f.last().unwrap().len() as f64;
        assert!(x0 < 11.0 && xl > 15.0, "{} {}", x0, xl);
        // a floating piece is refused
        let far = poly::rect(40.0, 0.0, 50.0, 10.0).remove(0);
        assert!(arc_fronts(&far, &supported, 0.4, 0.45, 2500.0).is_none());
    }

    #[test]
    fn brick_offsets() {
        let close = |a: Option<(f64, f64)>, b: (f64, f64)| {
            let a = a.unwrap();
            assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{:?} {:?}", a, b);
        };
        assert_eq!(brick(0, 1.0, 0.2, false, Some(0.2)), None);
        assert_eq!(brick(2, 1.0, 0.2, false, Some(0.2)), None);
        close(brick(1, 1.0, 0.2, false, Some(0.2)), (1.1, 0.2));
        close(brick(1, 0.2, 0.2, true, Some(0.2)), (0.3, 0.3));
        close(brick(1, 1.6, 0.2, false, None), (1.6, 0.1));
        // varying heights: beads meet exactly
        let (t0, _) = brick(1, 0.3, 0.3, true, Some(0.1)).unwrap();
        let (t1, h1) = brick(1, 0.4, 0.1, false, Some(0.2)).unwrap();
        assert!((t1 - h1 - t0).abs() < 1e-9);
    }
}
