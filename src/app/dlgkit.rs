//! The one dialog window of SolidWork (`Dlg`, with `footer`) and its widgets in the look of Creo
//! Parametric 10: menu bar, flat buttons, combo boxes, tabs, check boxes and sliders.

use super::anim;
use super::icons::{self, Icon};
use super::ribbon::{demo_popup, menu_row, menu_sep, menu_spacing, theme::*, tri};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind};

pub const BG: Color32 = Color32::from_rgb(240, 241, 242);
pub const LINE: Color32 = Color32::from_rgb(196, 200, 206);
pub const PRIMARY: Color32 = Color32::from_rgb(152, 214, 255);
pub const ROW_SEL: Color32 = Color32::from_rgb(176, 226, 255);
/// Face of a push button at rest.
const WHITE_BTN: Color32 = Color32::from_rgb(250, 250, 250);
pub const F: f32 = 14.0;

pub fn font() -> FontId {
    FontId::proportional(F)
}

pub fn tw(ui: &egui::Ui, t: &str, size: f32) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(t.to_string(), FontId::proportional(size), Color32::BLACK).size().x)
}

pub fn lbl(ui: &mut egui::Ui, t: &str) -> Response {
    ui.label(RichText::new(t).size(F).color(TEXT))
}
pub fn lbl_dim(ui: &mut egui::Ui, t: &str) -> Response {
    ui.label(RichText::new(t).size(F).color(DIM_TEXT))
}
/// Bold text (the UI font has no bold face: drawn twice, half a pixel apart).
pub fn lbl_bold(ui: &mut egui::Ui, t: &str) {
    let g = ui.painter().layout_no_wrap(t.to_string(), font(), TEXT);
    let (r, _) = ui.allocate_exact_size(g.size() + vec2(1.0, 0.0), Sense::hover());
    ui.painter().galley(r.min, g.clone(), TEXT);
    ui.painter().galley(r.min + vec2(0.6, 0.0), g, TEXT);
}

/// A full-width hairline.
pub fn hline(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, LINE);
}

/// Height of every control in a dialog: buttons, fields, combo boxes, number boxes.
pub const CTL_H: f32 = 28.0;
/// Distance between the edge of a dialog and what is in it.
pub const MARGIN: f32 = 10.0;
const BAR_H: f32 = 30.0;
const BAR: Color32 = Color32::from_rgb(218, 222, 224);
const EDGE: Color32 = Color32::from_rgb(150, 156, 164);
const FACE: Color32 = Color32::from_rgb(250, 250, 250);
const ERROR: Color32 = Color32::from_rgb(200, 36, 28);

/// The dialogs on screen: which one the keyboard belongs to, and the layout of the one being
/// drawn (for its footer).
#[derive(Clone, Default)]
struct Dialogs {
    /// dialog and the pass it was last drawn in
    shown: Vec<(egui::Id, u64)>,
    /// the dialog that was opened or clicked last; a click elsewhere takes it away
    active: Option<egui::Id>,
    /// Esc asked this one to close
    close: Option<egui::Id>,
    /// a text field had the keyboard in the last pass
    typing: bool,
    /// left edge of the dialog being drawn
    left: f32,
    /// where its footer begins
    footer: Option<f32>,
    /// something appeared on the model: put the dialogs back in front of it
    raise: bool,
}

fn dialogs<R>(ctx: &egui::Context, f: impl FnOnce(&mut Dialogs) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Dialogs>(egui::Id::new("sw_dialogs"))))
}

/// At the start of a frame: Esc closes the dialog that was opened or clicked last, before any
/// tool sees the key. While something is typed or a list is open, Esc ends only that.
pub fn begin_frame(ctx: &egui::Context) {
    let now = ctx.cumulative_pass_nr();
    let popup = ctx.memory(|m| m.any_popup_open());
    let typing = ctx.memory(|m| m.focused().is_some());
    let press = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    let layer = press.and_then(|p| ctx.layer_id_at(p));
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let take = dialogs(ctx, |d| {
        d.shown.retain(|s| s.1 + 2 >= now);
        d.close = None;
        if press.is_some() && !popup {
            d.active = layer.map(|l| l.id).filter(|id| d.shown.iter().any(|s| s.0 == *id));
        }
        let was_typing = std::mem::replace(&mut d.typing, typing);
        d.active = d.active.filter(|id| d.shown.iter().any(|s| s.0 == *id));
        if esc && !popup && !typing && !was_typing {
            d.close = d.active;
        }
        d.close.is_some()
    });
    if dialogs(ctx, |d| std::mem::take(&mut d.raise)) {
        let open: Vec<egui::Id> = dialogs(ctx, |d| d.shown.iter().map(|s| s.0).collect());
        let layers: Vec<_> = ctx.memory(|m| m.layer_ids().filter(|l| l.order == egui::Order::Middle && open.contains(&l.id)).collect());
        for l in layers {
            ctx.move_to_top(l);
        }
    }
    if take {
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
}

enum Place {
    At(Pos2),
    /// offset from the middle of the window
    Center(egui::Vec2),
}

/// A dialog. Every window that pops up in SolidWork is one of these, so they all have the same
/// title bar, frame, margins, controls and footer, can be moved, and close with ✕ and Esc.
pub struct Dlg {
    id: egui::Id,
    title: String,
    place: Place,
    width: Option<f32>,
    size: Option<egui::Vec2>,
    margin: f32,
    order: egui::Order,
    modal: bool,
    palette: bool,
}

impl Dlg {
    /// Opens in the middle of the window unless `at` says otherwise.
    pub fn new(id: impl std::hash::Hash, title: impl Into<String>) -> Self {
        Self {
            id: egui::Id::new(id),
            title: title.into(),
            place: Place::Center(vec2(0.0, -40.0)),
            width: None,
            size: None,
            margin: MARGIN,
            order: egui::Order::Middle,
            modal: false,
            palette: false,
        }
    }
    /// Top left corner when it opens for the first time (later it opens where it was left).
    pub fn at(mut self, p: Pos2) -> Self {
        self.place = Place::At(p);
        self
    }
    /// Width of the content.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    /// The user can change the size; it starts at `size`.
    pub fn resizable(mut self, size: impl Into<egui::Vec2>) -> Self {
        self.size = Some(size.into());
        self
    }
    /// The content reaches to the edges (menu bars, full-width lists) and pads itself.
    pub fn flush(mut self) -> Self {
        self.margin = 0.0;
        self
    }
    /// In front of other dialogs: opened from one, or chooses a file for one.
    pub fn top(mut self) -> Self {
        self.order = egui::Order::Foreground;
        self
    }
    /// A bar of tools to work with, not a dialog to finish: it has no "Schließen" at the end.
    pub fn palette(mut self) -> Self {
        self.palette = true;
        self
    }
    /// Nothing behind it can be used until it is answered.
    pub fn modal(mut self) -> Self {
        self.modal = true;
        self.top()
    }

    /// Draws the dialog; false when it was closed with ✕, Esc or "Schließen". That button is
    /// added to every dialog whose content has no `footer` of its own.
    pub fn show(self, ctx: &egui::Context, body: impl FnOnce(&mut egui::Ui)) -> bool {
        let Dlg { id, title, place, width, size, margin, order, modal, palette } = self;
        let now = ctx.cumulative_pass_nr();
        // a dialog that opens comes to the front (also in front of the dialog it was opened from)
        let (fresh, mut open) = dialogs(ctx, |d| {
            let last = d.shown.iter().position(|s| s.0 == id).map(|i| d.shown.swap_remove(i).1);
            d.shown.push((id, now));
            let fresh = last.is_none_or(|n| n + 1 < now);
            if fresh {
                d.active = Some(id);
            }
            (fresh, d.close != Some(id))
        });
        let layer = egui::LayerId::new(order, id);
        if modal {
            let dim = id.with("dim");
            let all = ctx.screen_rect();
            egui::Area::new(dim).order(order).fixed_pos(all.min).interactable(false).show(ctx, |ui| {
                ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(70));
            });
            if fresh {
                ctx.move_to_top(egui::LayerId::new(order, dim));
            }
            ctx.memory_mut(|m| m.set_modal_layer(layer));
        }
        let mut w = egui::Window::new(&title).id(id).order(order).fade_out(false).title_bar(false).collapsible(false).resizable(size.is_some()).frame(frame(ctx));
        w = match place {
            Place::At(p) => w.default_pos(p),
            Place::Center(off) => w.pivot(Align2::CENTER_CENTER).default_pos(ctx.screen_rect().center() + off),
        };
        if let Some(s) = size {
            w = w.default_size(s);
        }
        w.show(ctx, |ui| {
            if let Some(w) = width {
                ui.set_width(w + 2.0 * margin);
            } else {
                ui.set_min_width(ui.available_width());
            }
            controls(ui);
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            let min = ui.max_rect().min;
            ui.allocate_exact_size(vec2(tw(ui, &title, F) + 90.0, BAR_H), Sense::hover());
            dialogs(ctx, |d| (d.left, d.footer) = (min.x, None));
            let content = |ui: &mut egui::Ui| {
                // content that fills a resizable dialog leaves room for the button
                let own = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(palette);
                if size.is_some() && !own {
                    let room = vec2(ui.available_width(), ui.available_height() - CTL_H - 2.0 * MARGIN - 1.0);
                    ui.allocate_ui(room, body);
                } else {
                    body(ui);
                }
                let own = palette || dialogs(ctx, |d| d.footer.is_some());
                ctx.data_mut(|d| d.insert_temp(id, own));
                if !own && footer(ui, &[], &[("Schließen", true)]).is_some() {
                    open = false;
                }
            };
            if margin > 0.0 {
                pad(ui, margin, content);
            } else {
                content(ui);
            }
            // the title bar and the footer line reach over the whole width, known only now
            let wide = ui.min_rect().width();
            if let Some(y) = dialogs(ctx, |d| d.footer.take()) {
                ui.painter().rect_filled(Rect::from_min_size(pos2(min.x, y), vec2(wide, 1.0)), 0.0, LINE);
            }
            if title_bar(ui, Rect::from_min_size(min, vec2(wide, BAR_H)), &title, BAR) {
                open = false;
            }
        });
        if fresh {
            ctx.move_to_top(layer);
        }
        open
    }
}

/// Frame of dialogs and of the notes that stand on their own.
pub fn frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.style()).fill(BG).inner_margin(0.0).corner_radius(4.0).stroke(Stroke::new(1.0_f32, EDGE))
}

/// A `flush` dialog at `pos`. Returns false when closed.
pub fn cwin(ctx: &egui::Context, id: &str, title: &str, pos: Pos2, width: f32, body: impl FnOnce(&mut egui::Ui)) -> bool {
    Dlg::new(id, title).at(pos).width(width).flush().show(ctx, body)
}

/// A dialog opened from another dialog: it stays in front of it, as Creo's modal dialogs do.
pub fn cwin_top(ctx: &egui::Context, id: &str, title: &str, pos: Pos2, width: f32, body: impl FnOnce(&mut egui::Ui)) -> bool {
    Dlg::new(id, title).at(pos).width(width).flush().top().show(ctx, body)
}

/// egui's own widgets (buttons, combo boxes, number boxes, check boxes) in the look of the
/// dialog widgets below.
pub fn controls(ui: &mut egui::Ui) {
    use egui::TextStyle as T;
    let row = ui.fonts(|f| f.row_height(&font()));
    popup_look(ui);
    let s = ui.style_mut();
    for (t, size) in [(T::Body, F), (T::Button, F), (T::Heading, F), (T::Small, 12.0), (T::Monospace, 13.0)] {
        if let Some(f) = s.text_styles.get_mut(&t) {
            f.size = size;
        }
    }
    s.spacing.interact_size.y = CTL_H;
    s.spacing.button_padding = vec2(10.0, ((CTL_H - row) * 0.5).max(4.0));
    s.spacing.icon_width = 15.0;
    s.spacing.slider_rail_height = 4.0;
    let v = &mut s.visuals;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ROW_SEL;
    for (w, fill, edge) in [
        (&mut v.widgets.inactive, FACE, LINE),
        (&mut v.widgets.hovered, HOVER_BG, HOVER_BORDER),
        (&mut v.widgets.active, SEL_BG, SEL_BORDER),
        (&mut v.widgets.open, SEL_BG, SEL_BORDER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, edge);
        w.corner_radius = egui::CornerRadius::same(1);
        w.expansion = 0.0;
    }
    // rail and handle of a slider
    v.widgets.inactive.bg_fill = Color32::from_rgb(208, 213, 218);
    v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.4 };
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
}

/// A panel that slides down from a dashboard, `w` wide: frame, title bar and controls of a
/// dialog. The bar is pink while a reference is `missing`. Returns true when ✕ was clicked.
pub fn panel(ui: &mut egui::Ui, title: &str, w: f32, missing: bool, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut close = false;
    frame(ui.ctx()).show(ui, |ui| {
        ui.set_max_width(w);
        let gap = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.y = 0.0;
        let (bar, _) = ui.allocate_exact_size(vec2(w, BAR_H), Sense::hover());
        controls(ui);
        pad(ui, MARGIN, |ui| {
            ui.spacing_mut().item_spacing = gap;
            body(ui);
        });
        let bar = Rect::from_min_size(bar.min, vec2(ui.min_rect().width(), BAR_H));
        close = title_bar(ui, bar, title, if missing { Color32::from_rgb(255, 224, 226) } else { BAR });
    });
    close
}

/// Call after showing something that lies on the model (legend, tips): when it appears, open
/// dialogs stay in front of it.
pub fn behind_dialogs(ctx: &egui::Context, id: egui::Id) {
    let now = ctx.cumulative_pass_nr();
    let last = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id.with("sw_behind"), 0_u64), now));
    if last + 1 < now {
        // egui puts it on top at the end of this frame, so the dialogs follow in the next one
        dialogs(ctx, |d| d.raise = true);
        ctx.request_repaint();
    }
}

fn title_bar(ui: &mut egui::Ui, r: Rect, title: &str, fill: Color32) -> bool {
    let c = pos2(r.right() - 18.0, r.center().y);
    let resp = ui.interact(Rect::from_center_size(c, vec2(26.0, 24.0)), ui.id().with("dlg_close"), Sense::click()).on_hover_text("Schließen (Esc)");
    // FREO_DEMO_CLOSE_HOVER shows the hover look in demo screenshots
    let hovered = resp.hovered() || std::env::var_os("FREO_DEMO_CLOSE_HOVER").is_some();
    let t = ui.ctx().animate_bool_with_time(resp.id, hovered, 0.12);
    let red = Color32::from_rgb(214, 48, 40);
    let p = ui.painter();
    p.rect_filled(r, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, fill);
    p.text(r.center(), Align2::CENTER_CENTER, title, font(), TEXT);
    if t > 0.01 {
        p.rect_filled(Rect::from_center_size(c, vec2(22.0, 20.0)), 3.0, red.gamma_multiply(0.14 * t));
    }
    let st = Stroke::new(2.0_f32, Color32::from_rgb(96, 102, 110).lerp_to_gamma(red, t));
    p.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], st);
    p.line_segment([c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)], st);
    resp.clicked()
}

/// The last row of a dialog under a hairline: `left` for extras, `right` for what ends it, the
/// default answer first and Abbrechen / Schließen last. Entries are (label, available).
/// Returns the label that was clicked.
pub fn footer<'a>(ui: &mut egui::Ui, left: &[(&'a str, bool)], right: &[(&'a str, bool)]) -> Option<&'a str> {
    let edge = dialogs(ui.ctx(), |d| d.left);
    // the same distance from the edge whether or not the dialog pads its content
    let inset = (MARGIN - (ui.max_rect().left() - edge)).clamp(0.0, MARGIN);
    if inset == 0.0 {
        ui.add_space((MARGIN - ui.spacing().item_spacing.y).max(0.0));
    }
    let y = ui.cursor().top();
    dialogs(ui.ctx(), |d| d.footer = Some(y));
    let mut hit = None;
    // the buttons are equally wide, unless there are too many for this dialog
    let need: f32 = left.iter().chain(right).map(|b| btn_w(ui, b.0, 96.0) + 8.0).sum();
    let min = if need + 2.0 * inset > ui.available_width() { 0.0 } else { 96.0 };
    ui.add_space(MARGIN + 1.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), CTL_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(inset);
        for (l, on) in left {
            if btn(ui, l, min, if *on { 0 } else { 2 }) {
                hit = Some(*l);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(inset);
            for (i, (l, on)) in right.iter().enumerate().rev() {
                let first = i == 0 && !matches!(*l, "Abbrechen" | "Schließen");
                if btn(ui, l, min, if !*on { 2 } else if first { 1 } else { 0 }) {
                    hit = Some(*l);
                }
            }
        });
    });
    ui.add_space(inset);
    hit
}

/// The usual footer: (OK, Abbrechen).
pub fn ok_cancel(ui: &mut egui::Ui, ok: &str, enabled: bool) -> (bool, bool) {
    let hit = footer(ui, &[], &[(ok, enabled), ("Abbrechen", true)]);
    (hit == Some(ok), hit == Some("Abbrechen"))
}

/// A one-line text field for `ui.add`, as high as the other controls.
pub fn edit(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).font(font()).margin(vec2(8.0, 4.0)).min_size(vec2(0.0, CTL_H)).vertical_align(egui::Align::Center)
}

/// A line that says what is wrong.
pub fn error(ui: &mut egui::Ui, t: &str) {
    ui.add(egui::Label::new(RichText::new(format!("⚠ {}", t)).size(F).color(ERROR)).wrap());
}

/// Padded section of a dialog with normal spacing.
pub fn pad<R>(ui: &mut egui::Ui, m: f32, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .inner_margin(m)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            f(ui)
        })
        .inner
}

/// One entry of a dialog menu.
pub enum M {
    /// label, shortcut, enabled
    I(&'static str, &'static str, bool),
    Ic(Icon, &'static str, &'static str, bool),
    Sep,
    /// label, enabled, entries: a row with ▸ whose entries fold out
    Sub(&'static str, bool, Vec<M>),
    /// label, checked, enabled
    Chk(&'static str, bool, bool),
    /// label, selected
    Radio(&'static str, bool),
}

fn popup_look(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.window_fill = Color32::WHITE;
    v.menu_corner_radius = egui::CornerRadius::same(2);
    v.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(170, 176, 184));
    ui.spacing_mut().menu_margin = egui::Margin::same(1);
}

/// Rows of a dialog menu; returns the label that was clicked.
pub fn menu_rows(ui: &mut egui::Ui, items: &[M]) -> Option<&'static str> {
    let mut hit = None;
    menu_spacing(ui);
    for m in items {
        match m {
            M::I(l, k, en) => {
                if menu_row(ui, None, l, k, *en, false).clicked() {
                    hit = Some(*l);
                }
            }
            M::Ic(ic, l, k, en) => {
                if menu_row(ui, Some(*ic), l, k, *en, false).clicked() {
                    hit = Some(*l);
                }
            }
            M::Sep => menu_sep(ui),
            M::Sub(l, en, sub) => {
                if *en && !sub.is_empty() {
                    super::ribbon::flyout(ui, l, |ui| {
                        if let Some(h) = menu_rows(ui, sub) {
                            hit = Some(h);
                        }
                    });
                } else {
                    menu_row(ui, None, l, "▸", false, false);
                }
            }
            M::Chk(l, on, en) => {
                let r = menu_row(ui, None, l, "", *en, false);
                let b = Rect::from_center_size(pos2(r.rect.left() + 18.0, r.rect.center().y), vec2(14.0, 14.0));
                super::creo::check_box(ui.painter(), b, *on);
                if !*en {
                    ui.painter().rect_filled(b, 1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 170));
                }
                if r.clicked() {
                    hit = Some(*l);
                }
            }
            M::Radio(l, on) => {
                let r = menu_row(ui, None, l, "", true, false);
                radio_dot(ui.painter(), pos2(r.rect.left() + 18.0, r.rect.center().y), if *on { 1.0 } else { 0.0 }, true);
                if r.clicked() {
                    hit = Some(*l);
                }
            }
        }
    }
    hit
}

/// Menu bar of a dialog. `dlg` names the dialog (FREO_DEMO_POPUP=menu:<dlg>:<Menu> keeps a menu open).
pub fn menubar(ui: &mut egui::Ui, dlg: &str, menus: &[(&'static str, Vec<M>)]) -> Option<&'static str> {
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(2.0);
        for (name, items) in menus {
            let w = tw(ui, name, 14.5) + 24.0;
            let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
            let id = ui.id().with(("cmenu", dlg, *name));
            if resp.clicked() {
                ui.memory_mut(|m| m.toggle_popup(id));
            }
            demo_popup(ui, id, &format!("menu:{}:{}", dlg, name));
            let open = ui.memory(|m| m.is_popup_open(id));
            if open {
                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(135, 206, 250));
            } else {
                anim::hover_fill(ui.painter(), r, 0.0, &resp, true, HOVER_BG);
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, *name, FontId::proportional(14.5), TEXT);
            ui.scope(|ui| {
                popup_look(ui);
                egui::popup_below_widget(ui, id, &resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                    ui.set_min_width(170.0);
                    if let Some(h) = menu_rows(ui, items) {
                        hit = Some(h);
                    }
                });
            });
        }
    });
    hline(ui);
    hit
}

/// A ▾ button's menu (Optionen ▾, Datei ▾).
pub fn drop_rows(ui: &mut egui::Ui, key: &str, resp: &Response, items: &[M]) -> Option<&'static str> {
    let id = ui.id().with(("cdrop", key));
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    demo_popup(ui, id, &format!("drop:{}", key));
    let mut hit = None;
    ui.scope(|ui| {
        popup_look(ui);
        egui::popup_below_widget(ui, id, resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(170.0);
            hit = menu_rows(ui, items);
        });
    });
    hit
}

fn btn_w(ui: &egui::Ui, label: &str, w: f32) -> f32 {
    w.max(tw(ui, label, F) + 24.0)
}

/// Creo's flat push button. `kind`: 0 normal, 1 default (light blue), 2 not available.
pub fn btn(ui: &mut egui::Ui, label: &str, w: f32, kind: u8) -> bool {
    let w = btn_w(ui, label, w);
    let (r, resp) = ui.allocate_exact_size(vec2(w, CTL_H), if kind == 2 { Sense::hover() } else { Sense::click() });
    let p = ui.painter();
    let (hover, press) = (anim::hover(&resp, kind != 2), anim::press(&resp, kind != 2));
    let fill = match kind {
        2 => Color32::from_rgb(234, 236, 238),
        1 => anim::mix(anim::mix(PRIMARY, Color32::from_rgb(130, 204, 250), hover), Color32::from_rgb(104, 186, 240), press),
        _ => anim::mix(anim::mix(WHITE_BTN, HOVER_BG, hover), SEL_BG, press),
    };
    p.rect_filled(r, 1.0, fill);
    p.rect_stroke(r, 1.0, Stroke::new(1.0_f32, if kind == 1 { Color32::from_rgb(120, 190, 235) } else { LINE }), StrokeKind::Inside);
    p.text(r.center() + vec2(0.0, press), Align2::CENTER_CENTER, label, font(), if kind == 2 { DIM_TEXT } else { TEXT });
    resp.clicked()
}

/// Square bordered button that shows only an icon.
pub fn ibox(ui: &mut egui::Ui, icon: Icon, enabled: bool, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, CTL_H), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let press = anim::press(&resp, enabled);
    let fill = anim::mix(anim::mix(WHITE_BTN, HOVER_BG, anim::hover(&resp, enabled)), SEL_BG, press);
    p.rect_filled(r, 1.0, if enabled { fill } else { Color32::from_rgb(234, 236, 238) });
    p.rect_stroke(r, 1.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    icons::paint(p, anim::sink(Rect::from_center_size(r.center(), vec2(18.0, 18.0)), press), icon, enabled);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Flat toolbar icon (no border until hovered).
pub fn tool(ui: &mut egui::Ui, icon: Icon, enabled: bool, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(32.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    super::ribbon::button_bg(ui, r, &resp, enabled, false);
    icons::paint(ui.painter(), anim::sink(Rect::from_center_size(r.center(), vec2(20.0, 20.0)), anim::press(&resp, enabled)), icon, enabled);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Flat toolbar button that shows a short text glyph (=?, ƒx).
pub fn tool_text(ui: &mut egui::Ui, text: &str, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::click());
    super::ribbon::button_bg(ui, r, &resp, true, false);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), Color32::from_rgb(60, 66, 74));
    resp.on_hover_text(tip)
}

/// Combo box. Returns true when another entry was chosen.
pub fn combo(ui: &mut egui::Ui, key: &str, w: f32, cur: &mut usize, items: &[&str], enabled: bool, icon: Option<Icon>) -> bool {
    combo_h(ui, key, w, CTL_H, cur, items, enabled, icon)
}

/// `combo` with its own height (compact rows in settings lists).
#[allow(clippy::too_many_arguments)]
pub fn combo_h(ui: &mut egui::Ui, key: &str, w: f32, h: f32, cur: &mut usize, items: &[&str], enabled: bool, icon: Option<Icon>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let id = ui.id().with(("ccombo", key));
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if enabled {
        demo_popup(ui, id, &format!("combo:{}", key));
    }
    let open = ui.memory(|m| m.is_popup_open(id));
    let p = ui.painter();
    p.rect_filled(r, 1.0, if enabled { Color32::from_rgb(250, 250, 250) } else { Color32::from_rgb(240, 241, 242) });
    p.rect_stroke(r, 1.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    let ar = Rect::from_min_max(pos2(r.right() - 22.0, r.top()), r.max);
    if open {
        p.rect_filled(ar.shrink(1.0), 0.0, Color32::from_rgb(200, 204, 210));
    }
    p.line_segment([ar.left_top() + vec2(0.0, 1.0), ar.left_bottom() - vec2(0.0, 1.0)], Stroke::new(1.0_f32, LINE));
    tri(p, ar.center() + vec2(0.0, 1.0), if enabled { TEXT } else { DIM_TEXT });
    let mut x = r.left() + 10.0;
    if let Some(ic) = icon {
        icons::paint(p, Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(16.0, 16.0)), ic, enabled);
        x += 20.0;
    }
    let text = items.get(*cur).copied().unwrap_or("");
    p.with_clip_rect(Rect::from_min_max(r.min, pos2(ar.left() - 2.0, r.bottom()))).text(
        pos2(x, r.center().y),
        Align2::LEFT_CENTER,
        text,
        font(),
        if enabled { TEXT } else { DIM_TEXT },
    );
    let mut changed = false;
    ui.scope(|ui| {
        popup_look(ui);
        egui::popup_below_widget(ui, id, &resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            menu_spacing(ui);
            ui.set_min_width(w - 4.0);
            egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                for (i, it) in items.iter().enumerate() {
                    let rw = (tw(ui, it, F) + 20.0).max(ui.available_width());
                    let (rr, rs) = ui.allocate_exact_size(vec2(rw, 25.0), Sense::click());
                    if i == *cur {
                        ui.painter().rect_filled(rr, 0.0, ROW_SEL);
                    } else {
                        anim::hover_fill(ui.painter(), rr, 0.0, &rs, true, HOVER_BG);
                    }
                    let mut tx = rr.left() + 8.0;
                    if let Some(ic) = icon {
                        icons::paint(ui.painter(), Rect::from_center_size(pos2(tx + 8.0, rr.center().y), vec2(16.0, 16.0)), ic, true);
                        tx += 20.0;
                    }
                    ui.painter().text(pos2(tx, rr.center().y), Align2::LEFT_CENTER, *it, font(), TEXT);
                    if rs.clicked() {
                        changed = *cur != i;
                        *cur = i;
                    }
                }
            });
        });
    });
    changed
}

/// Single-line text field in a white box.
pub fn field(ui: &mut egui::Ui, text: &mut String, w: f32, enabled: bool) -> Response {
    ui.add_enabled_ui(enabled, |ui| ui.add_sized(vec2(w, CTL_H), edit(text))).inner
}

/// A read-only value in a grey box.
pub fn readout(ui: &mut egui::Ui, text: &str, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, CTL_H), Sense::hover());
    ui.painter().rect_filled(r, 1.0, Color32::from_rgb(244, 245, 246));
    ui.painter().rect_stroke(r, 1.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    ui.painter().with_clip_rect(r.shrink(2.0)).text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, text, font(), TEXT);
}

pub fn chk(ui: &mut egui::Ui, on: &mut bool, label: &str, enabled: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(tw(ui, label, F) + 32.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    let b = Rect::from_center_size(pos2(r.left() + 10.0, r.center().y), vec2(15.0, 15.0));
    super::creo::check_box_t(ui.painter(), b, anim::toggle(ui.ctx(), resp.id.with(label), *on));
    if !enabled {
        ui.painter().rect_filled(b, 1.0, Color32::from_rgba_unmultiplied(244, 244, 244, 190));
    }
    ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, label, font(), if enabled { TEXT } else { DIM_TEXT });
    if resp.clicked() {
        *on = !*on;
    }
    resp.clicked()
}

/// The box or circle and its text, wherever a window or panel has one: as high as its text.
fn option(ui: &mut egui::Ui, text: egui::WidgetText, on: bool, kind: egui::WidgetType) -> Response {
    let enabled = ui.is_enabled();
    let label = text.text().to_string();
    let g = text.into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body);
    let w = if label.is_empty() { 16.0 } else { 22.0 + g.size().x };
    let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y.max(ui.spacing().interact_size.y.min(20.0)).max(16.0)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(kind, enabled, on, &label));
    if ui.is_rect_visible(r) {
        let t = anim::toggle(ui.ctx(), resp.id, on);
        let c = pos2(r.left() + 8.0, r.center().y);
        if kind == egui::WidgetType::Checkbox {
            super::creo::check_box_t(ui.painter(), Rect::from_center_size(c, vec2(15.0, 15.0)), t);
        } else {
            radio_dot(ui.painter(), c, t, true);
        }
        ui.painter().galley(pos2(r.left() + 22.0, r.center().y - g.size().y * 0.5), g, TEXT);
    }
    resp
}

/// A check box: `egui::Ui::checkbox` in the look of `chk`.
pub fn check(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> Response {
    let mut resp = option(ui, text.into(), *on, egui::WidgetType::Checkbox);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// One of several choices: `egui::Ui::radio` in the look of `radio`.
pub fn choice(ui: &mut egui::Ui, on: bool, text: impl Into<egui::WidgetText>) -> Response {
    option(ui, text.into(), on, egui::WidgetType::RadioButton)
}

/// `choice` that sets `cur` to `v`.
pub fn choice_value<T: PartialEq>(ui: &mut egui::Ui, cur: &mut T, v: T, text: impl Into<egui::WidgetText>) -> Response {
    let mut resp = choice(ui, *cur == v, text);
    if resp.clicked() && *cur != v {
        *cur = v;
        resp.mark_changed();
    }
    resp
}

/// `egui::ComboBox` with the arrow of `combo`, for lists that `combo` cannot show.
pub fn list(id: impl std::hash::Hash) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id).icon(list_arrow)
}

pub fn list_arrow(ui: &egui::Ui, r: Rect, _: &egui::style::WidgetVisuals, _: bool, _: egui::AboveOrBelow) {
    let (x, h) = (r.left() - 3.0, ui.spacing().button_padding.y - 1.0);
    ui.painter().line_segment([pos2(x, r.top() - h), pos2(x, r.bottom() + h)], Stroke::new(1.0_f32, LINE));
    tri(ui.painter(), r.center() + vec2(1.0, 1.0), TEXT);
}

/// `on`: 0 … 1, the size of the dot.
fn radio_dot(p: &egui::Painter, c: Pos2, on: f32, enabled: bool) {
    let col = if enabled { Color32::from_rgb(70, 76, 84) } else { Color32::from_rgb(190, 194, 198) };
    p.circle(c, 7.0, Color32::WHITE, Stroke::new(1.2_f32, col));
    if on > 0.0 {
        p.circle_filled(c, 3.6 * on, col);
    }
}

pub fn radio(ui: &mut egui::Ui, on: bool, label: &str, enabled: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(tw(ui, label, F) + 32.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    radio_dot(ui.painter(), pos2(r.left() + 10.0, r.center().y), anim::toggle(ui.ctx(), resp.id.with(label), on), enabled);
    ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, label, font(), if enabled { TEXT } else { DIM_TEXT });
    resp.clicked()
}

/// Tab headers; entries from `dim_from` on are greyed and cannot be chosen.
pub fn tabs(ui: &mut egui::Ui, cur: &mut usize, names: &[&str], dim_from: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (k, t) in names.iter().enumerate() {
            let dim = k >= dim_from;
            let (r, resp) = ui.allocate_exact_size(vec2(tw(ui, t, F) + 28.0, 32.0), if dim { Sense::hover() } else { Sense::click() });
            let sel = *cur == k;
            let p = ui.painter();
            let lit = anim::toggle(ui.ctx(), resp.id.with(*t), sel).max(0.5 * anim::hover(&resp, !dim));
            p.rect_filled(r, 0.0, anim::mix(Color32::from_rgb(236, 238, 240), WHITE_BTN, lit));
            p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            if sel {
                p.line_segment([r.left_bottom() + vec2(1.0, 0.0), r.right_bottom() - vec2(1.0, 0.0)], Stroke::new(2.0_f32, Color32::from_rgb(250, 250, 250)));
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *t,
                font(),
                if dim {
                    DIM_TEXT
                } else if sel {
                    TEXT
                } else {
                    Color32::from_rgb(110, 114, 120)
                },
            );
            if resp.clicked() {
                *cur = k;
            }
        }
    });
}

/// The white page under tab headers.
pub fn tab_page<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(Color32::from_rgb(250, 250, 250))
        .stroke(Stroke::new(1.0_f32, LINE))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.visuals_mut().window_fill = Color32::from_rgb(250, 250, 250);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            f(ui)
        })
        .inner
}

/// A white list or collector box of a fixed size; returns its rectangle.
pub fn white_box(ui: &mut egui::Ui, w: f32, h: f32, fill: Color32) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    ui.painter().rect_filled(r, 0.0, fill);
    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    (r, resp)
}

/// Slider with Creo's pentagon thumb; `v` runs from 0 to `max`.
pub fn cslider(ui: &mut egui::Ui, v: &mut f32, max: f32, w: f32, enabled: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let (x0, x1) = (r.left() + 6.0, r.right() - 6.0);
    let mut changed = false;
    if let Some(p) = resp.interact_pointer_pos() {
        let n = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0) * max;
        if n != *v {
            *v = n;
            changed = true;
        }
    }
    let p = ui.painter();
    p.line_segment(
        [pos2(x0, r.center().y), pos2(x1, r.center().y)],
        Stroke::new(1.2_f32, if enabled { Color32::from_rgb(130, 136, 144) } else { Color32::from_rgb(200, 203, 207) }),
    );
    let x = x0 + (x1 - x0) * (*v / max).clamp(0.0, 1.0);
    let c = pos2(x, r.center().y);
    let pts = vec![c + vec2(-5.0, -9.0), c + vec2(5.0, -9.0), c + vec2(5.0, 5.0), c + vec2(0.0, 10.0), c + vec2(-5.0, 5.0)];
    p.add(egui::Shape::convex_polygon(
        pts,
        Color32::from_rgb(244, 245, 246),
        Stroke::new(1.0_f32, if enabled { Color32::from_rgb(110, 116, 124) } else { Color32::from_rgb(190, 194, 198) }),
    ));
    changed
}

/// Vertical colour gradient (the graphics window's background).
pub fn gradient(p: &egui::Painter, r: Rect, top: Color32, bot: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bot);
    m.colored_vertex(r.left_bottom(), bot);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
}

/// Shaded ball as in the Farbeffekte-Manager.
pub fn ball(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let mix = |a: Color32, b: Color32, t: f32| {
        Color32::from_rgb(
            (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
            (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
            (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
        )
    };
    p.circle_filled(c, r, mix(col, Color32::BLACK, 0.32));
    for i in 0..18 {
        let t = i as f32 / 17.0;
        p.circle_filled(c + vec2(-r * 0.12 * t, -r * 0.14 * t), r * (0.94 - 0.5 * t), mix(mix(col, Color32::BLACK, 0.2), mix(col, Color32::WHITE, 0.25), t));
    }
    p.circle_filled(c + vec2(-r * 0.22, -r * 0.26), r * 0.14, Color32::from_rgba_unmultiplied(255, 255, 255, 230));
}

/// What happened to an inline value box this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InlineEdit {
    /// Still typing; `true` once the box holds the keyboard (until then, keep asking for focus).
    Editing(bool),
    /// Enter, or a click elsewhere after the text was changed: keep the new text.
    Commit,
    /// Esc, or a click elsewhere without changing anything.
    Cancel,
}

/// A single-line text box for editing a value in place (dimensions, names in the tree).
/// On `focus` it takes the keyboard with all its text selected, so typing replaces the old
/// value. Clicking away keeps a changed value instead of throwing it away.
pub fn inline_edit(ui: &mut egui::Ui, text: &mut String, original: &str, focus: bool, width: f32, hint: &str) -> InlineEdit {
    let out = egui::TextEdit::singleline(text).desired_width(width).hint_text(hint).show(ui);
    let r = out.response;
    let has = holds_keys(ui, &r);
    if focus && !has {
        r.request_focus();
        let end = text.chars().count();
        let mut st = out.state;
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end))));
        st.store(ui.ctx(), r.id);
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return InlineEdit::Cancel;
    }
    if r.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) || text.trim() != original.trim() {
            return InlineEdit::Commit;
        }
        return InlineEdit::Cancel;
    }
    InlineEdit::Editing(has)
}

/// The widget holds the keyboard. Unlike `Response::has_focus`, this does not also ask whether
/// the window has the OS focus: macOS does not always report it (after a file dialog, when the
/// web view had the keys, at start-up), and a box that takes that for "not focused" grabs the
/// focus again every frame, selects its text, eats every Enter and lets each key replace the last.
pub fn holds_keys(ui: &egui::Ui, r: &egui::Response) -> bool {
    ui.memory(|m| m.has_focus(r.id))
}
