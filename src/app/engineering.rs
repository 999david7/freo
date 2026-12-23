//! Engineering workspace window (Anwendungen ▸ Engineering): machine-element calculations with
//! formulas, assumptions and warnings, and the parametric component generators. The back end
//! is `crate::eng`; this file holds only the dialog.

use super::dlgkit::{btn, combo, cwin, hline, lbl, lbl_bold, lbl_dim, pad};
use super::*;
use crate::eng::{self, generators, Args};
use eframe::egui::{self, pos2, vec2, Color32, RichText};

#[derive(Default)]
pub struct EngUi {
    pub open: bool,
    /// 0 = Berechnungen, 1 = Bauteilgenerator
    pub page: usize,
    pub calc: usize,
    /// field values per calculation, filled with the defaults on first use
    pub calc_vals: std::collections::HashMap<&'static str, Vec<String>>,
    pub imperial: bool,
    pub gen_kind: usize,
    pub gen_vals: std::collections::HashMap<&'static str, Vec<String>>,
    pub mat_query: String,
    pub mat_sel: usize,
    /// loaded on first use (built-in and user records, and a load error)
    pub mats: Option<(Vec<eng::materials::Material>, Option<String>)>,
    /// Projekt page: check-in comment, new project name
    pub pdm_msg: String,
    pub pdm_name: String,
}

/// Vault actions on the open file (Projekt page).
#[derive(Clone, Debug, PartialEq)]
pub enum PdmAction {
    Init(String),
    Add,
    CheckOut,
    CheckIn(String),
    Undo,
    Release,
    Revise,
}

fn values<'a>(map: &'a mut std::collections::HashMap<&'static str, Vec<String>>, key: &'static str, fields: &[(&str, &str, &str)]) -> &'a mut Vec<String> {
    let v = map.entry(key).or_insert_with(|| fields.iter().map(|f| f.1.to_string()).collect());
    v.resize(fields.len(), String::new());
    v
}

fn args(fields: &[(&str, &str, &str)], vals: &[String]) -> Args {
    Args(fields.iter().zip(vals).map(|(f, v)| (f.0.to_string(), v.clone())).collect())
}

impl App {
    pub fn eng_window(&mut self, ctx: &egui::Context) {
        let mut generate: Option<generators::GeneratorSpec> = None;
        let mut rebuild = false;
        let mut report: Option<(String, String)> = None;
        let mut assign_density: Option<(String, f64)> = None;
        let mut planetary: Option<eng::planetary::PlanetarySpec> = None;
        let mut pdm: Option<PdmAction> = None;
        let file = self.path.clone();
        let dirty = self.dirty;
        let user = crate::pdm::current_user();
        let density_now = self.data.density * 1e9;
        let has_generator = !self.in_asm() && self.data.apps.generator.is_some();
        let gen_label = self.data.apps.generator.as_ref().map(|g| g.spec.label()).unwrap_or("");
        let e = &mut self.apps.eng;
        let open = cwin(ctx, "apps_eng", "Engineering – Berechnungen und Bauteilgeneratoren", pos2(360.0, 110.0), 760.0, |ui| {
            pad(ui, 10.0, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                super::dlgkit::tabs(ui, &mut e.page, &["Berechnungen", "Bauteilgenerator", "Werkstoffe", "Projekt"], 4);
                if e.page == 3 {
                    match &file {
                        None => {
                            lbl_dim(ui, "Die Datei ist noch nicht gespeichert: zuerst speichern, dann einem Projekt hinzufügen.");
                        }
                        Some(f) => {
                            let dir = f.parent().map(|d| d.to_path_buf()).unwrap_or_default();
                            match crate::pdm::Project::find(&dir) {
                                Err(_) => {
                                    lbl(ui, &format!("{} gehört zu keinem Projekt.", dir.display()));
                                    ui.horizontal(|ui| {
                                        lbl(ui, "Projektname:");
                                        ui.add(dlgkit::edit(&mut e.pdm_name).desired_width(180.0));
                                        if btn(ui, "Projekt hier anlegen", 170.0, 0) && !e.pdm_name.trim().is_empty() {
                                            pdm = Some(PdmAction::Init(e.pdm_name.trim().to_string()));
                                        }
                                    });
                                }
                                Ok(p) => {
                                    let m = p.manifest();
                                    lbl_bold(ui, &format!("Projekt {} · {}", m.as_ref().map(|m| m.name.clone()).unwrap_or_default(), p.root.display()));
                                    let item = p.item_path(f).ok();
                                    let st = p.status().unwrap_or_default();
                                    let mine = item.as_ref().and_then(|i| st.iter().find(|s| &s.path == i));
                                    lbl_dim(ui, &format!("Benutzer: {user} (Umgebungsvariable SOLIDWORK_USER ändert ihn)"));
                                    match mine {
                                        None => {
                                            if btn(ui, "Datei dem Projekt hinzufügen", 220.0, 0) {
                                                pdm = Some(PdmAction::Add);
                                            }
                                        }
                                        Some(s) => {
                                            lbl(ui, &format!("Diese Datei: Revision {} · {}{}", s.revision, s.state.name(), s.locked_by.as_ref().map(|u| format!(" · ausgecheckt von {u}")).unwrap_or_default()));
                                            let mine_lock = s.locked_by.as_deref() == Some(user.as_str());
                                            ui.horizontal(|ui| {
                                                if s.locked_by.is_none() && s.state == crate::pdm::State::InWork && btn(ui, "Auschecken", 110.0, 0) {
                                                    pdm = Some(PdmAction::CheckOut);
                                                }
                                                if mine_lock {
                                                    ui.add(dlgkit::edit(&mut e.pdm_msg).hint_text("Kommentar").desired_width(220.0));
                                                    if btn(ui, "Einchecken", 110.0, 0) {
                                                        pdm = Some(PdmAction::CheckIn(std::mem::take(&mut e.pdm_msg)));
                                                    }
                                                    if btn(ui, "Verwerfen", 100.0, 0) {
                                                        pdm = Some(PdmAction::Undo);
                                                    }
                                                }
                                                if s.locked_by.is_none() && s.state == crate::pdm::State::InWork && btn(ui, "Freigeben", 100.0, 0) {
                                                    pdm = Some(PdmAction::Release);
                                                }
                                                if s.state == crate::pdm::State::Released && btn(ui, "Neue Revision öffnen", 170.0, 0) {
                                                    pdm = Some(PdmAction::Revise);
                                                }
                                            });
                                            if mine_lock && dirty {
                                                lbl_dim(ui, "Ungespeicherte Änderungen werden beim Einchecken zuerst gespeichert.");
                                            }
                                            if let Ok(h) = p.history(f) {
                                                egui::Grid::new("pdm_hist").num_columns(4).striped(true).show(ui, |ui| {
                                                    for r in h.iter().rev().take(8) {
                                                        lbl(ui, &format!("Rev. {}", r.n));
                                                        lbl(ui, &r.user);
                                                        lbl(ui, &format!("{} B", r.size));
                                                        lbl(ui, &format!("{}{}", r.comment, if r.released { "  [freigegeben]" } else { "" }));
                                                        ui.end_row();
                                                    }
                                                });
                                            }
                                        }
                                    }
                                    hline(ui);
                                    egui::ScrollArea::vertical().id_salt("pdm_items").max_height(180.0).show(ui, |ui| {
                                        for s in &st {
                                            lbl(ui, &format!("{:<36}  Rev. {}  {}{}{}", s.path, s.revision, s.state.name(), if s.missing { " · fehlt" } else if s.modified { " · geändert" } else { "" }, s.locked_by.as_ref().map(|u| format!(" · {u}")).unwrap_or_default()));
                                        }
                                    });
                                }
                            }
                        }
                    }
                } else if e.page == 2 {
                    let (mats, err) = e.mats.get_or_insert_with(eng::materials::all);
                    if let Some(err) = err {
                        ui.label(RichText::new(format!("Eigene Werkstoffe nicht geladen: {err}")).color(Color32::from_rgb(190, 40, 40)));
                    }
                    ui.horizontal(|ui| {
                        lbl(ui, "Suchen:");
                        ui.add(dlgkit::edit(&mut e.mat_query).desired_width(220.0));
                        lbl_dim(ui, &format!("Dichte des Teils: {} kg/m³", crate::apps::num(density_now)));
                    });
                    let hits = eng::materials::search(mats, &e.mat_query);
                    ui.horizontal_top(|ui| {
                        egui::ScrollArea::vertical().id_salt("eng_mats").max_height(360.0).min_scrolled_width(250.0).show(ui, |ui| {
                            ui.set_width(250.0);
                            for m in &hits {
                                let i = mats.iter().position(|x| x.name == m.name).unwrap_or(0);
                                let label = if m.user { format!("{}  (eigener)", m.name) } else { m.name.clone() };
                                if ui.selectable_label(e.mat_sel == i, label).clicked() {
                                    e.mat_sel = i;
                                }
                            }
                        });
                        ui.vertical(|ui| {
                            let Some(m) = mats.get(e.mat_sel) else { return };
                            lbl_bold(ui, &m.name);
                            lbl_dim(ui, &m.grade);
                            let opt = |v: Option<f64>, unit: &str| v.map_or("–".to_string(), |x| format!("{} {unit}", crate::apps::num(x)));
                            egui::Grid::new("eng_mat").num_columns(2).striped(true).show(ui, |ui| {
                                let rows = [
                                    ("Dichte", format!("{} kg/m³", crate::apps::num(m.density))),
                                    ("E-Modul", opt(m.e, "N/mm²")),
                                    ("Schubmodul", opt(m.g, "N/mm²")),
                                    ("Querkontraktion ν", opt(m.poisson, "")),
                                    ("Streckgrenze (min.)", opt(m.yield_strength, "N/mm²")),
                                    ("Zugfestigkeit (min.)", opt(m.tensile_strength, "N/mm²")),
                                    ("Wärmeleitfähigkeit", opt(m.thermal_conductivity, "W/(m·K)")),
                                    ("Wärmeausdehnung", opt(m.expansion.map(|a| a * 1e6), "·10⁻⁶/K")),
                                    ("Spez. Wärmekapazität", opt(m.specific_heat, "J/(kg·K)")),
                                    ("Schmelz-/Erweichungstemp.", opt(m.melting, "°C")),
                                    ("El. Leitfähigkeit", opt(m.electrical_conductivity, "MS/m")),
                                    ("Kosten", m.cost_per_kg.as_ref().map_or("–".into(), |(c, cur)| format!("{} {cur}/kg", crate::apps::num(*c)))),
                                    ("Verarbeitung", if m.processes.is_empty() { "–".into() } else { m.processes.join(", ") }),
                                ];
                                for (k, v) in rows {
                                    lbl(ui, k);
                                    lbl(ui, &v);
                                    ui.end_row();
                                }
                            });
                            ui.add(egui::Label::new(RichText::new(format!("Quelle: {}", m.source)).small()).wrap());
                            if !m.notes.is_empty() {
                                ui.add(egui::Label::new(RichText::new(&m.notes).small()).wrap());
                            }
                            if btn(ui, "Dichte dem Teil zuweisen", 200.0, 0) {
                                assign_density = Some((m.name.clone(), m.density));
                            }
                        });
                    });
                    if let Some(p) = eng::materials::user_file() {
                        lbl_dim(ui, &format!("Eigene Werkstoffe (mit Pflichtangabe „source“): {}", p.display()));
                    }
                    lbl_dim(ui, "„–“ = kein belegter Wert. Physikalische Werkstoffe sind getrennt vom Darstellungs-Erscheinungsbild.");
                } else if e.page == 0 {
                    let names: Vec<&str> = eng::CALCULATIONS.iter().map(|c| c.1).collect();
                    ui.horizontal(|ui| {
                        lbl(ui, "Berechnung:");
                        combo(ui, "eng_calc", 520.0, &mut e.calc, &names, true, None);
                    });
                    let name = eng::CALCULATIONS[e.calc.min(eng::CALCULATIONS.len() - 1)].0;
                    let fields = eng::inputs(name);
                    let vals = values(&mut e.calc_vals, name, fields);
                    egui::Grid::new("eng_inputs").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                        for (f, v) in fields.iter().zip(vals.iter_mut()) {
                            lbl(ui, f.2);
                            ui.add(dlgkit::edit(v).desired_width(140.0));
                            ui.end_row();
                        }
                    });
                    lbl_dim(ui, "Werte ohne Einheit in mm, N, MPa, N·mm, 1/min; mit Einheit z. B. „1/2 in“, „20 lbf“, „50 N*m“.");
                    dlgkit::check(ui, &mut e.imperial, "Ergebnisse in Zoll / lbf / psi");
                    hline(ui);
                    match eng::run(name, &args(fields, vals)) {
                        Err(msg) => {
                            ui.label(RichText::new(msg).color(Color32::from_rgb(190, 40, 40)));
                        }
                        Ok(r) => {
                            lbl_bold(ui, r.title);
                            lbl_dim(ui, &format!("Grundlage: {}", r.basis));
                            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                egui::Grid::new("eng_results").num_columns(4).striped(true).spacing(vec2(12.0, 3.0)).show(ui, |ui| {
                                    for it in &r.results {
                                        let (v, u) = if e.imperial { eng::units::to_imperial(it.value, it.unit) } else { (it.value, it.unit) };
                                        lbl(ui, it.label);
                                        let txt = format!("{} {}", crate::apps::num(v), if u == "1" { "" } else { u });
                                        ui.label(if it.estimate { RichText::new(format!("{txt}  (Schätzwert)")).italics() } else { RichText::new(txt).strong() });
                                        lbl_dim(ui, it.formula);
                                        ui.end_row();
                                    }
                                });
                                for a in &r.assumptions {
                                    lbl_dim(ui, &format!("Annahme: {a}"));
                                }
                                for w in &r.warnings {
                                    ui.label(RichText::new(format!("⚠ {w}")).color(Color32::from_rgb(200, 110, 0)));
                                }
                            });
                            ui.horizontal(|ui| {
                                if btn(ui, "In Informationsfenster", 170.0, 0) {
                                    report = Some((r.title.to_string(), r.to_text(e.imperial)));
                                }
                                if name == "planetary" && btn(ui, "Als Baugruppe erzeugen", 190.0, 0) {
                                    let a = args(fields, vals);
                                    let int = |k: &str| a.int(k).ok().flatten().unwrap_or(0).max(0) as u32;
                                    planetary = Some(eng::planetary::PlanetarySpec {
                                        module: a.or("module", "mm", 1.0).unwrap_or(1.0),
                                        sun: int("zs"),
                                        planet: int("zp"),
                                        planets: int("planets").max(1),
                                        pressure_angle: 20.0,
                                        width: (a.or("module", "mm", 1.0).unwrap_or(1.0) * 8.0).max(2.0),
                                        sun_bore: 0.0,
                                        planet_bore: 0.0,
                                        backlash: 0.0,
                                    });
                                }
                            });
                        }
                    }
                } else {
                    let kinds: Vec<&str> = generators::KINDS.iter().map(|k| k.1).collect();
                    ui.horizontal(|ui| {
                        lbl(ui, "Bauteil:");
                        combo(ui, "eng_gen", 260.0, &mut e.gen_kind, &kinds, true, None);
                    });
                    let (kind, _, fields) = generators::KINDS[e.gen_kind.min(generators::KINDS.len() - 1)];
                    let vals = values(&mut e.gen_vals, kind, fields);
                    egui::Grid::new("eng_gen_inputs").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                        for (f, v) in fields.iter().zip(vals.iter_mut()) {
                            lbl(ui, f.2);
                            ui.add(dlgkit::edit(v).desired_width(180.0));
                            ui.end_row();
                        }
                    });
                    let spec = generators::spec_from_args(kind, &args(fields, vals)).and_then(|s| s.features().map(|_| s));
                    match &spec {
                        Ok(s) => {
                            lbl_dim(ui, &format!("Gültig: {} mit {} Konstruktionselement(en). Das Teil erhält die Parameter {}.", s.label(), s.features().map_or(0, |f| f.len()), s.params().iter().map(|p| p.name).collect::<Vec<_>>().join(", ")));
                            if let Some(k) = generators::spring_rate(s) {
                                lbl_dim(ui, &format!("Federrate (EN 13906-1, n = Windungen − 2, Federstahl): {} N/mm", crate::apps::num(k)));
                            }
                        }
                        Err(msg) => {
                            ui.label(RichText::new(msg).color(Color32::from_rgb(190, 40, 40)));
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(spec.is_ok(), egui::Button::new("Als neues Teil erzeugen")).clicked() {
                            generate = spec.clone().ok();
                        }
                        if ui.add_enabled(has_generator, egui::Button::new("Generator aus Parametern aktualisieren")).on_hover_text("Nach dem Ändern von Parametern (MODUL, ZAEHNE, …) des aktuellen Generatorteils die erzeugten Konstruktionselemente neu berechnen; eigene Konstruktionselemente bleiben erhalten.").clicked() {
                            rebuild = true;
                        }
                    });
                    if has_generator {
                        lbl_dim(ui, &format!("Aktuelles Teil: {gen_label} aus dem Generator."));
                    }
                }
            });
        });
        self.apps.eng.open &= open;
        if let Some(p) = planetary {
            match eng::planetary::assembly(&p) {
                Ok(d) => self.eng_open_assembly(d),
                Err(e) => self.say(e, MsgKind::Error),
            }
        }
        if let Some((name, rho)) = assign_density {
            if self.in_asm() {
                self.say("Die Dichte wird einem Teil zugewiesen: das Teil öffnen.", MsgKind::Warning);
            } else {
                self.commit("Werkstoffdichte", |m| m.density = rho * 1e-9);
                self.regenerate(false);
                self.say(format!("Dichte von {name} ({} kg/m³) zugewiesen.", crate::apps::num(rho)), MsgKind::Success);
            }
        }
        if let Some((t, body)) = report {
            self.apps_report("engineering.txt", &t, body);
        }
        if let Some(a) = pdm {
            self.eng_pdm(a);
        }
        if let Some(spec) = generate {
            self.eng_generate(&spec);
        }
        if rebuild {
            self.eng_rebuild();
        }
    }

    /// Runs a vault action on the open file and reports the outcome.
    pub fn eng_pdm(&mut self, a: PdmAction) {
        use crate::pdm::{current_user, Project};
        let Some(f) = self.path.clone() else {
            self.say("Die Datei ist noch nicht gespeichert.", MsgKind::Warning);
            return;
        };
        let user = current_user();
        let dir = f.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let proj = if let PdmAction::Init(name) = &a { Project::init(&dir, name) } else { Project::find(&dir) };
        let p = match proj {
            Ok(p) => p,
            Err(e) => return self.say(e, MsgKind::Error),
        };
        let res: Result<String, String> = match a {
            PdmAction::Init(name) => Ok(format!("Projekt {name} angelegt.")),
            PdmAction::Add => {
                if self.dirty {
                    self.save(false);
                }
                p.add(std::slice::from_ref(&f), &user, "").map(|_| "Datei als Revision 1 aufgenommen (schreibgeschützt bis zum Auschecken).".into())
            }
            PdmAction::CheckOut => p.check_out(&f, &user).map(|i| format!("{i} ausgecheckt.")),
            PdmAction::CheckIn(msg) => {
                if self.dirty {
                    self.save(false);
                }
                p.check_in(&f, &user, &msg, false).map(|n| format!("Eingecheckt als Revision {n}."))
            }
            PdmAction::Undo => p.undo_check_out(&f, &user).map(|_| {
                self.load(f.clone());
                "Auschecken verworfen, letzte Revision geladen.".into()
            }),
            PdmAction::Release => p.release(&f, &user).map(|n| format!("Revision {n} freigegeben.")),
            PdmAction::Revise => p.revise(&f).map(|_| "Wieder in Arbeit: zum Ändern auschecken.".into()),
        };
        match res {
            Ok(m) => self.say(m, MsgKind::Success),
            Err(e) => self.say(e, MsgKind::Error),
        }
    }

    /// Opens a generated assembly (unsaved).
    pub fn eng_open_assembly(&mut self, d: crate::model::assembly::AssemblyData) {
        self.close_pages();
        self.leave_home();
        self.editor = None;
        self.sketch = None;
        self.drw = None;
        self.selection.clear();
        self.tree_selection.clear();
        self.undo.clear();
        self.redo.clear();
        let n = d.components.len();
        let name = d.name.clone();
        self.data = d.skeleton.clone();
        self.asm = Some(super::assembly::AsmSession::new(d));
        self.path = None;
        self.tab = Tab::Model;
        self.asm_regenerate(false);
        self.dirty = true;
        self.fit_pending = true;
        self.say(format!("Baugruppe {name} mit {n} Komponenten erzeugt (Zahnräder in Eingriff, ohne Flankenspiel)."), MsgKind::Success);
    }

    /// Opens the generated component as a new, unsaved part.
    pub fn eng_generate(&mut self, spec: &generators::GeneratorSpec) {
        match generators::generate(spec) {
            Ok(data) => {
                self.new_part_named(&data.name.clone());
                self.data = data;
                self.mark_saved();
                self.dirty = true;
                self.regenerate(false);
                self.fit_pending = true;
                self.say(format!("{} erzeugt.", spec.label()), MsgKind::Success);
            }
            Err(e) => self.say(e, MsgKind::Error),
        }
    }

    /// Recomputes the generated features of the current part from its parameters (undoable).
    pub fn eng_rebuild(&mut self) {
        match generators::rebuild(&self.data) {
            Ok(next) => {
                self.commit("Generator aktualisieren", |m| *m = next);
                self.regenerate(false);
                self.say("Generatorteil aus den Parametern neu berechnet.", MsgKind::Success);
            }
            Err(e) => self.say(e, MsgKind::Error),
        }
    }
}
