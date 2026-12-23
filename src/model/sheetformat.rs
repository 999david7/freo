//! Formate (Creo .frm): the border, zone markers, title block and texts of a drawing sheet, made
//! once and used by any number of drawings. A drawing keeps a copy, so its file stays complete.
//!
//! Lengths are sheet millimetres from the lower left corner of the paper. Texts may hold
//! `&NAME`: the drawing puts its own title, scale, sheet number … or a part parameter there.

use super::drawing::{Orientation, SheetSize};
use crate::kernel::math::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What a drawing fills in: (name after the `&`, label in the editor, example shown there).
pub const FIELDS: &[(&str, &str, &str)] = &[
    ("title", "Benennung", "BENENNUNG"),
    ("company", "Firma", "FIRMA"),
    ("dwg_name", "Zeichnungsnummer", "DRW0001"),
    ("drawn_by", "Gezeichnet", "NAME"),
    ("date", "Datum", "2026-01-01"),
    ("material", "Werkstoff", "S235JR"),
    ("general_tol", "Allgemeintoleranz", "ISO 2768-m"),
    ("scale", "Maßstab", "1:1"),
    ("sheet_size", "Blattgröße", ""),
    ("current_sheet", "Blattnummer", "1"),
    ("total_sheets", "Anzahl Blätter", "1"),
    ("model_name", "Modellname", "PRT0001"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Line { a: V2, b: V2 },
    Rect { a: V2, b: V2 },
    /// `halign` / `valign`: -1, 0, 1 (left/bottom … right/top)
    Text { pos: V2, text: String, h: f64, halign: i8, valign: i8 },
    /// symbol of the drawing's projection method
    Projection { pos: V2 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormatItem {
    pub shape: Shape,
    /// line width in mm
    #[serde(default = "thin")]
    pub w: f64,
}

fn thin() -> f64 {
    0.35
}

impl FormatItem {
    fn points(&self) -> Vec<V2> {
        match &self.shape {
            Shape::Line { a, b } | Shape::Rect { a, b } => vec![*a, *b],
            Shape::Text { pos, .. } | Shape::Projection { pos } => vec![*pos],
        }
    }

    fn map(&mut self, f: impl Fn(V2) -> V2) {
        match &mut self.shape {
            Shape::Line { a, b } | Shape::Rect { a, b } => (*a, *b) = (f(*a), f(*b)),
            Shape::Text { pos, .. } | Shape::Projection { pos } => *pos = f(*pos),
        }
    }

    pub fn shift(&mut self, d: V2) {
        self.map(|p| p + d);
    }

    fn rect(&self) -> Option<(V2, V2)> {
        match &self.shape {
            Shape::Rect { a, b } => Some((a.min(*b), a.max(*b))),
            _ => None,
        }
    }

    fn inside(&self, r: (V2, V2)) -> bool {
        self.points().iter().all(|p| p.x >= r.0.x - 0.01 && p.y >= r.0.y - 0.01 && p.x <= r.1.x + 0.01 && p.y <= r.1.y + 0.01)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetFormat {
    pub name: String,
    pub size: SheetSize,
    pub orient: Orientation,
    /// paper edge to frame: left, bottom, right, top
    pub margins: [f64; 4],
    /// letters and numbers along the border
    pub zones: bool,
    pub items: Vec<FormatItem>,
}

impl SheetFormat {
    /// Border and zones without anything inside.
    pub fn blank(name: &str, size: SheetSize, orient: Orientation) -> SheetFormat {
        SheetFormat { name: name.into(), size, orient, margins: [10.0; 4], zones: true, items: vec![] }
    }

    /// SolidWork's own format: the title block, 180 × 40 mm, in the lower right corner.
    pub fn standard(name: &str, size: SheetSize, orient: Orientation) -> SheetFormat {
        let mut f = Self::blank(name, size, orient);
        let (_, mx) = f.frame();
        let (t0, t1) = (V2::new(mx.x - 180.0, 10.0), V2::new(mx.x, 50.0));
        let (x, y) = (t0.x, t0.y);
        let rows = [y + 26.0, y + 13.0];
        let mut add = |shape, w| f.items.push(FormatItem { shape, w });
        add(Shape::Rect { a: t0, b: t1 }, 0.7);
        for r in rows {
            add(Shape::Line { a: V2::new(t0.x, r), b: V2::new(t1.x, r) }, 0.35);
        }
        let mut cell = |x0: f64, x1: f64, y0: f64, y1: f64, label: &str, value: &str, vh: f64| {
            add(Shape::Line { a: V2::new(x0, y0), b: V2::new(x0, y1) }, 0.35);
            add(Shape::Text { pos: V2::new(x0 + 1.5, y1 - 1.2), text: label.into(), h: 1.8, halign: -1, valign: 1 }, 0.35);
            if !value.is_empty() {
                add(Shape::Text { pos: V2::new((x0 + x1) * 0.5, (y0 + y1) * 0.5 - 1.2), text: value.into(), h: vh, halign: 0, valign: 0 }, 0.35);
            }
        };
        cell(x, x + 60.0, rows[0], t1.y, "FIRMA", "&company", 4.0);
        cell(x + 60.0, t1.x, rows[0], t1.y, "BENENNUNG", "&title", 5.0);
        cell(x, x + 60.0, rows[1], rows[0], "ZEICHNUNGSNR.", "&dwg_name", 3.5);
        cell(x + 60.0, x + 90.0, rows[1], rows[0], "MASSSTAB", "&scale", 3.5);
        cell(x + 90.0, x + 110.0, rows[1], rows[0], "FORMAT", "&sheet_size", 3.5);
        cell(x + 110.0, x + 145.0, rows[1], rows[0], "BLATT", "&current_sheet VON &total_sheets", 3.5);
        cell(x + 145.0, t1.x, rows[1], rows[0], "PROJEKTION", "", 3.5);
        cell(x, x + 60.0, y, rows[1], "GEZEICHNET", "&drawn_by", 3.5);
        cell(x + 60.0, x + 110.0, y, rows[1], "DATUM", "&date", 3.5);
        cell(x + 110.0, x + 145.0, y, rows[1], "WERKSTOFF", "&material", 3.0);
        cell(x + 145.0, t1.x, y, rows[1], "ALLGEMEINTOL.", "&general_tol", 2.6);
        add(Shape::Projection { pos: V2::new(x + 162.5, rows[1] + 5.0) }, 0.25);
        f
    }

    pub fn dims_mm(&self) -> (f64, f64) {
        let (w, h) = self.size.landscape();
        if self.orient == Orientation::Landscape { (w, h) } else { (h, w) }
    }

    /// Frame inside the border (min, max).
    pub fn frame(&self) -> (V2, V2) {
        let (w, h) = self.dims_mm();
        let [l, b, r, t] = self.margins;
        (V2::new(l, b), V2::new(w - r, h - t))
    }

    /// The box in the lower right corner of the frame, which views and tables stay clear of;
    /// without one the corner itself.
    pub fn title_block(&self) -> (V2, V2) {
        let (mn, mx) = self.frame();
        let corner = V2::new(mx.x, mn.y);
        let area = |r: &(V2, V2)| (r.1.x - r.0.x) * (r.1.y - r.0.y);
        self.items
            .iter()
            .filter_map(|i| i.rect())
            .filter(|r| (r.1.x - corner.x).abs() < 1.0 && (r.0.y - corner.y).abs() < 1.0 && (r.1.y - r.0.y) < (mx.y - mn.y) * 0.9)
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .unwrap_or((corner, corner))
    }

    /// Another paper size or border. What is drawn keeps its distance from the nearest corner
    /// of the frame; the title block and other boxes move as a whole.
    pub fn refit(&mut self, size: SheetSize, orient: Orientation, margins: [f64; 4]) {
        if (size, orient, margins) == (self.size, self.orient, self.margins) {
            return;
        }
        let old = self.frame();
        let title = self.title_block();
        // boxes that do not reach from one side of the frame to the other
        let boxes: Vec<(V2, V2)> = self
            .items
            .iter()
            .filter_map(|i| i.rect())
            .filter(|r| *r != title && !(r.0.x < old.0.x + 1.0 && r.1.x > old.1.x - 1.0) && !(r.0.y < old.0.y + 1.0 && r.1.y > old.1.y - 1.0))
            .collect();
        (self.size, self.orient, self.margins) = (size, orient, margins);
        let new = self.frame();
        let mid = (old.0 + old.1) * 0.5;
        let by = |p: V2| V2::new(if p.x > mid.x { new.1.x - old.1.x } else { new.0.x - old.0.x }, if p.y > mid.y { new.1.y - old.1.y } else { new.0.y - old.0.y });
        let area = |r: &(V2, V2)| (r.1.x - r.0.x) * (r.1.y - r.0.y);
        for i in &mut self.items {
            if title.0 != title.1 && i.inside(title) {
                i.shift(V2::new(new.1.x - old.1.x, new.0.y - old.0.y));
            } else if let Some(b) = boxes.iter().filter(|b| i.inside(**b)).max_by(|a, b| area(a).total_cmp(&area(b))) {
                i.shift(by((b.0 + b.1) * 0.5));
            } else {
                i.map(|p| p + by(p));
            }
        }
    }

    fn check(&self) -> Result<(), String> {
        let ok = |v: f64| v.is_finite() && v.abs() < 1e5;
        let (mn, mx) = self.frame();
        if !self.margins.iter().all(|m| ok(*m) && *m >= 0.0) || mx.x - mn.x < 20.0 || mx.y - mn.y < 20.0 {
            return Err("ungültiger Blattrand".into());
        }
        let items = self.items.iter().all(|i| {
            ok(i.w) && i.w >= 0.0 && i.points().iter().all(|p| ok(p.x) && ok(p.y)) && !matches!(&i.shape, Shape::Text { h, .. } if !ok(*h) || *h <= 0.0)
        });
        if items { Ok(()) } else { Err("ungültige Maße".into()) }
    }

    pub fn read(path: &Path) -> Result<SheetFormat, String> {
        let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let f: FormatFile = serde_json::from_str(&s).map_err(|e| format!("keine gültige .swfrm-Datei ({e})"))?;
        if f.solidwork != crate::filetypes::FORMAT {
            return Err(format!("die Datei ist eine .{}-Datei, keine .swfrm-Datei", f.solidwork));
        }
        if f.version > 1 {
            return Err(format!("die Datei stammt aus einer neueren SolidWork-Version (Format {})", f.version));
        }
        f.data.check()?;
        Ok(f.data)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let f = FormatFile { solidwork: crate::filetypes::FORMAT.into(), version: 1, data: self.clone() };
        let s = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
        super::fileio::write_atomic(path, s).map_err(|e| e.to_string())
    }
}

/// The same header as the other `.sw*` files (`app::toolfiles`).
#[derive(Serialize, Deserialize)]
struct FormatFile {
    solidwork: String,
    version: u32,
    data: SheetFormat,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_block_follows_the_corner_as_a_whole() {
        let mut f = SheetFormat::standard("F", SheetSize::A3, Orientation::Landscape);
        assert_eq!(f.title_block(), (V2::new(230.0, 10.0), V2::new(410.0, 50.0)));
        f.items.push(FormatItem { shape: Shape::Text { pos: V2::new(15.0, 280.0), text: "OBEN LINKS".into(), h: 3.5, halign: -1, valign: 0 }, w: 0.35 });
        f.items.push(FormatItem { shape: Shape::Line { a: V2::new(10.0, 270.0), b: V2::new(410.0, 270.0) }, w: 0.35 });
        let a3 = f.clone();
        for (size, orient) in [(SheetSize::A4, Orientation::Portrait), (SheetSize::A0, Orientation::Landscape), (SheetSize::A4, Orientation::Landscape)] {
            f.refit(size, orient, [20.0, 10.0, 10.0, 10.0]);
            // still SolidWork's title block, piece by piece
            let std = SheetFormat::standard("F", size, orient);
            assert_eq!(f.items[..std.items.len()], std.items[..], "{size:?}");
            let (mn, mx) = f.frame();
            let n = std.items.len();
            assert_eq!(f.items[n].points(), [V2::new(mn.x + 5.0, mx.y - 7.0)]);
            assert_eq!(f.items[n + 1].points(), [V2::new(mn.x, mx.y - 17.0), V2::new(mx.x, mx.y - 17.0)]);
        }
        f.refit(SheetSize::A3, Orientation::Landscape, [10.0; 4]);
        assert_eq!(f, a3);
        assert_eq!(SheetFormat::blank("B", SheetSize::A3, Orientation::Landscape).title_block(), (V2::new(410.0, 10.0), V2::new(410.0, 10.0)));
    }

    #[test]
    fn file_round_trip_and_wrong_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("firma.swfrm");
        let mut f = SheetFormat::standard("FIRMA", SheetSize::A3, Orientation::Landscape);
        f.write(&p).unwrap();
        assert_eq!(SheetFormat::read(&p).unwrap(), f);
        f.margins[0] = 500.0;
        f.write(&p).unwrap();
        assert!(SheetFormat::read(&p).is_err());
        std::fs::write(&p, r#"{"solidwork":"swmat","version":1,"data":{}}"#).unwrap();
        assert!(SheetFormat::read(&p).is_err());
    }
}
