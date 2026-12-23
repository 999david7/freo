//! Masked stereolithography (MSLA) backend (§19, experimental): exposure masks per layer,
//! resin-specific checks and export as a Prusa SL1 archive or a plain PNG stack.
//!
//! Masks are rasterised with even–odd scanline filling at `aa × aa` subsamples per pixel
//! (grey = covered fraction; anti-aliasing). Checks:
//! * islands: regions of a layer that touch nothing of the layer before – they cure onto
//!   nothing and need support;
//! * suction cups: a cavity open towards the build plate and closed above; trapped resin: a
//!   cavity closed on both ends (needs a drain hole);
//! * the largest cross-section, which sets the peel force.
//!
//! The SL1 writer follows the published archive structure (stored ZIP, config.ini,
//! `<job>NNNNN.png`); it has not been tested on a printer. Proprietary encrypted formats
//! (CTB v4+ and similar) are not written.

use super::mesh::Mesh;
use super::poly::{self, Shapes};
use super::slice;

#[derive(Clone, Debug, PartialEq)]
pub struct ResinSettings {
    pub name: String,
    /// display pixels (x, y) and pixel pitch (mm)
    pub px: [u32; 2],
    pub pitch: [f64; 2],
    pub layer_h: f64,
    pub bottom_layers: u32,
    /// exposure (s)
    pub exposure: f64,
    pub bottom_exposure: f64,
    /// lift height (mm) and speeds (mm/s)
    pub lift: f64,
    pub lift_speed: f64,
    pub retract_speed: f64,
    /// subsamples per pixel edge (1 = no anti-aliasing)
    pub aa: u32,
    pub mirror_x: bool,
    pub material: String,
}

impl Default for ResinSettings {
    fn default() -> Self {
        // the published SL1 display: 1440 × 2560 px at 0.046875 mm
        ResinSettings { name: "SL1".into(), px: [1440, 2560], pitch: [0.046875, 0.046875], layer_h: 0.05, bottom_layers: 4, exposure: 6.0, bottom_exposure: 30.0, lift: 6.0, lift_speed: 1.5, retract_speed: 3.0, aa: 4, mirror_x: false, material: "Standard-Harz".into() }
    }
}

impl ResinSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.px[0] == 0 || self.px[1] == 0 || self.pitch[0] <= 0.0 || self.pitch[1] <= 0.0 {
            return Err("Display: Pixelzahl und -abstand müssen positiv sein.".into());
        }
        if !(0.01..=0.2).contains(&self.layer_h) {
            return Err("Harz-Schichthöhe: 0,01 bis 0,2 mm.".into());
        }
        if self.exposure <= 0.0 || self.bottom_exposure <= 0.0 || self.lift_speed <= 0.0 || self.retract_speed <= 0.0 {
            return Err("Belichtungszeiten und Geschwindigkeiten müssen positiv sein.".into());
        }
        if !(1..=8).contains(&self.aa) {
            return Err("Kantenglättung: 1 bis 8.".into());
        }
        Ok(())
    }
    pub fn area_mm(&self) -> [f64; 2] {
        [self.px[0] as f64 * self.pitch[0], self.px[1] as f64 * self.pitch[1]]
    }
}

/// Grey mask, row-major, row 0 at y = 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Mask {
    pub fn lit_area(&self, pitch: [f64; 2]) -> f64 {
        self.px.iter().map(|v| *v as f64 / 255.0).sum::<f64>() * pitch[0] * pitch[1]
    }
}

/// Rasterises shapes given in display millimetres (origin at the display corner).
pub fn rasterize(shapes: &Shapes, s: &ResinSettings) -> Mask {
    let (w, h, aa) = (s.px[0], s.px[1], s.aa.max(1));
    let mut acc = vec![0u32; (w * h) as usize];
    let edges: Vec<([f64; 2], [f64; 2])> = shapes.iter().flatten().flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()]))).collect();
    let sub = aa as f64;
    let mut xs: Vec<f64> = vec![];
    for row in 0..h * aa {
        let y = (row as f64 + 0.5) / sub * s.pitch[1];
        xs.clear();
        for (a, b) in &edges {
            if (a[1] <= y) != (b[1] <= y) {
                xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
            }
        }
        xs.sort_by(|p, q| p.partial_cmp(q).unwrap());
        let py = row / aa;
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            // subsample columns whose centres fall in [x0, x1)
            let c0 = ((pair[0] / s.pitch[0] * sub) - 0.5).ceil().max(0.0) as i64;
            let c1 = ((pair[1] / s.pitch[0] * sub) - 0.5).ceil().min((w * aa) as f64) as i64;
            for c in c0..c1 {
                acc[(py * w + c as u32 / aa) as usize] += 1;
            }
        }
    }
    let full = aa * aa;
    let mut px: Vec<u8> = acc.iter().map(|v| ((*v * 255 + full / 2) / full) as u8).collect();
    if s.mirror_x {
        for r in px.chunks_mut(w as usize) {
            r.reverse();
        }
    }
    Mask { w, h, px }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Issue {
    Island { layer: usize, area: f64, at: [f64; 2] },
    SuctionCup { from: usize, to: usize, area: f64 },
    TrappedResin { from: usize, to: usize, area: f64 },
}

#[derive(Clone, Debug)]
pub struct ResinJob {
    /// layer outlines in display millimetres
    pub layers: Vec<Shapes>,
    pub z: Vec<f64>,
    pub issues: Vec<Issue>,
    /// ml
    pub volume_ml: f64,
    pub time_s: f64,
    /// largest cross-section (mm²) and its layer – drives the peel force
    pub max_area: (f64, usize),
}

/// Slices the mesh (already placed: x/y in display millimetres, z ≥ 0).
pub fn slice_job(m: &Mesh, s: &ResinSettings) -> Result<ResinJob, String> {
    s.validate()?;
    if m.is_empty() {
        return Err("Leeres Netz.".into());
    }
    let (lo, hi) = m.bbox();
    let [aw, ah] = s.area_mm();
    if lo.x < -1e-9 || lo.y < -1e-9 || hi.x > aw + 1e-9 || hi.y > ah + 1e-9 || lo.z < -1e-6 {
        return Err(format!("Teil liegt außerhalb der Belichtungsfläche {:.1} × {:.1} mm.", aw, ah));
    }
    let n = ((hi.z - 1e-9) / s.layer_h).ceil().max(1.0) as usize;
    let z: Vec<f64> = (0..n).map(|i| (i as f64 + 0.5) * s.layer_h).collect();
    let layers = slice::slice_mesh(m, &z, s.pitch[0].min(s.pitch[1]) * 0.25);
    let mut issues = vec![];
    // islands
    for i in 1..n {
        for sh in &layers[i] {
            let one: Shapes = vec![sh.clone()];
            if poly::area(&poly::inter(&one, &layers[i - 1])) < 1e-6 {
                let a = poly::shape_area(sh);
                let c = &sh[0];
                let k = c.len() as f64;
                issues.push(Issue::Island { layer: i, area: a, at: [c.iter().map(|p| p[0]).sum::<f64>() / k, c.iter().map(|p| p[1]).sum::<f64>() / k] });
            }
        }
    }
    // cavities: holes linked across layers by overlap
    let mut holes: Vec<(usize, Shapes)> = vec![];
    for (i, l) in layers.iter().enumerate() {
        for sh in l {
            for hc in &sh[1..] {
                holes.push((i, vec![vec![hc.iter().rev().cloned().collect()]]));
            }
        }
    }
    let mut parent: Vec<usize> = (0..holes.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for a in 0..holes.len() {
        for b in a + 1..holes.len() {
            if holes[b].0 == holes[a].0 + 1 && poly::area(&poly::inter(&holes[a].1, &holes[b].1)) > 1e-6 {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[rb] = ra;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..holes.len() {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    for g in groups.values() {
        let from = g.iter().map(|&i| holes[i].0).min().unwrap();
        let to = g.iter().map(|&i| holes[i].0).max().unwrap();
        let top: Vec<&Shapes> = g.iter().filter(|&&i| holes[i].0 == to).map(|&i| &holes[i].1).collect();
        let bot: Vec<&Shapes> = g.iter().filter(|&&i| holes[i].0 == from).map(|&i| &holes[i].1).collect();
        let covered = |hs: &[&Shapes], layer: Option<usize>| match layer {
            None => false,
            Some(l) => hs.iter().all(|h| poly::area(&poly::inter(h, &layers[l])) >= 0.9 * poly::area(h)),
        };
        let closed_top = covered(&top, (to + 1 < n).then_some(to + 1));
        if !closed_top {
            continue;
        }
        let area = bot.iter().map(|h| poly::area(h)).sum::<f64>();
        if from == 0 {
            issues.push(Issue::SuctionCup { from, to, area });
        } else if covered(&bot, Some(from - 1)) {
            issues.push(Issue::TrappedResin { from, to, area });
        }
    }
    let areas: Vec<f64> = layers.iter().map(poly::area).collect();
    let volume_ml = areas.iter().sum::<f64>() * s.layer_h / 1000.0;
    let max_area = areas.iter().enumerate().fold((0.0, 0), |m, (i, a)| if *a > m.0 { (*a, i) } else { m });
    let motion = s.lift / s.lift_speed + s.lift / s.retract_speed;
    let bottom = (s.bottom_layers as usize).min(n);
    let time_s = bottom as f64 * s.bottom_exposure + (n - bottom) as f64 * s.exposure + n as f64 * motion;
    Ok(ResinJob { layers, z, issues, volume_ml, time_s, max_area })
}

fn png(m: &Mask) -> Vec<u8> {
    use image::ImageEncoder;
    let mut out = vec![];
    // PNG rows run top-down: flip so display y grows upwards as in the slicer
    let mut rows = Vec::with_capacity(m.px.len());
    for r in (0..m.h).rev() {
        rows.extend_from_slice(&m.px[(r * m.w) as usize..((r + 1) * m.w) as usize]);
    }
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rows, m.w, m.h, image::ExtendedColorType::L8).expect("PNG");
    out
}

/// CRC-32 (IEEE, as in ZIP and PNG).
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// A ZIP archive with stored (uncompressed) entries; PNG data is compressed already.
pub fn zip_store(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in files {
        let off = out.len() as u32;
        let crc = crc32(data);
        le32(&mut out, 0x0403_4b50);
        for x in [20u16, 0, 0, 0, 0x21] {
            le16(&mut out, x);
        }
        le32(&mut out, crc);
        le32(&mut out, data.len() as u32);
        le32(&mut out, data.len() as u32);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        le32(&mut central, 0x0201_4b50);
        for x in [20u16, 20, 0, 0, 0, 0x21] {
            le16(&mut central, x);
        }
        le32(&mut central, crc);
        le32(&mut central, data.len() as u32);
        le32(&mut central, data.len() as u32);
        le16(&mut central, name.len() as u16);
        for _ in 0..4 {
            le16(&mut central, 0);
        }
        le32(&mut central, 0);
        le32(&mut central, off);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, files.len() as u16);
    le16(&mut out, files.len() as u16);
    le32(&mut out, cd_len);
    le32(&mut out, cd_off);
    le16(&mut out, 0);
    out
}

/// Reads back a stored ZIP (names and data), checking every CRC.
pub fn zip_read(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mut i = 0;
    let mut out = vec![];
    while i + 30 <= b.len() && u32_at(i) == 0x0403_4b50 {
        if u16_at(i + 8) != 0 {
            return Err("nur gespeicherte Einträge".into());
        }
        let crc = u32_at(i + 14);
        let size = u32_at(i + 18) as usize;
        let nl = u16_at(i + 26);
        let el = u16_at(i + 28);
        let name = String::from_utf8_lossy(&b[i + 30..i + 30 + nl]).to_string();
        let start = i + 30 + nl + el;
        let data = b.get(start..start + size).ok_or("abgeschnitten")?.to_vec();
        if crc32(&data) != crc {
            return Err(format!("{}: Prüfsumme falsch", name));
        }
        out.push((name, data));
        i = start + size;
    }
    Ok(out)
}

pub fn masks(job: &ResinJob, s: &ResinSettings) -> Vec<Mask> {
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).clamp(1, 16);
    let mut out: Vec<Option<Mask>> = vec![None; job.layers.len()];
    let chunk = job.layers.len().div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, part) in out.chunks_mut(chunk).enumerate() {
            sc.spawn(move || {
                for (k, o) in part.iter_mut().enumerate() {
                    *o = Some(rasterize(&job.layers[ci * chunk + k], s));
                }
            });
        }
    });
    out.into_iter().map(|m| m.unwrap()).collect()
}

/// SL1 archive: config.ini plus one PNG per layer.
pub fn write_sl1(job: &ResinJob, s: &ResinSettings, job_name: &str) -> Result<Vec<u8>, String> {
    super::backend::check(super::backend::Technology::Msla, super::backend::Output::Sl1)?;
    let safe: String = job_name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    let safe = if safe.is_empty() { "job".to_string() } else { safe };
    let n = job.layers.len();
    let fast = n.saturating_sub(s.bottom_layers as usize);
    let cfg = format!(
        "action = print\njobDir = {safe}\nexpTime = {}\nexpTimeFirst = {}\nlayerHeight = {}\nmaterialName = {}\nnumFade = {}\nnumFast = {}\nnumSlow = 0\nprintTime = {:.0}\nprinterModel = {}\nprinterProfile = SolidWork\nprinterVariant = default\nusedMaterial = {:.3}\nprusaSlicerVersion = SolidWork {}\n",
        s.exposure,
        s.bottom_exposure,
        s.layer_h,
        s.material,
        s.bottom_layers,
        fast,
        job.time_s,
        s.name,
        job.volume_ml,
        env!("CARGO_PKG_VERSION")
    );
    let mut files = vec![("config.ini".to_string(), cfg.into_bytes())];
    for (i, m) in masks(job, s).iter().enumerate() {
        files.push((format!("{safe}{i:05}.png"), png(m)));
    }
    Ok(zip_store(&files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicer::advanced::fixtures;

    fn small() -> ResinSettings {
        ResinSettings { px: [200, 200], pitch: [0.1, 0.1], ..Default::default() }
    }

    #[test]
    fn mask_area_matches_the_polygon() {
        let s = small();
        let sq = poly::rect(2.03, 3.01, 9.03, 7.51);
        let m = rasterize(&sq, &s);
        assert!((m.lit_area(s.pitch) - 31.5).abs() < 0.05, "{}", m.lit_area(s.pitch));
        let s1 = ResinSettings { aa: 1, ..small() };
        assert!(rasterize(&sq, &s1).px.iter().all(|v| *v == 0 || *v == 255));
        // holes stay dark
        let ring = poly::diff(&poly::rect(1.0, 1.0, 11.0, 11.0), &poly::rect(4.0, 4.0, 8.0, 8.0));
        assert!((rasterize(&ring, &s).lit_area(s.pitch) - 84.0).abs() < 0.05);
    }

    #[test]
    fn job_finds_cups_trapped_resin_and_islands() {
        let s = small();
        // a cup on the plate: 20 × 20 block with a 6 mm hole to z = 3, lid to z = 5
        let mut cup = fixtures::moved(&fixtures::block_with_hole(10.0, 2.0, 3.0, 32), [2.0, 2.0, 0.0]);
        cup.append(&fixtures::cuboid([2.0, 2.0, 3.0], [10.0, 10.0, 2.0]));
        let j = slice_job(&cup, &s).unwrap();
        assert!(j.issues.iter().any(|i| matches!(i, Issue::SuctionCup { .. })), "{:?}", j.issues);
        // the same cup raised on a solid floor: trapped resin
        let mut t = fixtures::cuboid([2.0, 2.0, 0.0], [10.0, 10.0, 1.0]);
        t.append(&fixtures::moved(&fixtures::block_with_hole(10.0, 2.0, 3.0, 32), [2.0, 2.0, 1.0]));
        t.append(&fixtures::cuboid([2.0, 2.0, 4.0], [10.0, 10.0, 1.0]));
        let j = slice_job(&t, &s).unwrap();
        assert!(j.issues.iter().any(|i| matches!(i, Issue::TrappedResin { .. })), "{:?}", j.issues);
        // a floating block: island
        let mut f = fixtures::cuboid([2.0, 2.0, 0.0], [3.0, 3.0, 1.0]);
        f.append(&fixtures::cuboid([10.0, 10.0, 2.0], [3.0, 3.0, 1.0]));
        let j = slice_job(&f, &s).unwrap();
        assert!(j.issues.iter().any(|i| matches!(i, Issue::Island { .. })));
        assert!((j.volume_ml - 0.018).abs() < 1e-3, "{}", j.volume_ml);
        assert!(slice_job(&fixtures::cube(30.0), &s).is_err());
    }

    #[test]
    fn sl1_archive_roundtrips() {
        let s = small();
        let j = slice_job(&fixtures::moved(&fixtures::cube(5.0), [3.0, 3.0, 0.0]), &s).unwrap();
        let z = write_sl1(&j, &s, "Würfel test").unwrap();
        let files = zip_read(&z).unwrap();
        assert_eq!(files.len(), 1 + 100);
        assert!(String::from_utf8_lossy(&files[0].1).contains("jobDir = Wrfeltest"));
        assert_eq!(files[1].0, "Wrfeltest00000.png");
        let img = image::load_from_memory(&files[1].1).unwrap().to_luma8();
        assert_eq!((img.width(), img.height()), (200, 200));
        let lit = img.pixels().filter(|p| p.0[0] > 127).count();
        assert!((lit as i64 - 2500).abs() < 120, "{}", lit);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
