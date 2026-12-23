//! Notizbuch (`.swnote`): several idea pages in one file, typed notes, and a table of
//! parameters that parts take over.
use super::*;
use crate::model::features::{ModelData, ParamType, Parameter};
use egui::{FontId, Rect, RichText};

/// Typed text on a page; `min` is its upper left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteText {
    pub min: [f32; 2],
    /// where lines wrap
    pub width: f32,
    pub size: f32,
    #[serde(default)]
    pub color: [u8; 3],
    pub text: String,
}

impl NoteText {
    /// Roughly how far down the page it reaches.
    pub(super) fn height(&self) -> f32 {
        let per_line = (self.width / (self.size * 0.52)).max(1.0);
        let lines: f32 = self.text.split('\n').map(|l| (l.chars().count() as f32 / per_line).ceil().max(1.0)).sum();
        lines * self.size * 1.3
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BookPage {
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    strokes: Vec<PencilStroke>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    images: Vec<PlacedImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    texts: Vec<NoteText>,
}

/// What a notebook has besides the page in view, whose contents are in the `IdeaFile` itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// the page in view
    pub page: usize,
    pub pages: Vec<BookPage>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
}

pub(super) const FORMAT: &str = "SolidWork Notizbuch";
const SIZES: [(&str, f32); 4] = [("Klein", 20.0), ("Normal", 28.0), ("Groß", 42.0), ("Überschrift", 64.0)];

impl IdeaFile {
    pub fn new_notebook(name: &str) -> IdeaFile {
        let pages = vec![BookPage { title: "Seite 1".into(), ..Default::default() }];
        IdeaFile { format: FORMAT.into(), book: Some(Book { pages, ..Default::default() }), ..IdeaFile::new(name) }
    }

    /// Exchanges the contents in view with those kept for page `i`.
    fn swap(&mut self, i: usize) {
        let Some(p) = self.book.as_mut().and_then(|b| b.pages.get_mut(i)) else { return };
        std::mem::swap(&mut self.strokes, &mut p.strokes);
        std::mem::swap(&mut self.images, &mut p.images);
        std::mem::swap(&mut self.texts, &mut p.texts);
    }

    pub fn turn_to(&mut self, i: usize) {
        let Some(b) = &self.book else { return };
        let old = b.page;
        if i >= b.pages.len() || i == old {
            return;
        }
        self.swap(old);
        self.swap(i);
        self.book.as_mut().unwrap().page = i;
    }

    pub fn add_page(&mut self) {
        let Some(b) = &mut self.book else { return };
        let at = b.page + 1;
        let title = (b.pages.len() + 1..).map(|n| format!("Seite {n}")).find(|t| b.pages.iter().all(|p| p.title != *t)).unwrap_or_default();
        b.pages.insert(at, BookPage { title, ..Default::default() });
        self.turn_to(at);
    }

    /// Removes the page in view; the last one stays.
    pub fn remove_page(&mut self) {
        let Some(b) = &self.book else { return };
        let (at, n) = (b.page, b.pages.len());
        if n < 2 {
            return;
        }
        let to = if at + 1 < n { at + 1 } else { at - 1 };
        self.turn_to(to);
        let b = self.book.as_mut().unwrap();
        b.pages.remove(at);
        b.page = to.min(at);
    }

    /// The page in view has nothing on it.
    fn page_empty(&self) -> bool {
        self.strokes.is_empty() && self.images.is_empty() && self.texts.is_empty()
    }

    pub(super) fn check(&self) -> Result<(), String> {
        check_page(&self.strokes, &self.images, &self.texts)?;
        if let Some(b) = &self.book {
            if b.page >= b.pages.len() {
                return Err("Das Notizbuch hat keine Seiten.".into());
            }
            for p in &b.pages {
                check_page(&p.strokes, &p.images, &p.texts)?;
            }
        }
        Ok(())
    }
}

fn check_page(strokes: &[PencilStroke], images: &[PlacedImage], texts: &[NoteText]) -> Result<(), String> {
    let on_page = |p: &[f32; 2]| (0..2).all(|i| p[i].is_finite() && (0.0..=PAGE[i]).contains(&p[i]));
    if strokes.iter().any(|s| !s.width.is_finite() || !(0.1..=100.0).contains(&s.width)) {
        return Err("Ungültige Strichbreite.".into());
    }
    if strokes.iter().flat_map(|s| &s.points).any(|p| !on_page(p)) {
        return Err("Die Datei enthält ungültige Stiftpositionen.".into());
    }
    if texts.iter().any(|t| !on_page(&t.min) || !(1.0..=500.0).contains(&t.size) || !(1.0..=PAGE[0]).contains(&t.width)) {
        return Err("Die Datei enthält ungültige Textpositionen.".into());
    }
    for image in images {
        if (0..2).any(|i| !image.min[i].is_finite() || !image.size[i].is_finite() || image.min[i] < -0.001 || image.size[i] <= 0.0 || image.min[i] + image.size[i] > PAGE[i] + 0.001) {
            return Err("Ungültige Bildposition.".into());
        }
        placement::pixels(&image.png)?;
    }
    Ok(())
}

/// The value of each parameter as shown in the table, and what is wrong.
pub(super) fn evaluate(params: &[Parameter]) -> (Vec<String>, Vec<String>) {
    let mut d = ModelData::new_part_template("N");
    d.relations.clear();
    d.parameters = params.to_vec();
    let e = d.evaluate_all();
    let shown = params
        .iter()
        .map(|p| {
            let name = p.name.to_uppercase();
            if let Some(s) = e.strings.get(&name) {
                return s.clone();
            }
            let unit = crate::eng::units::to_model(&p.unit).map(|u| u.0).unwrap_or(1.0);
            match e.vars.get(&name) {
                Some(v) if p.kind == ParamType::YesNo => if *v != 0.0 { "Ja" } else { "Nein" }.into(),
                Some(v) => crate::model::drawing::fmt_trim(v / if p.unit.trim().is_empty() { 1.0 } else { unit }, 4),
                None => "–".into(),
            }
        })
        .collect();
    (shown, e.errors)
}

/// A name relations can use.
fn valid_name(n: &str) -> bool {
    n.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && n.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Puts the parameters of a notebook among `list`: those of the same name get its value.
/// (new ones, changed ones, names left out)
pub fn merge_parameters(list: &mut Vec<Parameter>, from: &[Parameter]) -> (usize, usize, Vec<String>) {
    let (mut new, mut changed, mut left) = (0, 0, vec![]);
    for p in from {
        if !valid_name(&p.name) {
            left.push(p.name.clone());
            continue;
        }
        match list.iter_mut().find(|q| q.name.eq_ignore_ascii_case(&p.name)) {
            Some(q) => {
                let note = if p.note.is_empty() { q.note.clone() } else { p.note.clone() };
                let with = Parameter { name: q.name.clone(), note, ..p.clone() };
                if *q != with {
                    *q = with;
                    changed += 1;
                }
            }
            None => {
                list.push(p.clone());
                new += 1;
            }
        }
    }
    (new, changed, left)
}

pub(super) fn text_font(size: f32, scale: f32) -> FontId {
    FontId::proportional((size * scale).max(1.0))
}

impl IdeaSession {
    /// The box of a text on the screen.
    fn text_rect(&self, painter: &egui::Painter, t: &NoteText, page: Rect, scale: f32) -> (Rect, Arc<egui::Galley>) {
        let color = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
        let g = painter.layout(t.text.clone(), text_font(t.size, scale), color, t.width * scale);
        (Rect::from_min_size(page.min + vec2(t.min[0], t.min[1]) * scale, g.size()), g)
    }

    /// Ends typing; a text left empty goes away.
    pub(super) fn end_text(&mut self) {
        if let Some(i) = self.editing.take() {
            if self.data.texts.get(i).is_some_and(|t| t.text.trim().is_empty()) {
                self.data.texts.remove(i);
                if self.undo.last() == Some(&self.data) {
                    // nothing was written
                    self.undo.pop();
                }
            }
        }
        self.text_drag = None;
    }

    /// Texts of the page, and typing and moving them with the text tool.
    pub(super) fn texts_ui(&mut self, ui: &mut egui::Ui, response: &egui::Response, page: Rect, scale: f32, modal: bool) {
        let painter = ui.painter().with_clip_rect(page);
        let boxes: Vec<_> = self.data.texts.iter().map(|t| self.text_rect(&painter, t, page, scale)).collect();
        for (i, (r, g)) in boxes.iter().enumerate() {
            if self.editing != Some(i) {
                painter.galley(r.min, g.clone(), Color32::BLACK);
            }
        }
        if !self.typing || modal {
            return;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let at = |p: egui::Pos2| boxes.iter().rposition(|b| b.0.expand(4.0).contains(p));
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started() {
            if let Some(i) = press.and_then(at) {
                self.end_text();
                if i < self.data.texts.len() {
                    self.checkpoint();
                    self.text_drag = Some(i);
                }
            }
        } else if let Some(t) = self.text_drag.and_then(|i| self.data.texts.get_mut(i)) {
            let d = response.drag_delta() / scale;
            t.min = [(t.min[0] + d.x).clamp(0.0, PAGE[0] - 20.0), (t.min[1] + d.y).clamp(0.0, PAGE[1] - 20.0)];
            if response.drag_stopped() {
                self.text_drag = None;
            }
        } else if response.clicked() {
            let p = response.interact_pointer_pos().unwrap_or(page.min);
            let hit = at(p);
            let was = self.editing;
            let n = self.data.texts.len();
            self.end_text();
            // (an empty text before the hit one has just gone)
            let hit = hit.map(|i| if self.data.texts.len() < n && was.is_some_and(|w| w < i) { i - 1 } else { i });
            if hit.is_some() || was.is_none() {
                self.checkpoint();
                self.editing = hit.or_else(|| {
                    let q = (p - page.min) / scale;
                    let min = [q.x.clamp(0.0, PAGE[0] - 60.0), (q.y - self.text_size * 0.6).clamp(0.0, PAGE[1] - 20.0)];
                    let width = (PAGE[0] - min[0] - 20.0).min(560.0);
                    self.data.texts.push(NoteText { min, width, size: self.text_size, color: self.ink, text: String::new() });
                    Some(self.data.texts.len() - 1)
                });
                self.focus_text = true;
            }
        }
        let Some(t) = self.editing.and_then(|i| self.data.texts.get_mut(i)) else { return };
        let color = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
        let rect = Rect::from_min_size(page.min + vec2(t.min[0], t.min[1]) * scale, vec2(t.width * scale, (t.size * scale * 1.4).max(10.0)));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let edit = egui::TextEdit::multiline(&mut t.text)
            .id_salt("note_text")
            .frame(false)
            .margin(egui::Margin::ZERO)
            .desired_rows(1)
            .desired_width(t.width * scale)
            .font(text_font(t.size, scale))
            .text_color(color);
        let r = child.add(edit);
        if std::mem::take(&mut self.focus_text) {
            r.request_focus();
        }
        painter.rect_stroke(r.rect.expand(3.0), 2.0, Stroke::new(1.0_f32, Color32::from_rgb(120, 160, 210)), egui::StrokeKind::Outside);
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.end_text();
        }
    }

    /// The text size in the tool bar: also of the text being typed.
    pub(super) fn size_combo(&mut self, ui: &mut egui::Ui) {
        let cur = self.editing.and_then(|i| self.data.texts.get(i)).map(|t| t.size).unwrap_or(self.text_size);
        let mut size = cur;
        ui.label("Textgröße");
        dlgkit::list("note_size").width(105.0).selected_text(SIZES.iter().find(|s| s.1 == cur).map(|s| s.0).unwrap_or("Eigene")).show_ui(ui, |ui| {
            for (label, s) in SIZES {
                ui.selectable_value(&mut size, s, label);
            }
        });
        if size != cur {
            self.text_size = size;
            if let Some(t) = self.editing.and_then(|i| self.data.texts.get_mut(i)) {
                t.size = size;
                self.focus_text = true;
            }
        }
    }

    /// Pages on the left, parameters on the right. True: "Neues Teil mit diesen Parametern".
    pub(super) fn book_panels(&mut self, ctx: &egui::Context) -> bool {
        let Some(book) = &self.data.book else { return false };
        // titles and parameters as they were, for one undo step per run of changes
        let before = (book.pages.iter().map(|p| p.title.clone()).collect::<Vec<_>>(), book.parameters.clone());
        let frame = egui::Frame::NONE.fill(theme::PANEL_BG).inner_margin(10.0);
        let (mut go, mut add, mut remove, mut make) = (None, false, false, false);
        egui::SidePanel::left("note_pages").exact_width(170.0).frame(frame).show(ctx, |ui| {
            ui.label(RichText::new("Seiten").strong());
            ui.add_space(4.0);
            let empty = self.data.page_empty();
            let book = self.data.book.as_mut().unwrap();
            egui::ScrollArea::vertical().max_height((ui.available_height() - 76.0).max(60.0)).show(ui, |ui| {
                ui.set_width(150.0);
                for (i, p) in book.pages.iter().enumerate() {
                    let title = if p.title.trim().is_empty() { format!("({})", i + 1) } else { p.title.clone() };
                    if ui.add_sized([150.0, 24.0], egui::SelectableLabel::new(i == book.page, title)).clicked() {
                        go = Some(i);
                    }
                }
            });
            ui.separator();
            let page = book.page;
            ui.add(egui::TextEdit::singleline(&mut book.pages[page].title).desired_width(150.0).hint_text("Titel der Seite"));
            ui.horizontal(|ui| {
                add = ui.button("Neue Seite").clicked();
                let tip = if empty { "Diese Seite entfernen" } else { "Diese Seite mit ihrem Inhalt entfernen (⌘Z holt sie zurück)" };
                remove = ui.add_enabled(book.pages.len() > 1, egui::Button::new("Löschen")).on_hover_text(tip).clicked();
            });
        });
        let (values, errors) = match &self.values {
            Some(v) if v.0 == before.1 => (v.1.clone(), v.2.clone()),
            _ => {
                let (v, e) = evaluate(&before.1);
                self.values = Some((before.1.clone(), v.clone(), e.clone()));
                (v, e)
            }
        };
        egui::SidePanel::right("note_params").default_width(450.0).width_range(390.0..=620.0).frame(frame).show(ctx, |ui| {
            ui.label(RichText::new("Parameter").strong());
            ui.label(RichText::new("Maße und Werte, die Teile übernehmen. Der Wert kann rechnen: BREITE/2.").size(11.0));
            ui.add_space(4.0);
            let params = &mut self.data.book.as_mut().unwrap().parameters;
            let mut del = None;
            egui::ScrollArea::vertical().max_height((ui.available_height() - 130.0).max(80.0)).show(ui, |ui| {
                let free = (ui.available_width() - 330.0).max(60.0);
                egui::Grid::new("note_param_grid").num_columns(6).spacing([5.0, 5.0]).striped(true).show(ui, |ui| {
                    for h in ["Name", "Wert", "Einheit", "Ergebnis", "Beschreibung", ""] {
                        ui.label(RichText::new(h).size(11.0));
                    }
                    ui.end_row();
                    for (i, p) in params.iter_mut().enumerate() {
                        let red = !p.name.is_empty() && !valid_name(&p.name);
                        let name = egui::TextEdit::singleline(&mut p.name).desired_width(90.0).hint_text("NAME").text_color_opt(red.then_some(Color32::DARK_RED));
                        if ui.add_sized([90.0, 20.0], name).changed() {
                            p.name = p.name.to_uppercase().replace(' ', "_");
                        }
                        ui.add_sized([80.0, 20.0], egui::TextEdit::singleline(&mut p.expr));
                        ui.add_sized([40.0, 20.0], egui::TextEdit::singleline(&mut p.unit));
                        ui.label(values.get(i).map(String::as_str).unwrap_or(""));
                        ui.add_sized([free, 20.0], egui::TextEdit::singleline(&mut p.note));
                        if ui.small_button("×").on_hover_text("Parameter löschen").clicked() {
                            del = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(i) = del {
                params.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.button("Neuer Parameter").clicked() {
                    let name = (params.len() + 1..).map(|n| format!("P{n}")).find(|n| params.iter().all(|p| p.name != *n)).unwrap_or_default();
                    params.push(Parameter { unit: "mm".into(), ..Parameter::new(&name, "10") });
                }
                make = ui.add_enabled(!params.is_empty(), egui::Button::new("Neues Teil damit")).on_hover_text("Öffnet ein neues Teil, das diese Parameter hat").clicked();
            });
            for e in errors.iter().take(2) {
                ui.colored_label(Color32::DARK_RED, e);
            }
            ui.label(RichText::new("In ein offenes Teil: Werkzeuge ▸ Parameter ▸ Datei ▸ Aus Notizbuch übernehmen…").size(11.0));
        });
        let book = self.data.book.as_ref().unwrap();
        let same = book.parameters == before.1 && book.pages.iter().map(|p| &p.title).eq(before.0.iter());
        if !same {
            if !self.table_edit {
                // the state before: this one with the old titles and parameters
                let mut old = self.data.clone();
                let b = old.book.as_mut().unwrap();
                b.pages.iter_mut().zip(before.0).for_each(|(p, t)| p.title = t);
                b.parameters = before.1;
                self.keep(old);
            }
            self.table_edit = true;
        }
        if !ctx.wants_keyboard_input() {
            self.table_edit = false;
        }
        if go.is_some() || add || remove {
            self.end_text();
            self.anchor = None;
            if let Some(i) = go {
                self.data.turn_to(i);
            } else {
                self.checkpoint();
                if add { self.data.add_page() } else { self.data.remove_page() }
            }
        }
        make
    }
}

impl App {
    pub fn new_notebook(&mut self, name: &str) {
        self.start_page(IdeaFile::new_notebook(name));
    }

    /// "Neues Teil damit": in its own window, from the saved notebook.
    pub(super) fn part_from_notebook(&mut self) {
        if !self.save_idea(false) {
            return;
        }
        let file = self.idea.as_ref().and_then(|i| i.path.clone());
        self.open_window(Some(crate::app::assembly::NewSpec { name: "PRT0001".into(), ..Default::default() }), file);
    }

    /// Takes the parameters of a notebook file over into the open part (one undo step).
    pub fn take_notebook(&mut self, path: &std::path::Path) {
        match IdeaFile::read(path) {
            Ok(IdeaFile { book: Some(b), name, .. }) if !b.parameters.is_empty() => {
                let mut list = self.data.parameters.clone();
                let r = merge_parameters(&mut list, &b.parameters);
                if list != self.data.parameters {
                    self.commit("Parameter aus dem Notizbuch übernommen.", |d| d.parameters = list);
                }
                self.say_merged(&name, r);
            }
            Ok(_) => self.say("Das Notizbuch hat keine Parameter.", MsgKind::Warning),
            Err(e) => self.say(format!("Notizbuch konnte nicht gelesen werden: {e}"), MsgKind::Error),
        }
    }

    pub(in crate::app) fn say_merged(&mut self, from: &str, (new, changed, left): (usize, usize, Vec<String>)) {
        self.say(format!("Parameter aus {from}: {new} neu, {changed} geändert."), MsgKind::Success);
        if !left.is_empty() {
            self.say(format!("Nicht übernommen (ungültiger Name): {}", left.join(", ")), MsgKind::Warning);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 900.0)));
        let _ = ctx.run(egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| app.idea_frame(ctx));
    }

    #[test]
    fn write_on_two_pages_and_read_them_again() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.work_dir = dir.path().into();
        app.new_notebook("NOTIZ");
        app.idea.as_mut().unwrap().typing = true;
        run(&mut app, &ctx, vec![]);
        let p = ctx.available_rect().center();
        let button = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        run(&mut app, &ctx, vec![egui::Event::PointerMoved(p)]);
        run(&mut app, &ctx, vec![button(true)]);
        run(&mut app, &ctx, vec![button(false)]);
        run(&mut app, &ctx, vec![]);
        run(&mut app, &ctx, vec![egui::Event::Text("Wand 3 mm".into())]);
        let i = app.idea.as_mut().unwrap();
        assert_eq!(i.data.texts.len(), 1);
        assert_eq!(i.data.texts[0].text, "Wand 3 mm");
        i.end_text();
        i.data.add_page();
        assert!(i.data.texts.is_empty() && i.data.book.as_ref().unwrap().page == 1);
        i.data.texts.push(NoteText { min: [10.0, 10.0], width: 200.0, size: 28.0, color: [0; 3], text: "Seite zwei".into() });
        i.data.book.as_mut().unwrap().parameters = vec![Parameter::new("WAND", "3")];
        assert!(app.save_idea(false));
        let (made, path) = (app.idea.as_ref().unwrap().data.clone(), app.idea.as_ref().unwrap().path.clone().unwrap());
        assert_eq!(path.extension().unwrap(), "swnote");
        app.load_now(path.clone());
        let i = app.idea.as_mut().unwrap();
        assert_eq!(i.data, made);
        i.data.turn_to(0);
        assert_eq!(i.data.texts[0].text, "Wand 3 mm");
        i.data.remove_page();
        assert_eq!(i.data.texts[0].text, "Seite zwei");
        i.data.remove_page();
        assert_eq!(i.data.book.as_ref().unwrap().pages.len(), 1, "the last page stays");
        // the button "Neues Teil damit": a new part with the parameters
        let mut app = App::new(None);
        let new = crate::app::assembly::NewSpec { name: "PRT0001".into(), ..Default::default() };
        app.launch(crate::app::windows::Launch { new: Some(new), file: Some(path), ..Default::default() });
        assert!(app.idea.is_none() && app.data.name == "PRT0001");
        assert_eq!(app.data.parameters.iter().find(|p| p.name == "WAND").unwrap().expr, "3");
        assert_eq!(app.result.vars.get("WAND"), Some(&3.0));
    }

    #[test]
    fn parameters_change_what_is_there_and_add_the_rest() {
        let mut list = vec![Parameter::new("Wand", "2"), Parameter::new("X", "1")];
        let r = merge_parameters(&mut list, &[Parameter::new("WAND", "3"), Parameter::new("H", "WAND*2"), Parameter::new("2 falsch", "1")]);
        assert_eq!((r.0, r.1, r.2.len()), (1, 1, 1));
        assert_eq!(list.iter().map(|p| (p.name.as_str(), p.expr.as_str())).collect::<Vec<_>>(), [("Wand", "3"), ("X", "1"), ("H", "WAND*2")]);
        let (shown, errors) = evaluate(&list);
        assert_eq!(shown, ["3", "1", "6"]);
        assert!(errors.is_empty(), "{errors:?}");
    }
}
