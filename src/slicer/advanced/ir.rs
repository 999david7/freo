//! Toolpath intermediate representation of the advanced pipeline.
//!
//! A conventional [`Path`](crate::slicer::plan::Path) is a 2D polyline printed at its layer's
//! Z with one width, height and flow. [`PathExt`] adds optional per-point values on top of it.
//! Every vector is either empty (the path's constant applies) or exactly as long as
//! `Path::pts`. A closed path reuses index 0 for its closing point.
//!
//! Units and conventions (all modules of `slicer::advanced` follow them):
//! - lengths in mm, speeds in mm/s, accelerations in mm/s², volumes in mm³, time in s;
//! - angles in settings are degrees; trigonometry inside functions uses radians;
//! - Z is the absolute nozzle height of the bead's top in printer coordinates;
//! - `dir` is a unit vector from the bead towards the nozzle (tool axis); empty means +Z;
//! - bead height `h` is the vertical layer offset for a vertical tool (3-axis) and the offset
//!   along `dir` for a tilted tool.

use crate::slicer::config::bead_area;
use crate::slicer::plan::Path;

/// Where a path came from: lets preview, validation and the ledger tell features apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Source {
    #[default]
    Planar,
    /// conformal top shell or ironing of the non-planar surface pass (A01, B04)
    NonPlanar,
    /// a planar slice mapped back through a warp (curved, conical or belt; A02, B01, B09)
    Warped,
    /// brick-layer inner wall shifted by half a layer (B02, A10)
    Brick,
    /// expanding arc front over an overhang (B03)
    ArcOverhang,
    /// variable-width gap fill (A04)
    GapFill,
    /// scarf seam ramp (D01)
    Scarf,
    /// texture or engraving displacement (D02..D06)
    Texture,
    /// local sublayer of an outer wall (A09)
    Sublayer,
    /// purge extruded into infill (F06)
    Purge,
}

impl Source {
    pub fn name(&self) -> &'static str {
        match self {
            Source::Planar => "Planar",
            Source::NonPlanar => "Nicht-planar",
            Source::Warped => "Gekrümmte Schicht",
            Source::Brick => "Ziegel-Schicht",
            Source::ArcOverhang => "Bogen-Überhang",
            Source::GapFill => "Spaltfüllung",
            Source::Scarf => "Schäl-Naht",
            Source::Texture => "Textur",
            Source::Sublayer => "Teilschicht",
            Source::Purge => "Spülung",
        }
    }
}

/// Per-point extras of a path. Default = a conventional planar path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathExt {
    /// absolute nozzle Z per point (mm)
    pub z: Vec<f64>,
    /// bead width per point (mm)
    pub w: Vec<f64>,
    /// bead height per point (mm)
    pub h: Vec<f64>,
    /// flow multiplier per point, on top of `Path::flow`
    pub flow: Vec<f64>,
    /// tool axis per point (unit vector from bead to nozzle)
    pub dir: Vec<[f64; 3]>,
    /// extruder / tool index (0 = first)
    pub tool: u8,
    pub source: Source,
}

impl PathExt {
    /// Nothing per point: the writer may use the planar fast path.
    pub fn is_plain(&self) -> bool {
        self.z.is_empty() && self.w.is_empty() && self.h.is_empty() && self.flow.is_empty() && self.dir.is_empty()
    }
    pub fn is_nonplanar(&self) -> bool {
        !self.z.is_empty()
    }
}

/// One vertex of a path with every value resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub p: [f64; 3],
    pub w: f64,
    pub h: f64,
    pub flow: f64,
    pub dir: [f64; 3],
}

/// The vertices of a path as they are printed (closed paths end on their first point).
pub fn samples(path: &Path, layer_z: f64) -> Vec<Sample> {
    let n = path.pts.len();
    let e = &path.ext;
    let get = |v: &Vec<f64>, i: usize, d: f64| if v.len() == n { v[i] } else { d };
    let one = |i: usize| Sample {
        p: [path.pts[i][0], path.pts[i][1], get(&e.z, i, layer_z)],
        w: get(&e.w, i, path.width),
        h: get(&e.h, i, path.height),
        flow: get(&e.flow, i, 1.0) * path.flow,
        dir: if e.dir.len() == n { e.dir[i] } else { [0.0, 0.0, 1.0] },
    };
    let mut out: Vec<Sample> = (0..n).map(one).collect();
    if path.closed && n > 2 {
        out.push(one(0));
    }
    out
}

pub fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Deposited volume (mm³) of the segment between two samples, before the filament's flow
/// ratio. The bead is the Slic3r rounded rectangle of the mean width and height. With a
/// vertical tool the layers are offset vertically, so on a slope the thickness across the
/// bead is h·cos(slope) and the volume equals w·h·(horizontal length). With a tilted tool
/// `h` is already measured along the tool axis.
pub fn segment_volume(a: &Sample, b: &Sample) -> f64 {
    let l3 = dist3(a.p, b.p);
    if l3 < 1e-12 {
        return 0.0;
    }
    let w = 0.5 * (a.w + b.w);
    let h = 0.5 * (a.h + b.h);
    let flow = 0.5 * (a.flow + b.flow);
    let vertical = a.dir == [0.0, 0.0, 1.0] && b.dir == [0.0, 0.0, 1.0];
    let thick = if vertical {
        let lxy = ((a.p[0] - b.p[0]).powi(2) + (a.p[1] - b.p[1]).powi(2)).sqrt();
        h * (lxy / l3)
    } else {
        h
    };
    if thick <= 0.0 || w <= 0.0 {
        return 0.0;
    }
    l3 * bead_area(w, thick) * flow
}

/// Volume of a whole path (mm³).
pub fn path_volume(path: &Path, layer_z: f64) -> f64 {
    let s = samples(path, layer_z);
    s.windows(2).map(|w| segment_volume(&w[0], &w[1])).sum()
}

/// 3D length of a path (mm).
pub fn path_len3(path: &Path, layer_z: f64) -> f64 {
    let s = samples(path, layer_z);
    s.windows(2).map(|w| dist3(w[0].p, w[1].p)).sum()
}

/// Makes a closed path open by repeating its first point at the end, moving every
/// per-point vector along with it (needed before per-point ramps such as scarf seams).
pub fn open_closed(path: &mut Path) {
    if !path.closed || path.pts.len() < 3 {
        return;
    }
    let n = path.pts.len();
    path.pts.push(path.pts[0]);
    let e = &mut path.ext;
    for v in [&mut e.z, &mut e.w, &mut e.h, &mut e.flow] {
        if v.len() == n {
            let f = v[0];
            v.push(f);
        }
    }
    if e.dir.len() == n {
        let f = e.dir[0];
        e.dir.push(f);
    }
    path.closed = false;
}

/// Fills a per-point vector with a constant so it can be edited point by point.
pub fn ensure(v: &mut Vec<f64>, n: usize, val: f64) {
    if v.len() != n {
        *v = vec![val; n];
    }
}

/// Resamples a path so no segment is longer than `step`, interpolating every per-point
/// value. Needed before non-planar projection or warping (a long straight line must follow a
/// curved surface).
pub fn densify(path: &mut Path, step: f64) {
    if step <= 0.0 || path.pts.len() < 2 {
        return;
    }
    let closed = path.closed;
    if closed {
        open_closed(path);
    }
    let n = path.pts.len();
    let e = path.ext.clone();
    let mut pts = vec![path.pts[0]];
    let mut z = vec![];
    let mut w = vec![];
    let mut h = vec![];
    let mut fl = vec![];
    let mut dir = vec![];
    let lerp = |v: &Vec<f64>, i: usize, t: f64| v[i] + (v[i + 1] - v[i]) * t;
    let push_vals = |i: usize, t: f64, z: &mut Vec<f64>, w: &mut Vec<f64>, h: &mut Vec<f64>, fl: &mut Vec<f64>, dir: &mut Vec<[f64; 3]>| {
        if e.z.len() == n {
            z.push(if t == 0.0 { e.z[i] } else { lerp(&e.z, i, t) });
        }
        if e.w.len() == n {
            w.push(if t == 0.0 { e.w[i] } else { lerp(&e.w, i, t) });
        }
        if e.h.len() == n {
            h.push(if t == 0.0 { e.h[i] } else { lerp(&e.h, i, t) });
        }
        if e.flow.len() == n {
            fl.push(if t == 0.0 { e.flow[i] } else { lerp(&e.flow, i, t) });
        }
        if e.dir.len() == n {
            let d = if t == 0.0 {
                e.dir[i]
            } else {
                let a = e.dir[i];
                let b = e.dir[i + 1];
                let m = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
                let l = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt().max(1e-12);
                [m[0] / l, m[1] / l, m[2] / l]
            };
            dir.push(d);
        }
    };
    push_vals(0, 0.0, &mut z, &mut w, &mut h, &mut fl, &mut dir);
    for i in 0..n - 1 {
        let (a, b) = (path.pts[i], path.pts[i + 1]);
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let k = (l / step).ceil().max(1.0) as usize;
        for j in 1..=k {
            let t = j as f64 / k as f64;
            pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            if j == k {
                // exact end values (no rounding drift on the vertex itself)
                push_vals(i + 1, 0.0, &mut z, &mut w, &mut h, &mut fl, &mut dir);
            } else {
                push_vals(i, t, &mut z, &mut w, &mut h, &mut fl, &mut dir);
            }
        }
    }
    path.pts = pts;
    path.ext.z = z;
    path.ext.w = w;
    path.ext.h = h;
    path.ext.flow = fl;
    path.ext.dir = dir;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::plan::Role;

    fn line(pts: Vec<[f64; 2]>) -> Path {
        Path { role: Role::TopSurface, pts, closed: false, width: 0.45, height: 0.2, flow: 1.0, speed: 50.0, accel: 1000.0, spiral: false, ext: PathExt::default() }
    }

    #[test]
    fn sloped_volume_equals_projected_slab() {
        // a 10 mm line rising 5 mm: volume = (w-h)h + π(h/2)² per horizontal mm (thin rect + caps)
        let mut p = line(vec![[0.0, 0.0], [10.0, 0.0]]);
        p.ext.z = vec![1.0, 6.0];
        let v = path_volume(&p, 1.0);
        let l3 = (100.0f64 + 25.0).sqrt();
        let thick = 0.2 * 10.0 / l3;
        assert!((v - l3 * bead_area(0.45, thick)).abs() < 1e-9);
        // a flat line gives the classic value
        let flat = line(vec![[0.0, 0.0], [10.0, 0.0]]);
        assert!((path_volume(&flat, 1.0) - 10.0 * bead_area(0.45, 0.2)).abs() < 1e-12);
    }

    #[test]
    fn densify_keeps_values_and_ends() {
        let mut p = line(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        p.ext.z = vec![0.0, 1.0, 3.0];
        p.ext.w = vec![0.4, 0.5, 0.6];
        densify(&mut p, 1.0);
        assert_eq!(p.pts.len(), 21);
        assert_eq!(p.ext.z.len(), 21);
        assert!((p.ext.z[10] - 1.0).abs() < 1e-12 && (p.ext.z[20] - 3.0).abs() < 1e-12);
        assert!((p.ext.z[5] - 0.5).abs() < 1e-12);
        assert!((p.ext.w[15] - 0.55).abs() < 1e-12);
    }

    #[test]
    fn closed_paths_open_with_values() {
        let mut p = line(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
        p.closed = true;
        p.ext.flow = vec![1.0, 0.5, 0.25];
        open_closed(&mut p);
        assert!(!p.closed && p.pts.len() == 4 && p.ext.flow == vec![1.0, 0.5, 0.25, 1.0]);
    }
}
