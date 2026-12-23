//! Einstellungen ▸ Tastenkürzel, Maus, Trackpad and Tastatur.

use super::camera::Camera;
use super::creo::{fieldset, PickMode};
use super::dlgkit::{btn, chk, combo, combo_h, field, lbl, lbl_bold, radio};
use super::keymap::{Act, Chord, Held, Kind, DEFS};
use super::navinput::{self, Device, DeviceChoice, InputPrefs, Move, NavPrefs, View, DRAGS, DRAG_MODS, PRESETS, SCROLL_MODS};
use super::ribbon::theme::*;
use super::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};

/// A combination asked for that belongs to another command.
#[derive(Clone, Copy, Debug)]
pub struct Clash {
    act: Act,
    slot: usize,
    chord: Chord,
    other: Act,
}

/// The input settings and the state of their pages.
#[derive(Default)]
pub struct InputUi {
    pub prefs: InputPrefs,
    pub(super) published: Option<Arc<InputPrefs>>,
    pub(super) held: Held,
    /// commands for `App::run_command` in this frame
    pub(super) queue: Vec<Act>,
    /// the place (command, first or second key) that waits for a key press
    pub capture: Option<(Act, usize)>,
    pub clash: Option<Clash>,
    note: Option<&'static str>,
    search: String,
    group: usize,
    only_changed: bool,
    cam: Camera,
    tried: String,
}

impl InputUi {
    /// The key pressed while a place waits for one.
    pub(super) fn captured(&mut self, ch: Chord) {
        let Some((act, slot)) = self.capture else { return };
        self.note = None;
        if ch.key == egui::Key::Escape {
            self.capture = None;
        } else if let Some(why) = ch.reserved() {
            self.note = Some(why);
        } else {
            self.capture = None;
            match self.prefs.keys.conflict(act, ch) {
                Some(other) => self.clash = Some(Clash { act, slot, chord: ch, other }),
                None => self.prefs.keys.assign(act, slot, Some(ch)),
            }
        }
    }

    /// The answer to a clash: take the combination from the other command, or leave both.
    pub(super) fn settle(&mut self, take: bool) {
        if let Some(c) = self.clash.take().filter(|_| take) {
            self.prefs.keys.free(c.act, c.chord);
            self.prefs.keys.assign(c.act, c.slot, Some(c.chord));
        }
    }

    fn ask(&mut self, act: Act, slot: usize) {
        self.capture = Some((act, slot));
        self.clash = None;
        self.note = None;
    }
}

const ROW: f32 = 30.0;
const CHIP: f32 = 124.0;

/// One place for a key. Returns (clicked, cleared).
fn chip(ui: &egui::Ui, r: Rect, id: egui::Id, text: &str, waiting: bool, locked: bool) -> (bool, bool) {
    let resp = ui.interact(r, id, if locked { Sense::hover() } else { Sense::click() });
    let x = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(18.0, 18.0));
    let over = !locked && ui.rect_contains_pointer(r);
    let clear = over && !text.is_empty() && !waiting;
    let p = ui.painter();
    let (fill, edge) = if waiting {
        (SEL_BG, SEL_BORDER)
    } else if locked {
        (Color32::from_rgb(240, 241, 242), SEP)
    } else if over {
        (HOVER_BG, HOVER_BORDER)
    } else {
        (Color32::from_rgb(250, 250, 250), SEP)
    };
    p.rect_filled(r, 3.0, fill);
    p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    let (t, col) = if waiting {
        ("Taste drücken …", TEXT)
    } else if text.is_empty() {
        ("–", DIM_TEXT)
    } else {
        (text, if locked { LABEL } else { TEXT })
    };
    p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.5), col);
    let mut cleared = false;
    if clear {
        let rx = ui.interact(x, id.with("x"), Sense::click()).on_hover_text("Kürzel entfernen");
        let st = Stroke::new(1.6_f32, if rx.hovered() { Color32::from_rgb(214, 48, 40) } else { LABEL });
        p.line_segment([x.center() - vec2(3.5, 3.5), x.center() + vec2(3.5, 3.5)], st);
        p.line_segment([x.center() + vec2(-3.5, 3.5), x.center() + vec2(3.5, -3.5)], st);
        cleared = rx.clicked();
    }
    if locked {
        resp.on_hover_text("Diese Taste gilt immer. Rechts lässt sich eine weitere festlegen.");
        return (false, false);
    }
    (resp.clicked() && !cleared, cleared)
}

/// A slider in percent with its name in front.
fn speed(ui: &mut egui::Ui, name: &str, v: &mut f32) {
    slider(ui, name, v, 0.2..=3.0, |s| {
        s.custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
            .custom_parser(|t| t.trim().trim_end_matches('%').trim().replace(',', ".").parse::<f64>().ok().map(|v| v / 100.0))
            .step_by(0.05)
    });
}

fn slider<'a>(ui: &mut egui::Ui, name: &str, v: &'a mut f32, range: std::ops::RangeInclusive<f32>, look: impl FnOnce(egui::Slider<'a>) -> egui::Slider<'a>) {
    ui.horizontal(|ui| {
        label_cell(ui, name, 190.0);
        ui.spacing_mut().slider_width = 200.0;
        ui.add(look(egui::Slider::new(v, range)));
    });
}

fn label_cell(ui: &mut egui::Ui, t: &str, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, t, FontId::proportional(14.0), TEXT);
}

fn head_row(ui: &mut egui::Ui, first: f32, heads: &[&str], w: f32) {
    ui.horizontal(|ui| {
        label_cell(ui, "", first);
        for h in heads {
            let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
            // the signs alone are hard to read at this size
            let t = match *h {
                "⇧" => "⇧ Umschalt",
                "⌃" => "⌃ Ctrl",
                "⌥" => "⌥ Option",
                t => t,
            };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.0), LABEL);
        }
    });
}

fn move_combo(ui: &mut egui::Ui, key: &str, w: f32, m: &mut Move) {
    let names = Move::ALL.map(|m| m.name());
    let mut cur = Move::ALL.iter().position(|x| x == m).unwrap_or(0);
    if combo_h(ui, key, w, 28.0, &mut cur, &names, true, None) {
        *m = Move::ALL[cur];
    }
}

fn scroll_row(ui: &mut egui::Ui, key: &str, first: f32, name: &str, row: &mut [Move; 3]) {
    head_row(ui, first, &SCROLL_MODS, 110.0);
    ui.horizontal(|ui| {
        label_cell(ui, name, first);
        for (i, m) in row.iter_mut().enumerate() {
            move_combo(ui, &format!("{key}{i}"), 110.0, m);
        }
    });
    ui.add_space(3.0);
    lbl(ui, "Mit ⌘ oder ⌃ zoomt Scrollen immer.");
}

/// Chooses the command of a button; `cur` holds its name in the settings, "" for none.
fn act_combo(ui: &mut egui::Ui, name: &str, cur: &mut String) {
    let list: Vec<&keymap::Def> = DEFS.iter().filter(|d| !matches!(d.group, "Skizze" | "2D-Konstruktion" | "Leiterplatte" | "Fertigung")).collect();
    let names: Vec<String> = std::iter::once("Nichts".to_string()).chain(list.iter().map(|d| format!("{}: {}", d.group, d.name))).collect();
    let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let mut at = list.iter().position(|d| d.id == cur).map_or(0, |i| i + 1);
    ui.horizontal(|ui| {
        label_cell(ui, name, 190.0);
        if combo_h(ui, name, 320.0, 28.0, &mut at, &names, true, None) {
            *cur = at.checked_sub(1).map(|i| list[i].id.to_string()).unwrap_or_default();
        }
    });
}

impl App {
    pub(super) fn settings_keys(&mut self, ui: &mut egui::Ui) {
        let inp = &mut self.input;
        let groups: Vec<&str> = DEFS.iter().fold(vec!["Alle Bereiche"], |mut v, d| {
            if v.last() != Some(&d.group) {
                v.push(d.group);
            }
            v
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let r = field(ui, &mut inp.search, 200.0, true);
            if inp.search.is_empty() && !r.has_focus() {
                ui.painter().text(r.rect.left_center() + vec2(9.0, 0.0), Align2::LEFT_CENTER, "Befehl oder Taste suchen", FontId::proportional(13.5), DIM_TEXT);
            }
            combo(ui, "key_group", 180.0, &mut inp.group, &groups, true, None);
            chk(ui, &mut inp.only_changed, "Nur geänderte", true);
        });
        ui.add_space(6.0);
        // the question or remark about the combination just pressed
        let remark = match (&inp.clash, inp.note) {
            (Some(c), _) => Some(format!("{} gehört schon zu „{}“.", c.chord.show(), c.other.def().name)),
            (None, Some(n)) => Some(format!("Nicht möglich: {n}.")),
            _ => None,
        };
        if let Some(t) = remark {
            egui::Frame::NONE
                .fill(Color32::from_rgb(255, 244, 214))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(226, 190, 104)))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(560.0);
                    ui.horizontal(|ui| {
                        lbl(ui, &t);
                        if let Some(c) = inp.clash {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                // Enter stays with the other command when it cannot give it up
                                let can = c.other.def().kind != Kind::Fixed || !c.other.def().keys.contains(&c.chord);
                                if btn(ui, "Abbrechen", 80.0, 0) {
                                    inp.settle(false);
                                } else if can && btn(ui, "Hierher übernehmen", 90.0, 1) {
                                    inp.settle(true);
                                }
                            });
                        }
                    });
                });
            ui.add_space(6.0);
        }
        let find = inp.search.trim().to_lowercase();
        let keys = inp.prefs.keys.clone();
        let rows: Vec<&keymap::Def> = DEFS
            .iter()
            .filter(|d| inp.group == 0 || groups[inp.group] == d.group)
            .filter(|d| !inp.only_changed || keys.changed(d.act))
            .filter(|d| find.is_empty() || d.name.to_lowercase().contains(&find) || keys.keys(d.act).iter().any(|c| c.show().to_lowercase().contains(&find)))
            .collect();
        let h = (ui.available_height() - 40.0).clamp(120.0, 420.0);
        egui::Frame::NONE.fill(Color32::WHITE).stroke(Stroke::new(1.0_f32, SEP)).show(ui, |ui| {
            // rows end at the frame, not a few points below it
            ui.visuals_mut().clip_rect_margin = 0.0;
            egui::ScrollArea::vertical().id_salt("key_list").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if rows.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| lbl(ui, if inp.only_changed && find.is_empty() { "Alle Kürzel sind auf Standard." } else { "Kein Befehl gefunden." }));
                }
                let mut group = "";
                for d in rows {
                    if d.group != group {
                        group = d.group;
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            lbl_bold(ui, group);
                        });
                        ui.add_space(3.0);
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let p = ui.painter();
                    p.line_segment([r.left_bottom() + vec2(8.0, 0.0), r.right_bottom() - vec2(8.0, 0.0)], Stroke::new(1.0_f32, Color32::from_rgb(232, 234, 236)));
                    p.text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, d.name, FontId::proportional(14.0), TEXT);
                    let right = r.right() - 40.0;
                    let have = keys.keys(d.act);
                    for slot in 0..2 {
                        let left = right - (2 - slot) as f32 * (CHIP + 6.0);
                        let cr = Rect::from_min_size(pos2(left, r.top() + 3.0), vec2(CHIP, ROW - 6.0));
                        let text = have.get(slot).map(|c| c.show()).unwrap_or_default();
                        let (hit, clear) = chip(ui, cr, ui.id().with((d.id, slot)), &text, inp.capture == Some((d.act, slot)), slot == 0 && d.kind == Kind::Fixed);
                        if clear {
                            inp.prefs.keys.assign(d.act, slot, None);
                        } else if hit {
                            inp.ask(d.act, slot);
                        }
                    }
                    if keys.changed(d.act) {
                        let br = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(24.0, 24.0));
                        let resp = ui.interact(br, ui.id().with((d.id, "reset")), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(br, 3.0, HOVER_BG);
                        }
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, "↺", FontId::proportional(17.0), LABEL);
                        let std: Vec<String> = d.keys.iter().map(|c| c.show()).collect();
                        if resp.on_hover_text(format!("Standard: {}", if std.is_empty() { "kein Kürzel".into() } else { std.join(", ") })).clicked() {
                            // a default another command has taken meanwhile comes back to this one
                            for c in d.keys {
                                inp.prefs.keys.free(d.act, *c);
                            }
                            inp.prefs.keys.reset(d.act);
                        }
                    }
                }
                ui.add_space(6.0);
            });
        });
        ui.add_space(6.0);
        let n = keys.count_changed();
        let (mut out, mut load) = (false, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if btn(ui, "Alle zurücksetzen", 100.0, if n > 0 { 0 } else { 2 }) && n > 0 {
                inp.prefs.keys = Default::default();
                inp.clash = None;
            }
            out = btn(ui, "Exportieren …", 90.0, 0);
            load = btn(ui, "Importieren …", 90.0, 0);
            lbl(
                ui,
                &match n {
                    0 => "Standard".to_string(),
                    1 => "1 Befehl geändert".to_string(),
                    n => format!("{n} Befehle geändert"),
                },
            );
        });
        if out {
            self.input_export();
        }
        if load {
            self.input_import();
        }
    }

    /// Keys, mouse and trackpad in one file, to take along to another computer.
    fn input_export(&mut self) {
        let text = serde_json::to_string_pretty(&self.input.prefs).unwrap_or_default();
        self.pick(PickMode::Save, "Eingabe-Einstellungen exportieren", "Tasten, Maus und Trackpad (.json)", &["json"], None, "solidwork-eingabe.json", move |app, mut path| {
            if path.extension().is_none() {
                path.set_extension("json");
            }
            match std::fs::write(&path, text) {
                Ok(()) => app.say(format!("Eingabe-Einstellungen gespeichert: {}", path.display()), MsgKind::Success),
                Err(e) => app.say(format!("Export fehlgeschlagen: {e}"), MsgKind::Error),
            }
        });
    }

    fn input_import(&mut self) {
        self.pick(PickMode::Open, "Eingabe-Einstellungen importieren", "Tasten, Maus und Trackpad (.json)", &["json"], None, "", |app, path| {
            match std::fs::read_to_string(&path).ok().filter(|t| t.contains("\"nav\"") || t.contains("\"keys\"")).and_then(|t| InputPrefs::from_json(&t)) {
                Some(p) => {
                    app.input.prefs = p;
                    app.input.clash = None;
                    app.say("Eingabe-Einstellungen übernommen.", MsgKind::Success);
                }
                None => app.say("Die Datei enthält keine Eingabe-Einstellungen von SolidWork.", MsgKind::Error),
            }
        });
    }

    pub(super) fn settings_mouse(&mut self, ui: &mut egui::Ui) {
        let n = &mut self.input.prefs.nav;
        fieldset(ui, "Belegung im Grafikfenster", |ui| {
            ui.horizontal(|ui| {
                label_cell(ui, "Wie in", 140.0);
                let mut names: Vec<&str> = PRESETS.iter().map(|p| p.0).collect();
                let now = n.preset();
                if now.is_none() {
                    names.push("Eigene Belegung");
                }
                let mut cur = now.unwrap_or(PRESETS.len());
                if combo_h(ui, "nav_preset", 260.0, 28.0, &mut cur, &names, true, None) && cur < PRESETS.len() {
                    n.set_preset(cur);
                }
            });
            ui.add_space(4.0);
            // a combo adds the spacing twice: none, so that the columns stay under their heads
            ui.spacing_mut().item_spacing.x = 0.0;
            head_row(ui, 112.0, &DRAG_MODS, 112.0);
            for (i, name) in DRAGS.iter().enumerate() {
                ui.horizontal(|ui| {
                    label_cell(ui, name, 112.0);
                    let cols = if i == 2 { 3 } else { 4 };
                    for (k, m) in n.drag[i][..cols].iter_mut().enumerate() {
                        move_combo(ui, &format!("drag{i}{k}"), 112.0, m);
                    }
                });
            }
            ui.add_space(3.0);
            lbl(ui, "Taste gedrückt halten und ziehen. Die linke Taste wählt aus.");
        });
        ui.add_space(4.0);
        fieldset(ui, "Mausrad", |ui| {
            scroll_row(ui, "wheel", 125.0, "Rad drehen", &mut n.scroll[0]);
            ui.add_space(4.0);
            speed(ui, "Zoomgeschwindigkeit", &mut n.zoom_speed[0]);
            speed(ui, "Listen und Fenster scrollen", &mut n.list_speed);
            chk(ui, &mut n.flip_zoom[0], "Zoomrichtung umkehren", true);
            chk(ui, &mut n.flip_move[0], "Dreh- und Verschieberichtung umkehren", true);
            chk(ui, &mut n.smooth_wheel, "Weich ausrollen", true);
            chk(ui, &mut n.zoom_at_pointer, "Zum Mauszeiger zoomen (sonst zur Bildmitte)", true);
        });
        ui.add_space(4.0);
        fieldset(ui, "Drehen und Verschieben", |ui| {
            speed(ui, "Drehgeschwindigkeit", &mut n.orbit_speed);
            speed(ui, "Verschiebegeschwindigkeit", &mut n.pan_speed);
            ui.horizontal(|ui| {
                label_cell(ui, "Drehart", 190.0);
                if radio(ui, !n.upright, "Frei", true) {
                    n.upright = false;
                }
                ui.add_space(8.0);
                if radio(ui, n.upright, "Drehteller (Hochachse bleibt senkrecht)", true) {
                    n.upright = true;
                }
            });
            chk(ui, &mut n.flip_x, "Links und rechts vertauschen", true);
            chk(ui, &mut n.flip_y, "Oben und unten vertauschen", true);
        });
        ui.add_space(4.0);
        let p = &mut self.input.prefs;
        fieldset(ui, "Zusätzliche Tasten", |ui| {
            act_combo(ui, "Doppelklick mittlere Taste", &mut p.middle_double);
            act_combo(ui, "Daumentaste zurück", &mut p.side_back);
            act_combo(ui, "Daumentaste vor", &mut p.side_forward);
        });
        ui.add_space(4.0);
        let n = &mut p.nav;
        fieldset(ui, "Klicken", |ui| {
            slider(ui, "Zeit für Doppelklick", &mut n.double_click, 0.15..=0.8, |s| s.suffix(" s").fixed_decimals(2).step_by(0.05));
            slider(ui, "Klick wird zum Ziehen ab", &mut n.click_dist, 2.0..=16.0, |s| s.suffix(" px").fixed_decimals(0).step_by(1.0));
        });
        ui.add_space(4.0);
        self.input_test(ui);
        ui.add_space(8.0);
        if btn(ui, "Maus auf Standard zurücksetzen", 120.0, 0) {
            let d = InputPrefs::default();
            let (pad, old) = (&d.nav, self.input.prefs.nav.clone());
            // the trackpad page and the view keys keep what is set there
            self.input.prefs.nav = NavPrefs {
                scroll: [pad.scroll[0], old.scroll[1]],
                zoom_speed: [1.0, old.zoom_speed[1]],
                flip_zoom: [false, old.flip_zoom[1]],
                flip_move: [false, old.flip_move[1]],
                pinch: old.pinch,
                pinch_speed: old.pinch_speed,
                device: old.device,
                key_turn: old.key_turn,
                key_move: old.key_move,
                key_zoom: old.key_zoom,
                ..d.nav.clone()
            };
            (self.input.prefs.middle_double, self.input.prefs.side_back, self.input.prefs.side_forward) = (d.middle_double, d.side_back, d.side_forward);
        }
    }

    pub(super) fn settings_pad(&mut self, ui: &mut egui::Ui) {
        let n = &mut self.input.prefs.nav;
        fieldset(ui, "Zwei-Finger-Scrollen im Grafikfenster", |ui| {
            scroll_row(ui, "pad", 125.0, "Zwei Finger", &mut n.scroll[1]);
            ui.add_space(4.0);
            speed(ui, "Zoomgeschwindigkeit", &mut n.zoom_speed[1]);
            chk(ui, &mut n.flip_zoom[1], "Zoomrichtung umkehren", true);
            chk(ui, &mut n.flip_move[1], "Dreh- und Verschieberichtung umkehren", true);
            lbl(ui, "Wie schnell gedreht und verschoben wird, steht auf der Seite „Maus“.");
        });
        ui.add_space(4.0);
        fieldset(ui, "Zusammenziehen (Pinch)", |ui| {
            chk(ui, &mut n.pinch, "Mit zwei Fingern auf- und zuziehen zoomt", true);
            let on = n.pinch;
            ui.add_enabled_ui(on, |ui| speed(ui, "Geschwindigkeit", &mut n.pinch_speed));
        });
        ui.add_space(4.0);
        fieldset(ui, "Erkennung", |ui| {
            for (d, t) in
                [(DeviceChoice::Auto, "Automatisch unterscheiden"), (DeviceChoice::Wheel, "Immer als Mausrad behandeln"), (DeviceChoice::Pad, "Immer als Trackpad behandeln")]
            {
                if radio(ui, n.device == d, t, true) {
                    n.device = d;
                }
            }
            lbl(ui, "Mäuse mit Touchfläche oder feinem Rad melden sich oft als Trackpad.");
        });
        ui.add_space(4.0);
        self.input_test(ui);
        ui.add_space(8.0);
        if btn(ui, "Trackpad auf Standard zurücksetzen", 120.0, 0) {
            let (d, n) = (NavPrefs::default(), &mut self.input.prefs.nav);
            (n.scroll[1], n.zoom_speed[1], n.flip_zoom[1], n.flip_move[1]) = (d.scroll[1], d.zoom_speed[1], d.flip_zoom[1], d.flip_move[1]);
            (n.pinch, n.pinch_speed, n.device) = (d.pinch, d.pinch_speed, d.device);
        }
    }

    pub(super) fn settings_keyboard(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.input.prefs;
        fieldset(ui, "Verhalten", |ui| {
            chk(ui, &mut p.single_keys, "Kürzel aus einer einzelnen Taste verwenden (R, X, S …)", true);
            if cfg!(target_os = "macos") {
                chk(ui, &mut p.ctrl_is_cmd, "⌃ (ctrl) wie ⌘ verwenden, z. B. ⌃S zum Speichern", true);
            }
        });
        ui.add_space(4.0);
        let n = &mut p.nav;
        fieldset(ui, "Ansicht mit der Tastatur bewegen", |ui| {
            slider(ui, "Drehen pro Tastendruck", &mut n.key_turn, 1.0..=90.0, |s| s.suffix("°").fixed_decimals(0).step_by(1.0));
            slider(ui, "Verschieben pro Tastendruck", &mut n.key_move, 1.0..=50.0, |s| s.suffix(" %").fixed_decimals(0).step_by(1.0));
            slider(ui, "Zoomen pro Tastendruck", &mut n.key_zoom, 2.0..=100.0, |s| s.suffix(" %").fixed_decimals(0).step_by(1.0));
            lbl(ui, "Die Tasten dafür stehen auf der Seite „Tastenkürzel“ unter „Ansicht“.");
        });
        ui.add_space(4.0);
        fieldset(ui, "Übersicht", super::dialogs::controls_grid);
        ui.add_space(8.0);
        if btn(ui, "Tastatur auf Standard zurücksetzen", 120.0, 0) {
            let d = InputPrefs::default();
            (p.single_keys, p.ctrl_is_cmd) = (d.single_keys, d.ctrl_is_cmd);
            (p.nav.key_turn, p.nav.key_move, p.nav.key_zoom) = (d.nav.key_turn, d.nav.key_move, d.nav.key_zoom);
        }
    }

    /// A cube to try the settings on, with the name of what the input just did.
    fn input_test(&mut self, ui: &mut egui::Ui) {
        fieldset(ui, "Ausprobieren", |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::click_and_drag());
            super::ui::no_hand(ui.ctx(), resp.id);
            let nav = navinput::read(ui, &resp, View::Space { left: false }, true);
            if resp.hovered() {
                // the page itself stays where it is while the cube is tried
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
            let inp = &mut self.input;
            nav.apply(&mut inp.cam, r);
            if resp.double_clicked() {
                inp.cam = Camera::default();
            }
            let what = [(nav.orbit != egui::Vec2::ZERO, Move::Orbit), (nav.pan != egui::Vec2::ZERO, Move::Pan), (nav.zoom != 1.0 || nav.zoom_mid != 1.0, Move::Zoom)];
            if let Some((_, m)) = what.into_iter().find(|w| w.0) {
                let from = if nav.dragging {
                    "Ziehen"
                } else if navinput::device(ui.ctx()) == Device::Pad {
                    "Trackpad"
                } else {
                    "Mausrad"
                };
                inp.tried = format!("{from}: {}", m.name());
            }
            let p = ui.painter_at(r);
            p.rect_filled(r, 2.0, Color32::WHITE);
            p.rect_stroke(r, 2.0, Stroke::new(1.0_f32, SEP), StrokeKind::Inside);
            let at = |x: f64, y: f64, z: f64| inp.cam.project(crate::kernel::math::V3::new(x, y, z) * 55.0, (r.width(), r.height())).map(|s| r.min + vec2(s.0, s.1));
            let line = |a: Option<egui::Pos2>, b: Option<egui::Pos2>, st: Stroke| {
                if let (Some(a), Some(b)) = (a, b) {
                    p.line_segment([a, b], st);
                }
            };
            let edge = Stroke::new(1.6_f32, Color32::from_rgb(70, 110, 160));
            for (a, b) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                line(at(-1.0, a, b), at(1.0, a, b), edge);
                line(at(a, -1.0, b), at(a, 1.0, b), edge);
                line(at(a, b, -1.0), at(a, b, 1.0), edge);
            }
            for (v, col) in
                [((0.7, 0.0, 0.0), Color32::from_rgb(208, 60, 50)), ((0.0, 0.7, 0.0), Color32::from_rgb(60, 150, 60)), ((0.0, 0.0, 0.7), Color32::from_rgb(50, 100, 210))]
            {
                line(at(0.0, 0.0, 0.0), at(v.0, v.1, v.2), Stroke::new(2.2_f32, col));
            }
            let t = if inp.tried.is_empty() { "Hier ziehen, scrollen oder zoomen. Doppelklick stellt den Würfel zurück." } else { &inp.tried };
            p.text(r.left_bottom() + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, t, FontId::proportional(13.5), LABEL);
        });
    }
}
