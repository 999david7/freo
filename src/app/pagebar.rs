//! Title bar, Datei menu and shortcuts of the screens that fill the whole window with a page:
//! Idee, Notizbuch and Format.
use super::icons::Icon;
use super::ribbon::{self, theme};
use eframe::egui::{self, vec2, Color32, Sense};

pub(super) struct Page<'a> {
    pub name: &'a str,
    pub kind: &'static str,
    pub icon: Icon,
    pub dirty: bool,
    /// the shortcuts are the page's: no dialog is open and nothing is typed into a field
    pub keys: bool,
}

/// What was asked for in the menu or by key.
#[derive(Default, Clone, Copy)]
pub(super) struct Actions {
    pub new: bool,
    pub open: bool,
    pub save: bool,
    pub save_as: bool,
    pub close: bool,
    pub undo: bool,
    pub redo: bool,
}

pub(super) fn show(ctx: &egui::Context, brand: &mut Option<egui::TextureHandle>, window_title: &mut String, page: Page) -> Actions {
    let mut a = Actions::default();
    egui::TopBottomPanel::top("page_title").exact_height(34.0).frame(egui::Frame::NONE.fill(theme::TITLE_BG)).show(ctx, |ui| {
        let rect = ui.max_rect();
        let drag = ui.allocate_rect(rect, Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        ribbon::paint_brand(ui, rect.left_center() + vec2(78.0, 0.0), brand);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, format!("{} – {}", page.name, page.kind), egui::FontId::proportional(14.0), Color32::BLACK);
    });
    let title = format!("{}{} – {} – SolidWork", page.name, if page.dirty { " *" } else { "" }, page.kind);
    if *window_title != title {
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
        *window_title = title;
    }
    ctx.input(|input| {
        use egui::Key;
        if !input.modifiers.command {
            return;
        }
        // saving, opening and closing work while something is typed as well
        a.save = input.key_pressed(Key::S);
        a.save_as = input.modifiers.shift;
        a.open = input.key_pressed(Key::O);
        a.new = input.key_pressed(Key::N) && !input.modifiers.shift;
        a.close = input.key_pressed(Key::W);
        if page.keys && input.key_pressed(Key::Z) {
            (a.undo, a.redo) = (!input.modifiers.shift, input.modifiers.shift);
        }
    });
    egui::TopBottomPanel::top("page_tabs").exact_height(32.0).frame(egui::Frame::NONE.fill(theme::TAB_BG)).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (file_rect, file_tab) = ui.allocate_exact_size(vec2(76.0, 32.0), Sense::click());
            ui.painter().rect_filled(file_rect, 0, super::themes::file_tab());
            ui.painter().text(file_rect.center(), egui::Align2::CENTER_CENTER, "Datei", egui::FontId::proportional(14.0), Color32::WHITE);
            let menu_id = file_tab.id.with("menu");
            if file_tab.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(menu_id));
            }
            egui::popup_below_widget(ui, menu_id, &file_tab, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(150.0);
                let mut hit = "";
                for label in ["Neu", "Öffnen…", "Speichern", "Speichern unter…", "Schließen"] {
                    if ui.button(label).clicked() {
                        hit = label;
                        ui.memory_mut(|memory| memory.close_popup());
                    }
                }
                match hit {
                    "Neu" => a.new = true,
                    "Öffnen…" => a.open = true,
                    "Speichern" => (a.save, a.save_as) = (true, false),
                    "Speichern unter…" => (a.save, a.save_as) = (true, true),
                    "Schließen" => a.close = true,
                    _ => {}
                }
            });
            egui::Frame::NONE.fill(theme::RIB_TOP).inner_margin(egui::Margin::symmetric(18, 7)).show(ui, |ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                super::icons::paint(ui.painter(), icon, page.icon, true);
                ui.add_space(4.0);
                ui.label(egui::RichText::new(page.kind).strong().color(super::themes::accent()));
            });
        });
    });
    a
}
