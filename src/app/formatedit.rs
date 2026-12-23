//! Neu ▸ Format: the editor of drawing formats (`.swfrm`), and choosing one for a drawing.
use super::drawing::{format_prims, item_prims, text_width, Prim, Rgb, SELC};
use super::drawui::paint_prims;
use super::pagebar;
use super::ribbon::{self, theme};
use super::{icons::Icon, *};
use crate::model::drawing::{expand_note, NoteValues, Orientation, Projection, SheetSize};
use crate::model::sheetformat::{FormatItem, Shape, SheetFormat, FIELDS};
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, RichText, Sense, Stroke};
use std::path::Path;

/// The formats a drawing can choose from: those in the working directory and any used here.
#[derive(Default)]
pub struct FormatFiles {
    at: Option<std::time::Instant>,
    dir: PathBuf,
    used: Vec<PathBuf>,
    found: Vec<(String, SheetFormat)>,
}

impl FormatFiles {
    pub fn list(&mut self, dir: &Path) -> Vec<(String, SheetFormat)> {
        if self.at.is_none_or(|t| t.elapsed().as_secs() >= 3) || self.dir != dir {
            self.at = Some(std::time::Instant::now());
            self.dir = dir.to_path_buf();
            let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
            files.retain(|p| crate::filetypes::path_ext(p) == Some(crate::filetypes::FORMAT));
            for p in &self.used {
                if p.is_file() && !files.contains(p) {
                    files.push(p.clone());
                }
            }
            files.sort();
            self.found = files.iter().filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), SheetFormat::read(p).ok()?))).collect();
        }
        self.found.clone()
    }

    fn uses(&mut self, p: &Path) {
        if !self.used.iter().any(|q| q == p) {
            self.used.push(p.to_path_buf());
        }
        self.at = None;
    }
}

/// Choice of a drawing's Blattrahmen: SolidWork's own, a format file, or another file
/// (`from_file`). Returns what was picked.
pub(super) fn format_combo(ui: &mut egui::Ui, id: &str, cur: Option<&SheetFormat>, files: &[(String, SheetFormat)], from_file: &mut bool) -> Option<Option<SheetFormat>> {
    let mut pick = None;
    crate::app::dlgkit::list(id).width(190.0).selected_text(cur.map(|f| f.name.as_str()).unwrap_or("Standard")).show_ui(ui, |ui| {
        if ui.selectable_label(cur.is_none(), "Standard").clicked() {
            pick = Some(None);
        }
        for (name, f) in files {
            let label = format!("{}  ({})", name, f.size.name());
            if ui.selectable_label(cur.is_some_and(|c| c.name == f.name), label).clicked() {
                pick = Some(Some(f.clone()));
            }
        }
        if ui.selectable_label(false, "Aus Datei…").clicked() {
            *from_file = true;
        }
    });
    pick
}

#[derive(Clone, PartialEq, Debug)]
pub enum Tool {
    Select,
    Line,
    Rect,
    /// places this text
    Text(String),
    Projection,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// the selection, by the way since the last step
    Move(V2),
    /// a corner of the only selected line or box: x of b instead of a, y of b instead of a
    Corner(bool, bool),
}

pub struct FormatSession {
    pub data: SheetFormat,
    pub path: Option<PathBuf>,
    saved: SheetFormat,
    undo: Vec<SheetFormat>,
    redo: Vec<SheetFormat>,
    pub tool: Tool,
    pub sel: Vec<usize>,
    drag: Option<Drag>,
    from: Option<V2>,
    /// line width and text height of what is drawn next
    width: f64,
    height: f64,
    /// fields show an example instead of their name
    preview: bool,
    grid: bool,
    /// one undo step for a run of changes in the panel
    editing: bool,
    center: V2,
    zoom: f64,
    fit: bool,
}

const WIDTHS: [f64; 5] = [0.18, 0.25, 0.35, 0.5, 0.7];

impl FormatSession {
    pub fn new(data: SheetFormat, path: Option<PathBuf>) -> FormatSession {
        FormatSession {
            saved: data.clone(),
            data,
            path,
            undo: vec![],
            redo: vec![],
            tool: Tool::Select,
            sel: vec![],
            drag: None,
            from: None,
            width: 0.35,
            height: 3.5,
            preview: true,
            grid: true,
            editing: false,
            center: V2::ZERO,
            zoom: 1.0,
            fit: true,
        }
    }

    pub fn dirty(&self) -> bool {
        self.path.is_none() || self.data != self.saved
    }

    fn checkpoint(&mut self) {
        self.keep(self.data.clone());
    }

    fn keep(&mut self, before: SheetFormat) {
        self.undo.push(before);
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.data, d));
            self.stop();
        }
    }

    pub fn redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.data, d));
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.sel.clear();
        self.drag = None;
        self.from = None;
    }

    fn add(&mut self, shape: Shape) {
        self.checkpoint();
        let w = if matches!(shape, Shape::Projection { .. }) { 0.25 } else { self.width };
        self.data.items.push(FormatItem { shape, w });
        self.sel = vec![self.data.items.len() - 1];
    }

    pub fn delete(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.checkpoint();
        let sel = std::mem::take(&mut self.sel);
        let mut i = 0;
        self.data.items.retain(|_| {
            i += 1;
            !sel.contains(&(i - 1))
        });
    }

    fn shift(&mut self, d: V2) {
        for &i in &self.sel {
            self.data.items[i].shift(d);
        }
    }

    /// What a text shows here.
    fn shown(&self, text: &str) -> String {
        if !self.preview {
            return text.to_string();
        }
        let (vars, strs) = Default::default();
        let system = FIELDS.iter().map(|(n, _, ex)| (*n, if *n == "sheet_size" { self.data.size.name().to_string() } else { ex.to_string() })).collect();
        expand_note(text, &NoteValues { vars: &vars, strs: &strs, unit_factor: Default::default(), decimals: 2, system })
    }

    /// Box around an item.
    fn bounds(&self, i: &FormatItem) -> (V2, V2) {
        match &i.shape {
            Shape::Line { a, b } | Shape::Rect { a, b } => (a.min(*b), a.max(*b)),
            Shape::Projection { pos } => (*pos - V2::new(8.0, 3.0), *pos + V2::new(9.0, 3.0)),
            Shape::Text { pos, text, h, halign, valign } => {
                let t = self.shown(text);
                let w = t.lines().map(|l| text_width(l, *h)).fold(2.0, f64::max);
                let x = pos.x - w * (*halign as f64 + 1.0) * 0.5;
                let top = pos.y + h * (1.0 - *valign as f64) * 0.5;
                (V2::new(x, top - h - (t.lines().count().max(1) - 1) as f64 * h * 1.6), V2::new(x + w, top))
            }
        }
    }

    /// The item at `p`, texts before the lines around them.
    pub fn hit(&self, p: V2, tol: f64) -> Option<usize> {
        let dist = |i: &FormatItem| {
            let (lo, hi) = self.bounds(i);
            let seg = |a: V2, b: V2| {
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0);
                (p - a - (b - a) * t).length()
            };
            match &i.shape {
                Shape::Line { a, b } => seg(*a, *b),
                Shape::Rect { .. } => {
                    let (c, d) = (V2::new(hi.x, lo.y), V2::new(lo.x, hi.y));
                    seg(lo, c).min(seg(c, hi)).min(seg(hi, d)).min(seg(d, lo))
                }
                _ => (p - p.clamp(lo, hi)).length(),
            }
        };
        let near: Vec<(usize, f64)> = self.data.items.iter().enumerate().map(|(k, i)| (k, dist(i))).filter(|x| x.1 <= tol).collect();
        near.iter().min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map(|x| x.0)
    }

    /// Ends of lines and corners of boxes and of the frame.
    fn corners(&self) -> Vec<V2> {
        let (mn, mx) = self.data.frame();
        let mut v = vec![mn, mx, V2::new(mn.x, mx.y), V2::new(mx.x, mn.y)];
        for i in &self.data.items {
            match &i.shape {
                Shape::Line { a, b } => v.extend([*a, *b]),
                Shape::Rect { a, b } => v.extend([*a, *b, V2::new(a.x, b.y), V2::new(b.x, a.y)]),
                _ => {}
            }
        }
        v
    }

    /// Where a click at `p` draws: on a corner nearby, straight on from `from`, on the frame or
    /// a line, else on whole millimetres.
    pub fn snap(&self, p: V2, tol: f64, moving: Option<usize>) -> V2 {
        let corners = if moving.is_some() { vec![] } else { self.corners() };
        if let Some(c) = corners.iter().filter(|c| (**c - p).length() < tol).min_by(|a, b| (**a - p).length().total_cmp(&(**b - p).length())) {
            return *c;
        }
        let (mn, mx) = self.data.frame();
        let (mut xs, mut ys) = (vec![mn.x, mx.x], vec![mn.y, mx.y]);
        if let Some(f) = self.from {
            xs.push(f.x);
            ys.push(f.y);
        }
        for (k, i) in self.data.items.iter().enumerate() {
            match &i.shape {
                _ if Some(k) == moving => {}
                Shape::Line { a, b } if a.x == b.x => xs.push(a.x),
                Shape::Line { a, b } if a.y == b.y => ys.push(a.y),
                Shape::Rect { a, b } => {
                    xs.extend([a.x, b.x]);
                    ys.extend([a.y, b.y]);
                }
                _ => {}
            }
        }
        let on = |v: f64, to: &[f64]| {
            let near = to.iter().copied().filter(|t| (t - v).abs() < tol * 0.6).min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()));
            near.unwrap_or(if self.grid { v.round() } else { v })
        };
        V2::new(on(p.x, &xs), on(p.y, &ys))
    }

    /// A press at `p` with the drawing tools; a line or box needs two (or a drag).
    fn place(&mut self, p: V2) {
        match self.tool.clone() {
            Tool::Text(text) => {
                self.add(Shape::Text { pos: p, text, h: self.height, halign: -1, valign: 0 });
                self.tool = Tool::Select;
            }
            Tool::Projection => {
                self.add(Shape::Projection { pos: p });
                self.tool = Tool::Select;
            }
            Tool::Line | Tool::Rect => match self.from.take() {
                Some(a) if (a - p).length() > 0.1 => self.add(if self.tool == Tool::Line { Shape::Line { a, b: p } } else { Shape::Rect { a, b: p } }),
                Some(_) => {}
                None => self.from = Some(p),
            },
            Tool::Select => {}
        }
    }

    fn handles(&self) -> Vec<(V2, Drag)> {
        let [i] = self.sel[..] else { return vec![] };
        match &self.data.items[i].shape {
            Shape::Line { a, b } => vec![(*a, Drag::Corner(false, false)), (*b, Drag::Corner(true, true))],
            Shape::Rect { a, b } => [(false, false), (true, true), (false, true), (true, false)]
                .iter()
                .map(|&(x, y)| (V2::new(if x { b.x } else { a.x }, if y { b.y } else { a.y }), Drag::Corner(x, y)))
                .collect(),
            _ => vec![],
        }
    }

    fn drag_to(&mut self, p: V2, tol: f64) {
        match self.drag {
            Some(Drag::Move(last)) => {
                let d = if self.grid { (p - last).round() } else { p - last };
                if d != V2::ZERO {
                    self.shift(d);
                    self.drag = Some(Drag::Move(last + d));
                }
            }
            Some(Drag::Corner(x, y)) => {
                let i = self.sel[0];
                let q = self.snap(p, tol, Some(i));
                if let Shape::Line { a, b } | Shape::Rect { a, b } = &mut self.data.items[i].shape {
                    *(if x { &mut b.x } else { &mut a.x }) = q.x;
                    *(if y { &mut b.y } else { &mut a.y }) = q.y;
                }
            }
            None => {}
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let was = self.tool.clone();
        for (t, icon, label, tip) in [
            (Tool::Select, Icon::SkSelect, "Auswählen", "Anklicken, verschieben, an den Enden ziehen; mit ⇧ mehrere"),
            (Tool::Line, Icon::SkLine, "Linie", "Zwei Punkte anklicken oder ziehen"),
            (Tool::Rect, Icon::SkRect, "Rechteck", "Zwei Ecken anklicken oder ziehen"),
        ] {
            if ribbon::small(ui, icon, label, true, self.tool == t).on_hover_text(tip).clicked() {
                self.tool = t;
            }
        }
        let own = matches!(&self.tool, Tool::Text(t) if !t.starts_with('&'));
        if ribbon::small(ui, Icon::SkText, "Text", true, own).on_hover_text("Fester Text; rechts eintippen").clicked() {
            self.tool = Tool::Text("TEXT".into());
        }
        let field = match &self.tool {
            Tool::Text(t) => FIELDS.iter().find(|f| t.strip_prefix('&') == Some(f.0)).map(|f| f.1),
            _ => None,
        };
        crate::app::dlgkit::list("format_field").width(130.0).height(330.0).selected_text(field.unwrap_or("Feld einfügen")).show_ui(ui, |ui| {
            for (name, label, _) in FIELDS {
                if ui.selectable_label(field == Some(label), *label).clicked() {
                    self.tool = Tool::Text(format!("&{name}"));
                }
            }
        })
        .response
        .on_hover_text("Ein Feld wird in jeder Zeichnung mit deren Wert gefüllt");
        if ribbon::small(ui, Icon::ProjView, "Projektionssymbol", true, self.tool == Tool::Projection).clicked() {
            self.tool = Tool::Projection;
        }
        if was != self.tool {
            self.from = None;
            if self.tool != Tool::Select {
                self.sel.clear();
            }
        }
        ui.separator();
        if ribbon::icon_button(ui, Icon::Undo, "Rückgängig", !self.undo.is_empty(), false, 22.0).clicked() {
            self.undo();
        }
        if ribbon::icon_button(ui, Icon::Redo, "Wiederholen", !self.redo.is_empty(), false, 22.0).clicked() {
            self.redo();
        }
        if ribbon::icon_button(ui, Icon::Refit, "Einpassen", true, false, 22.0).clicked() {
            self.fit = true;
        }
        ui.separator();
        crate::app::dlgkit::check(ui, &mut self.preview, "Beispielwerte").on_hover_text("Aus: die Namen der Felder zeigen");
        crate::app::dlgkit::check(ui, &mut self.grid, "Raster 1 mm");
    }

    /// Sheet and selection, on the right.
    fn panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Blatt").strong());
        let f = &mut self.data;
        let (mut size, mut orient, mut margins) = (f.size, f.orient, f.margins);
        egui::Grid::new("format_sheet").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(140.0));
            ui.end_row();
            ui.label("Größe");
            crate::app::dlgkit::list("format_size").width(140.0).selected_text(size.name()).show_ui(ui, |ui| {
                for s in SheetSize::ALL {
                    ui.selectable_value(&mut size, s, s.name());
                }
            });
            ui.end_row();
            ui.label("Lage");
            ui.horizontal(|ui| {
                crate::app::dlgkit::choice_value(ui, &mut orient, Orientation::Landscape, "Quer");
                crate::app::dlgkit::choice_value(ui, &mut orient, Orientation::Portrait, "Hoch");
            });
            ui.end_row();
            for (k, label) in ["Rand links", "Rand unten", "Rand rechts", "Rand oben"].into_iter().enumerate() {
                ui.label(label);
                ui.add(egui::DragValue::new(&mut margins[k]).range(0.0..=60.0).speed(0.2).max_decimals(1).suffix(" mm"));
                ui.end_row();
            }
        });
        if (size, orient, margins) != (f.size, f.orient, f.margins) {
            self.fit |= (size, orient) != (f.size, f.orient);
            f.refit(size, orient, margins);
        }
        crate::app::dlgkit::check(ui, &mut f.zones, "Felder am Rand (1, 2 … A, B …)");
        ui.add_space(6.0);
        ui.separator();
        let [k] = self.sel[..] else {
            ui.label(RichText::new(if self.sel.is_empty() { "Auswahl" } else { "Mehrere ausgewählt" }).strong());
            if self.sel.is_empty() {
                ui.label(RichText::new("Text, Linie oder Rechteck anklicken, um es zu ändern.").size(11.5));
                ui.horizontal(|ui| {
                    ui.label("Neue Linien");
                    width_combo(ui, &mut self.width);
                });
                ui.horizontal(|ui| {
                    ui.label("Neue Texte");
                    ui.add(egui::DragValue::new(&mut self.height).range(1.0..=50.0).speed(0.1).max_decimals(1).suffix(" mm"));
                });
            } else if ui.button("Löschen").clicked() {
                self.delete();
            }
            return;
        };
        let item = &mut self.data.items[k];
        let title = match &item.shape {
            Shape::Line { .. } => "Linie",
            Shape::Rect { .. } => "Rechteck",
            Shape::Text { .. } => "Text",
            Shape::Projection { .. } => "Projektionssymbol",
        };
        ui.label(RichText::new(title).strong());
        let mm = |ui: &mut egui::Ui, v: &mut f64| {
            ui.add(egui::DragValue::new(v).range(-2000.0..=2000.0).speed(0.2).max_decimals(2));
        };
        let point = |ui: &mut egui::Ui, label: &str, p: &mut V2| {
            ui.label(label);
            ui.horizontal(|ui| {
                mm(ui, &mut p.x);
                mm(ui, &mut p.y);
            });
            ui.end_row();
        };
        if let Shape::Text { text, .. } = &mut item.shape {
            ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
            crate::app::dlgkit::list("format_insert").width(180.0).height(330.0).selected_text("Feld anhängen").show_ui(ui, |ui| {
                for (name, label, _) in FIELDS {
                    if ui.selectable_label(false, *label).clicked() {
                        if !text.is_empty() && !text.ends_with([' ', '\n']) {
                            text.push(' ');
                        }
                        *text += &format!("&{name}");
                    }
                }
            });
            ui.label(RichText::new("&NAME zeigt auch einen Parameter des Modells.").size(11.0));
        }
        egui::Grid::new("format_item").min_row_height(20.0).num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| match &mut item.shape {
            Shape::Line { a, b } => {
                point(ui, "Anfang", a);
                point(ui, "Ende", b);
            }
            Shape::Rect { a, b } => {
                point(ui, "Ecke 1", a);
                point(ui, "Ecke 2", b);
            }
            Shape::Projection { pos } => point(ui, "Lage", pos),
            Shape::Text { pos, h, halign, valign, .. } => {
                point(ui, "Lage", pos);
                ui.label("Höhe");
                ui.add(egui::DragValue::new(h).range(0.5..=100.0).speed(0.1).max_decimals(1).suffix(" mm"));
                ui.end_row();
                for (label, v, names) in [("Bündig", halign, ["Links", "Mitte", "Rechts"]), ("", valign, ["Unten", "Mitte", "Oben"])] {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        for (j, n) in names.into_iter().enumerate() {
                            ui.selectable_value(v, j as i8 - 1, n);
                        }
                    });
                    ui.end_row();
                }
            }
        });
        if !matches!(item.shape, Shape::Text { .. }) {
            ui.horizontal(|ui| {
                ui.label("Strichstärke");
                width_combo(ui, &mut item.w);
            });
        }
        ui.add_space(4.0);
        if ui.button("Löschen").clicked() {
            self.delete();
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, modal: bool) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let (w, h) = self.data.dims_mm();
        if self.fit {
            self.zoom = (rect.width() as f64 / w).min(rect.height() as f64 / h) * 0.93;
            self.center = V2::new(w, h) * 0.5;
            self.fit = false;
        }
        let to_mm = |c: V2, z: f64, p: Pos2| V2::new(c.x + (p.x - rect.center().x) as f64 / z, c.y - (p.y - rect.center().y) as f64 / z);
        let (shift, middle, right, press, release) =
            ui.input(|i| (i.modifiers.shift, i.pointer.middle_down(), i.pointer.secondary_down(), i.pointer.primary_pressed(), i.pointer.primary_released()));
        let (by, k, at) = navinput::read(ui, &resp, navinput::View::Flat { follows: true }, true).flat(rect);
        if k != 1.0 {
            let before = to_mm(self.center, self.zoom, at);
            self.zoom = (self.zoom * k as f64).clamp(0.05, 80.0);
            self.center += before - to_mm(self.center, self.zoom, at);
        }
        self.center -= V2::new(by.x as f64, -by.y as f64) / self.zoom;
        let (c, z) = (self.center, self.zoom);
        let to_s = move |p: V2| pos2(rect.center().x + ((p.x - c.x) * z) as f32, rect.center().y - ((p.y - c.y) * z) as f32);
        let tol = 7.0 / z;
        let mouse = resp.hover_pos().or(resp.interact_pointer_pos()).map(|p| to_mm(c, z, p));
        if let Some(p) = mouse.filter(|_| !modal && !middle && !right) {
            let q = self.snap(p, tol, None);
            if press && resp.is_pointer_button_down_on() {
                if self.tool != Tool::Select {
                    self.place(q);
                } else if let Some((_, d)) = self.handles().into_iter().find(|(a, _)| (*a - p).length() < tol) {
                    self.checkpoint();
                    self.drag = Some(d);
                } else {
                    match self.hit(p, tol) {
                        Some(i) if shift => match self.sel.iter().position(|s| *s == i) {
                            Some(k) => drop(self.sel.remove(k)),
                            None => self.sel.push(i),
                        },
                        Some(i) => {
                            if !self.sel.contains(&i) {
                                self.sel = vec![i];
                            }
                            self.checkpoint();
                            self.drag = Some(Drag::Move(p));
                        }
                        None if !shift => self.sel.clear(),
                        None => {}
                    }
                }
            } else if self.drag.is_some() {
                self.drag_to(p, tol);
            } else if release && self.from.is_some_and(|a| (a - q).length() > 2.0 * tol) && resp.drag_stopped() {
                // drawn by dragging
                self.place(q);
            }
        }
        if release && self.drag.take().is_some() && self.undo.last() == Some(&self.data) {
            // only clicked
            self.undo.pop();
        }
        // ---- drawing
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_rgb(158, 168, 182));
        let paper = Rect::from_two_pos(to_s(V2::new(0.0, h)), to_s(V2::new(w, 0.0)));
        painter.rect_filled(paper.translate(vec2(4.0, 4.0)), 0.0, Color32::from_black_alpha(60));
        painter.rect_filled(paper, 0.0, Color32::WHITE);
        let shown = |t: &str| self.shown(t);
        let mut prims: Vec<Prim> = vec![];
        format_prims(&self.data, Projection::First, &shown, &mut prims);
        let hover: Rgb = [230, 126, 34];
        let over = mouse.filter(|_| self.tool == Tool::Select && self.drag.is_none() && !modal).and_then(|p| self.hit(p, tol)).filter(|i| !self.sel.contains(i));
        for (i, colour) in over.map(|i| (i, hover)).into_iter().chain(self.sel.iter().map(|i| (*i, SELC))) {
            item_prims(&self.data.items[i], Projection::First, &shown, colour, &mut prims);
        }
        if let Some(p) = mouse.filter(|_| self.tool != Tool::Select && !modal) {
            let q = self.snap(p, tol, None);
            let shape = match (&self.tool, self.from) {
                (Tool::Line, Some(a)) => Some(Shape::Line { a, b: q }),
                (Tool::Rect, Some(a)) => Some(Shape::Rect { a, b: q }),
                (Tool::Text(t), _) => Some(Shape::Text { pos: q, text: t.clone(), h: self.height, halign: -1, valign: 0 }),
                (Tool::Projection, _) => Some(Shape::Projection { pos: q }),
                _ => None,
            };
            if let Some(shape) = shape {
                item_prims(&FormatItem { shape, w: self.width }, Projection::First, &shown, hover, &mut prims);
            }
            paint_prims(&painter, &prims, &to_s, z);
            painter.circle_stroke(to_s(q), 4.0, Stroke::new(1.2_f32, Color32::from_rgb(20, 110, 200)));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else {
            paint_prims(&painter, &prims, &to_s, z);
        }
        for (p, _) in self.handles() {
            painter.rect_filled(Rect::from_center_size(to_s(p), vec2(7.0, 7.0)), 1.0, Color32::from_rgb(SELC[0], SELC[1], SELC[2]));
        }
    }
}

fn width_combo(ui: &mut egui::Ui, w: &mut f64) {
    crate::app::dlgkit::list("format_width").width(80.0).selected_text(format!("{w} mm")).show_ui(ui, |ui| {
        for v in WIDTHS {
            ui.selectable_value(w, v, format!("{v} mm"));
        }
    });
}

impl App {
    /// Idee, Notizbuch or Format fills the window.
    pub fn page_open(&self) -> bool {
        self.idea.is_some() || self.format.is_some()
    }

    pub(super) fn close_pages(&mut self) {
        self.idea = None;
        self.format = None;
    }

    /// Neu ▸ Format: starts with SolidWork's title block (or an empty border).
    pub fn new_format(&mut self, name: &str, blank: bool) {
        self.new_part_named(name);
        let make = if blank { SheetFormat::blank } else { SheetFormat::standard };
        self.format = Some(FormatSession::new(make(name, SheetSize::A3, Orientation::Landscape), None));
        self.messages.clear();
    }

    pub fn load_format(&mut self, path: PathBuf) {
        match SheetFormat::read(&path) {
            Ok(f) => {
                self.new_part_named(&f.name);
                self.format = Some(FormatSession::new(f, Some(path.clone())));
                self.messages.clear();
                self.add_recent(&path);
            }
            Err(e) => self.say(format!("Format konnte nicht geöffnet werden: {e}"), MsgKind::Error),
        }
    }

    pub fn save_format(&mut self, save_as: bool) {
        let Some(f) = &self.format else { return };
        let (cur, file) = (f.path.clone(), format!("{}.{}", f.data.name.trim().to_lowercase().replace(['/', '\\', ':'], "_"), crate::filetypes::FORMAT));
        if let Some(p) = self.save_target(cur.as_ref(), save_as, &file, super::creo::SaveKind::Format) {
            self.save_format_to(p);
        }
    }

    pub fn save_format_to(&mut self, p: PathBuf) {
        let Some(f) = &mut self.format else { return };
        match f.data.write(&p) {
            Ok(()) => {
                f.saved = f.data.clone();
                f.path = Some(p.clone());
                self.say(format!("{} gespeichert.", p.display()), MsgKind::Success);
                self.format_files.uses(&p);
                self.add_recent(&p);
            }
            Err(e) => self.say(format!("Speichern fehlgeschlagen: {e}"), MsgKind::Error),
        }
    }

    /// Asks for a format file, then hands it to `then`.
    pub(super) fn pick_format(&mut self, then: impl FnOnce(&mut App, SheetFormat) + 'static) {
        let dir = self.work_dir.clone();
        self.pick(super::creo::PickMode::Open, "Blattrahmen wählen", "SolidWork-Format (.swfrm)", &[crate::filetypes::FORMAT], Some(dir), "", |app, p| match SheetFormat::read(&p) {
            Ok(f) => {
                app.format_files.uses(&p);
                then(app, f);
            }
            Err(e) => app.say(format!("Format konnte nicht gelesen werden: {e}"), MsgKind::Error),
        });
    }

    pub fn format_frame(&mut self, ctx: &egui::Context) {
        let modal = self.new_dialog.is_some() || self.creo.browser.is_some() || !self.questions.is_empty();
        let keys = !modal && !ctx.wants_keyboard_input();
        let Some(f) = self.format.as_mut() else { return };
        let page = pagebar::Page { name: &f.data.name, kind: "Format", icon: Icon::TitleBlock, dirty: f.dirty(), keys };
        let act = pagebar::show(ctx, &mut self.brand_icon, &mut self.window_title, page);
        if act.undo {
            f.undo();
        }
        if act.redo {
            f.redo();
        }
        if keys {
            use egui::Key;
            let (del, esc, all, step) = ctx.input(|i| {
                let d = if i.modifiers.shift { 5.0 } else { 1.0 };
                let k = |a, b| i.num_presses(a) as f64 - i.num_presses(b) as f64;
                (
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                    i.key_pressed(Key::Escape),
                    i.modifiers.command && i.key_pressed(Key::A),
                    V2::new(k(Key::ArrowRight, Key::ArrowLeft), k(Key::ArrowUp, Key::ArrowDown)) * d,
                )
            });
            if del {
                f.delete();
            }
            if esc {
                f.stop();
                f.tool = Tool::Select;
            }
            if all {
                f.tool = Tool::Select;
                f.sel = (0..f.data.items.len()).collect();
            }
            if step != V2::ZERO && !f.sel.is_empty() {
                f.checkpoint();
                f.shift(step);
            }
        }
        egui::TopBottomPanel::top("format_tools")
            .exact_height(42.0)
            .frame(egui::Frame::NONE.fill(theme::RIB_TOP).inner_margin(egui::Margin::symmetric(10, 0)))
            .show(ctx, |ui| ui.horizontal_centered(|ui| f.toolbar(ui)));
        egui::TopBottomPanel::bottom("format_status").exact_height(28.0).frame(egui::Frame::NONE.fill(theme::STATUS_BG).inner_margin(egui::Margin::symmetric(12, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(match (&f.tool, f.from) {
                    (Tool::Line, None) => "Linie: Anfang anklicken.",
                    (Tool::Line, _) => "Linie: Ende anklicken.",
                    (Tool::Rect, None) => "Rechteck: erste Ecke anklicken.",
                    (Tool::Rect, _) => "Rechteck: gegenüberliegende Ecke anklicken.",
                    (Tool::Text(_) | Tool::Projection, _) => "Anklicken, wo es stehen soll.",
                    _ => "Dieses Format wird in der Zeichnung unter „Blattrahmen“ gewählt.",
                });
                if f.tool != Tool::Select {
                    ui.weak("Esc beendet das Werkzeug");
                }
                if let Some(m) = self.messages.last() {
                    ui.separator();
                    ui.colored_label(if m.kind == MsgKind::Error { Color32::DARK_RED } else { theme::TEXT }, &m.text);
                }
            });
        });
        let before = f.data.clone();
        egui::SidePanel::right("format_panel").exact_width(250.0).frame(egui::Frame::NONE.fill(theme::PANEL_BG).inner_margin(10.0)).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| f.panel(ui));
        });
        if f.data != before && f.undo.last() != Some(&before) {
            if !f.editing {
                f.keep(before);
            }
            f.editing = true;
        }
        if !ctx.wants_keyboard_input() && !ctx.input(|i| i.pointer.any_down()) {
            f.editing = false;
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| f.canvas(ui, modal));
        if act.save {
            self.save_format(act.save_as);
        }
        self.page_actions(act);
        self.new_dialogs(ctx);
    }

    /// What opens over a page: the explorer and its questions.
    pub(super) fn page_dialogs(&mut self, ctx: &egui::Context) {
        self.open_dialog_ui(ctx);
        self.creo_file_ui(ctx);
        self.file_browser_ui(ctx);
        self.name_dialog_ui(ctx);
        super::ui::hand_cursor(ctx);
        self.demo_tick(ctx);
    }

    /// Neu, Öffnen and Schließen of a page.
    pub(super) fn page_actions(&mut self, act: pagebar::Actions) {
        if act.close {
            self.discard_then(|app| app.go_home());
        }
        if act.new {
            self.confirm_new();
        }
        if act.open {
            let dir = self.work_dir.clone();
            let exts = [crate::filetypes::NOTEBOOK, "prti", crate::filetypes::FORMAT];
            self.pick(super::creo::PickMode::Open, "Öffnen", "Notizbuch, Idee, Format (.swnote, .prti, .swfrm)", &exts, Some(dir), "", |app, p| app.open_file(p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::drawing::Prim;

    fn button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    fn run(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0)));
        let _ = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| app.format_frame(ctx));
    }

    /// Screen position of a sheet point (the canvas lies between the bars and the panel).
    fn click(app: &mut App, ctx: &egui::Context, p: V2) {
        run(app, ctx, vec![]);
        let f = app.format.as_ref().unwrap();
        let r = ctx.available_rect();
        let s = pos2(r.center().x + ((p.x - f.center.x) * f.zoom) as f32, r.center().y - ((p.y - f.center.y) * f.zoom) as f32);
        run(app, ctx, vec![egui::Event::PointerMoved(s)]);
        run(app, ctx, vec![button(s, true)]);
        run(app, ctx, vec![button(s, false)]);
    }

    #[test]
    fn draw_a_format_save_it_and_open_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.work_dir = dir.path().into();
        app.new_format("FIRMA", true);
        app.format.as_mut().unwrap().tool = Tool::Line;
        click(&mut app, &ctx, V2::new(100.0, 100.0));
        click(&mut app, &ctx, V2::new(200.0, 100.0));
        let f = app.format.as_mut().unwrap();
        assert_eq!(f.data.items.len(), 1);
        let Shape::Line { a, b } = &f.data.items[0].shape else { panic!() };
        assert!((*a - V2::new(100.0, 100.0)).length() < 1.5 && (*b - V2::new(200.0, 100.0)).length() < 1.5, "{a:?} {b:?}");
        f.stop();
        f.tool = Tool::Text("&title".into());
        click(&mut app, &ctx, V2::new(150.0, 150.0));
        let f = app.format.as_mut().unwrap();
        assert_eq!(f.data.items.len(), 2);
        f.undo();
        assert_eq!(f.data.items.len(), 1);
        f.redo();
        assert_eq!(f.data.items.len(), 2);
        // chosen with the mouse and deleted with the keyboard
        f.stop();
        f.tool = Tool::Select;
        click(&mut app, &ctx, V2::new(130.0, 100.0));
        assert_eq!(app.format.as_ref().unwrap().sel, [0]);
        let del = egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        run(&mut app, &ctx, vec![del]);
        assert_eq!(app.format.as_ref().unwrap().data.items.len(), 1);
        assert!(app.format.as_ref().unwrap().dirty());
        app.save_format(false);
        let p = dir.path().join("firma.swfrm");
        assert!(p.is_file() && !app.format.as_ref().unwrap().dirty());
        let made = app.format.as_ref().unwrap().data.clone();
        app.load_now(p);
        assert_eq!(app.format.as_ref().unwrap().data, made);
        assert!(!app.format.as_ref().unwrap().dirty());
        app.new_part();
        assert!(app.format.is_none());
        // and it is offered to drawings
        assert!(app.format_files.list(dir.path()).iter().any(|f| f.1 == made));
    }

    fn drawing(app: &mut App, format: Option<SheetFormat>) {
        app.new_drawing(&crate::app::drawui::NewDrawing {
            format,
            name: "D1".into(),
            size: SheetSize::A3,
            orient: Orientation::Landscape,
            template: false,
            projection: crate::model::drawing::Projection::First,
        });
    }

    fn texts(app: &mut App) -> Vec<String> {
        app.sheet_scene(0, &[]).0.into_iter().filter_map(|p| if let Prim::Text { text, .. } = p { Some(text) } else { None }).collect()
    }

    #[test]
    fn a_drawing_fills_in_its_format_and_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(None);
        app.data = crate::app::demo::bracket();
        app.regenerate(false);
        let mut f = SheetFormat::blank("FIRMA", SheetSize::A3, Orientation::Landscape);
        f.items.push(FormatItem { shape: Shape::Text { pos: V2::new(50.0, 50.0), text: "Teil: &title / &sheet_size".into(), h: 3.5, halign: -1, valign: 0 }, w: 0.35 });
        drawing(&mut app, Some(f.clone()));
        app.drw.as_mut().unwrap().data.title = "HALTER".into();
        assert!(texts(&mut app).contains(&"Teil: HALTER / A3".to_string()));
        assert!(!texts(&mut app).contains(&"BENENNUNG".to_string()));
        let p = dir.path().join("d1.swdrw");
        app.save_drawing_to(p.clone());
        app.close_drawing();
        app.load_drawing(p);
        assert_eq!(app.drw.as_ref().unwrap().data.sheets[0].format.as_ref(), Some(&f));
        assert!(texts(&mut app).contains(&"Teil: HALTER / A3".to_string()));
        // without one: SolidWork's title block
        app.close_drawing();
        drawing(&mut app, None);
        assert!(texts(&mut app).contains(&"BENENNUNG".to_string()));
    }

    #[test]
    fn values_typed_in_the_drawing_properties_stay() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        drawing(&mut app, None);
        app.drw.as_mut().unwrap().props = true;
        let frame = |app: &mut App, events| {
            let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0)));
            let _ = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| app.props_dialog_ui(ctx));
        };
        frame(&mut app, vec![]);
        app.drw.as_mut().unwrap().props_draft.as_mut().unwrap().company = "WINKLER".into();
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        let d = app.drw.as_ref().unwrap();
        assert_eq!(d.props_draft.as_ref().unwrap().company, "WINKLER");
        assert_ne!(d.data.company, "WINKLER", "only OK takes it over");
    }
}
