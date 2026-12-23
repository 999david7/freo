//! App themes (Einstellungen ▸ Darstellung ▸ App-Design): „Original“ with Creo's green File tab
//! and accents, and „Rot“, which shows the same interface with red in place of the green.
//!
//! The code names the original colours and passes them through `tint`. In the original theme that
//! returns them unchanged. Green that carries a meaning is not passed through it and stays green
//! in every theme: „in Ordnung“, the Y axis, selected geometry, circuit boards, colour scales.
//!
//! The theme shown belongs to this window; the standard is kept in the settings and is what
//! SolidWork starts with.

use super::creo::fieldset;
use super::dlgkit::{btn, lbl};
use super::icons::{self, Icon};
use super::ribbon::theme::*;
use super::*;
use eframe::egui::{self, ecolor::Hsva, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    #[default]
    Original,
    Red,
}

impl Theme {
    pub const ALL: [Theme; 2] = [Theme::Original, Theme::Red];

    pub fn name(self) -> &'static str {
        match self {
            Theme::Original => "Original",
            Theme::Red => "Rot",
        }
    }

    /// Name stored in the app settings.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Original => "original",
            Theme::Red => "red",
        }
    }

    pub fn from_key(k: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.key() == k)
    }

    /// `c` as this theme shows it: greens become reds of the same strength, the rest stays.
    pub fn tint(self, c: Color32) -> Color32 {
        if self == Theme::Original {
            return c;
        }
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        // hue, saturation and value of the sRGB numbers (not of linear light)
        let mut h = Hsva::from_rgb([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]);
        if !(75.0..=170.0).contains(&(h.h * 360.0)) || h.s < 0.06 {
            return c;
        }
        h.h = 357.0 / 360.0;
        // red looks darker than green, and pink stronger than pale green
        h.s = if h.v > 0.9 && h.s < 0.3 { h.s * 0.6 } else { (h.s * 1.15).min(1.0) };
        h.v = h.v.powf(0.7);
        let [r, g, b] = h.to_rgb().map(|x| (x * 255.0).round() as u8);
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
}

thread_local! {
    /// the theme the interface is drawn in (everything is painted on the main thread)
    static SHOWN: Cell<Theme> = const { Cell::new(Theme::Original) };
}

pub fn shown() -> Theme {
    SHOWN.get()
}

pub fn show(t: Theme) {
    SHOWN.set(t);
}

/// An original colour as the shown theme has it.
pub fn tint(c: Color32) -> Color32 {
    shown().tint(c)
}

/// The File tab and progress bars.
pub fn file_tab() -> Color32 {
    tint(FILE_GREEN)
}

/// Active tabs, sliders, switches and highlighted text.
pub fn accent() -> Color32 {
    tint(ACCENT)
}

/// Contextual tabs on the dark tab strip.
pub fn tab_light() -> Color32 {
    match shown() {
        Theme::Original => Color32::from_rgb(150, 214, 120),
        Theme::Red => Color32::from_rgb(255, 156, 152),
    }
}

/// Icons whose green means something: ticks, axes, circuit boards, selected geometry, colour scales.
pub fn keeps_green(icon: Icon) -> bool {
    use Icon::*;
    matches!(
        icon,
        Ok | RegenOk | SkCheck | Requirements | GdtAdvisor | EzTol | Csys | AsmDefault | SelFace | SelEdge | DepthSelected
            | FabPcb | PcbGroup | PcbBoard | PcbSchematic | PcbWire | PcbLabel | PcbErc | PcbDrc | PcbUpdate | PcbOutline | PcbTrack
            | PcbVia | PcbZone | PcbFill | Pcb3d | PcbAutoroute | PcbFlip | PcbLayers
            | Slope | ShadedCurvature | Deviation | AnimOptions | Simulate | Flow | PerfOptions | Layers | PrTravel | Globe | Svg
    )
}

impl App {
    /// The theme to start with, from the settings (FREO_DEMO_THEME: for screenshots).
    pub(super) fn start_theme(&mut self, saved: Option<String>) {
        self.creo.theme_std = saved.and_then(|k| Theme::from_key(&k)).unwrap_or_default();
        let demo = std::env::var("FREO_DEMO_THEME").ok().and_then(|k| Theme::from_key(&k));
        show(demo.unwrap_or(self.creo.theme_std));
    }

    /// Einstellungen ▸ Darstellung: a card per theme, and which one is the standard.
    pub(super) fn settings_theme(&mut self, ui: &mut egui::Ui) {
        fieldset(ui, "App-Design", |ui| {
            ui.horizontal(|ui| {
                for t in Theme::ALL {
                    if card(ui, t, t == self.creo.theme_std) {
                        show(t);
                    }
                    ui.add_space(8.0);
                }
            });
            ui.add_space(6.0);
            let (now, std) = (shown(), self.creo.theme_std);
            ui.horizontal(|ui| {
                let can = now != std;
                if btn(ui, "Als Standard festlegen", 150.0, if can { 0 } else { 2 }) && can {
                    self.creo.theme_std = now;
                    self.say(format!("„{}“ ist jetzt das Standard-Design.", now.name()), MsgKind::Success);
                }
                ui.add_space(8.0);
                if can {
                    lbl(ui, &format!("Beim nächsten Start gilt wieder „{}“.", std.name()));
                } else {
                    lbl(ui, &format!("SolidWork startet mit „{}“.", std.name()));
                }
            });
        });
    }
}

/// A theme as a small picture of the window with its name; true when clicked.
fn card(ui: &mut egui::Ui, t: Theme, standard: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(236.0, 104.0), Sense::click());
    let resp = resp.on_hover_text(format!("Design „{}“ anzeigen", t.name()));
    let on = shown() == t;
    let p = ui.painter();
    p.rect_filled(r, 3.0, if on { SEL_BG } else { Color32::WHITE });
    if !on {
        super::anim::hover_fill(p, r, 3.0, &resp, true, HOVER_BG);
    }
    p.rect_stroke(r, 3.0, Stroke::new(if on { 2.0_f32 } else { 1.0 }, if on { SEL_BORDER } else { BORDER }), StrokeKind::Inside);

    let win = Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(r.width() - 16.0, 64.0));
    let strip = Rect::from_min_size(win.min, vec2(win.width(), 20.0));
    let font = FontId::proportional(11.0);
    // the picture is drawn in its own theme, whichever is shown
    let before = shown();
    show(t);
    p.rect_filled(win, 0.0, RIB_TOP);
    p.rect_filled(strip, 0.0, TAB_BG);
    let tab = |x: f32, w: f32| Rect::from_min_size(pos2(strip.left() + x, strip.top()), vec2(w, strip.height()));
    let text = |r: Rect, s: &str, c: Color32| {
        p.text(r.center(), Align2::CENTER_CENTER, s, font.clone(), c);
    };
    p.rect_filled(tab(0.0, 44.0), 0.0, file_tab());
    text(tab(0.0, 44.0), "Datei", Color32::WHITE);
    p.rect_filled(tab(44.0, 52.0), 0.0, RIB_TOP);
    text(tab(44.0, 52.0), "Modell", accent());
    text(tab(96.0, 52.0), "Analyse", TAB_TEXT);
    text(tab(148.0, 52.0), "Skizze", tab_light());
    for (i, icon) in [Icon::Open, Icon::Regenerate, Icon::Assembly, Icon::Export, Icon::Player].into_iter().enumerate() {
        let c = pos2(win.left() + 24.0 + i as f32 * 43.0, strip.bottom() + 22.0);
        icons::paint(p, Rect::from_center_size(c, vec2(26.0, 26.0)), icon, true);
    }
    show(before);
    p.rect_stroke(win, 0.0, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);

    let y = (win.bottom() + r.bottom()) / 2.0;
    p.text(pos2(win.left(), y), Align2::LEFT_CENTER, t.name(), FontId::proportional(14.0), TEXT);
    if standard {
        p.text(pos2(win.right(), y), Align2::RIGHT_CENTER, "Standard", FontId::proportional(12.5), LABEL);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_keeps_every_colour() {
        for c in [FILE_GREEN, ACCENT, SEL_BG, Color32::from_rgba_unmultiplied(20, 200, 70, 90)] {
            assert_eq!(Theme::Original.tint(c), c);
        }
    }

    #[test]
    fn red_turns_green_to_red_and_nothing_else() {
        for c in [FILE_GREEN, ACCENT, Color32::from_rgb(48, 160, 60), Color32::from_rgb(28, 112, 38), Color32::from_rgb(230, 248, 212)] {
            let t = Theme::Red.tint(c);
            assert!(t.r() > t.g() && t.r() > t.b(), "{c:?} -> {t:?}");
        }
        for c in [TITLE_BG, TAB_BG, PANEL_BG, TEXT, SEL_BG, SEL_BORDER, DATUM, Color32::WHITE, Color32::BLACK, Color32::from_rgb(214, 56, 44)] {
            assert_eq!(Theme::Red.tint(c), c);
        }
    }

    #[test]
    fn key_round_trip() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_key(t.key()), Some(t));
        }
        assert_eq!(Theme::from_key("blau"), None);
    }
}
