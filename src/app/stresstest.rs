//! Anwendungen ▸ Belastungstest: material, support and load, the test with its verdict, and
//! the choice to take idle material away.
use super::apps::{dlgkit_dim, kv, progress_row, Job};
use super::dlgkit::{btn, combo, cwin, hline, lbl, lbl_bold, pad};
use super::*;
use crate::apps::making::{Make, Print};
use crate::apps::stresstest::{self as st, AutoResult, SlimInput, SlimResult, TestResult, Verdict};
use crate::model::sim::{all_materials, material, Group, ItemKind, SimFace, SimItem, StudyKind};
use crate::sim::run::{fmt, SimInput};
use eframe::egui::{self, pos2, vec2, Color32, RichText};
use std::sync::Arc;

pub struct StressUi {
    pub open: bool,
    pub safety: f64,
    /// per cent of the permitted stress below which material counts as idle
    pub idle: f64,
    pub give: f64,
    pub keep_holes: bool,
    /// smallest thickness, mm
    pub thick: f64,
    /// index into `PRINT`
    pub print: usize,
    pub symmetry: usize,
    pub resolution: usize,
    test_job: Option<(u64, Job<TestResult>)>,
    /// for which study and geometry (`sim_key`)
    pub test: Option<(u64, Arc<TestResult>)>,
    slim_job: Option<Job<SlimResult>>,
    /// "Automatisch optimieren": test, search and check in one
    auto_job: Option<(u64, Job<AutoResult>)>,
    /// support and load of this study were only assumed
    assumed: Option<u64>,
    pub slim: Option<Arc<SlimResult>>,
    /// "So lassen"
    pub left: bool,
}

impl Default for StressUi {
    fn default() -> Self {
        StressUi {
            open: false,
            safety: Group::Metal.safety(),
            idle: 20.0,
            give: 2.0,
            keep_holes: true,
            thick: 2.0,
            print: 0,
            symmetry: 0,
            resolution: 1,
            test_job: None,
            test: None,
            slim_job: None,
            auto_job: None,
            assumed: None,
            slim: None,
            left: false,
        }
    }
}

const PRINT: [&str; 8] = ["Nicht 3D-gedruckt", "3D-Druck, beste Lage", "3D-Druck, Y nach oben", "3D-Druck, Y nach unten", "3D-Druck, Z nach oben", "3D-Druck, Z nach unten", "3D-Druck, X nach oben", "3D-Druck, X nach unten"];

impl StressUi {
    fn make(&self) -> Make {
        let print = match self.print {
            0 => Print::Free,
            1 => Print::Best,
            i => Print::Up([1, 2, 0][(i - 2) / 2 % 3], i % 2 == 0),
        };
        Make { thick: self.thick, print }
    }

    fn cancel(&mut self) {
        if let Some((_, j)) = self.test_job.take() {
            j.cancel();
        }
        if let Some(j) = self.slim_job.take() {
            j.cancel();
        }
        if let Some((_, j)) = self.auto_job.take() {
            j.cancel();
        }
    }
}

const GOOD: Color32 = Color32::from_rgb(25, 125, 60);
const WARN: Color32 = Color32::from_rgb(190, 100, 0);
const BAD: Color32 = Color32::from_rgb(190, 30, 30);

fn mm(v: f64) -> String {
    if v < 0.001 { "unter 0.001 mm".into() } else { format!("{} mm", fmt(v)) }
}

/// Heading and explanation of the verdict.
fn words(t: &TestResult) -> (Color32, &'static str, String) {
    let s = format!("{:.1}", t.safety());
    let idle = format!("{:.0} % des Materials sind kaum belastet (unter {:.0} % der zulässigen Spannung).", t.idle * 100.0, t.idle_below * 100.0);
    match t.verdict() {
        Verdict::Breaks => (BAD, "Hält nicht", format!("Die Spannung liegt über dem, was das Material aushält (Sicherheit {s}). Nicht abspecken: an der roten Stelle verstärken oder ein festeres Material wählen.")),
        Verdict::Weak => (WARN, "Zu knapp", format!("Das Teil hält, aber mit Sicherheit {s} weniger als gewünscht. Nicht abspecken: an der roten Stelle verstärken oder ein festeres Material wählen.")),
        Verdict::Slim => (GOOD, "Hält – Optimieren lohnt sich", format!("{s}-fache Sicherheit. {idle}")),
        Verdict::Fine => (GOOD, "Hält – Optimieren lohnt sich kaum", format!("{s}-fache Sicherheit. {idle}")),
    }
}

impl App {
    fn stress_study(&mut self) {
        self.tab = Tab::LiveSim;
        if self.sim_study().is_none_or(|s| s.kind != StudyKind::Structural) {
            match self.data.sims.iter().position(|s| s.kind == StudyKind::Structural) {
                Some(i) => self.sim_activate(i),
                None => self.sim_new_study(StudyKind::Structural),
            }
        }
    }

    pub fn stress_open(&mut self) {
        let was = std::mem::replace(&mut self.apps.stress.open, true);
        self.stress_study();
        if let Some(s) = self.sim_study().filter(|_| !was) {
            self.apps.stress.safety = material(&s.material).group().safety();
        }
    }

    /// Stands on its lowest face and is pressed from above: a start to change.
    pub fn stress_suggest(&mut self) {
        self.stress_study();
        let topo = self.result.topo.clone();
        let face = |n: V3| {
            let flat = (0..topo.faces.len()).filter(|&f| topo.faces[f].planar && topo.faces[f].normal.dot(n) > 0.999);
            flat.max_by(|&a, &b| topo.faces[a].center.dot(n).total_cmp(&topo.faces[b].center.dot(n))).map(|f| SimFace::of(&topo, f))
        };
        let (Some(low), Some(high)) = (face(-V3::Y), face(V3::Y)) else {
            self.say("Kein Vorschlag möglich: das Teil hat unten oder oben keine ebene Fläche.", MsgKind::Warning);
            return;
        };
        let a = self.data.sim_active;
        self.commit("Halt unten und Kraft von oben eingesetzt.", |d| {
            let Some(s) = d.sims.get_mut(a) else { return };
            for (kind, f) in [(ItemKind::Fixed, low), (ItemKind::Force, high)] {
                let id = s.next_item.max(1);
                let mut it = SimItem::new(id, s.item_name(kind), kind);
                it.faces = vec![f];
                if kind == ItemKind::Force {
                    it.vec = [0.0, -500.0, 0.0];
                }
                s.next_item = id + 1;
                s.items.push(it);
            }
        });
    }

    pub fn stress_material(&mut self, name: &str) {
        self.stress_study();
        let a = self.data.sim_active;
        self.commit(&format!("Material des Belastungstests: {name}."), |d| {
            if let Some(s) = d.sims.get_mut(a) {
                s.material = name.into();
            }
        });
        self.apps.stress.safety = material(name).group().safety();
    }

    pub fn stress_start(&mut self) {
        self.stress_study();
        let (Some(study), Some(key)) = (self.sim_study().cloned(), self.sim_key()) else { return };
        // the live solver rests meanwhile
        self.sim_reset_view();
        self.sim.viewing_saved = true;
        let ui = &mut self.apps.stress;
        ui.cancel();
        (ui.test, ui.slim, ui.left) = (None, None, false);
        let (safety, idle) = (ui.safety, ui.idle / 100.0);
        let input = SimInput { topo: self.sim_topo(), study, fidelity: self.sim.fidelity };
        self.apps.stress.test_job = Some((key, Job::spawn(move |sh| st::test(&input, safety, idle, sh))));
    }

    /// One click: tests the part, finds the lightest shape that holds and checks it.
    pub fn auto_start(&mut self) {
        self.stress_open();
        if self.sim_study().is_some_and(|s| s.items.iter().all(|i| i.kind.is_thermal())) {
            self.stress_suggest();
            if self.sim_study().is_none_or(|s| s.items.is_empty()) {
                return;
            }
            self.apps.stress.assumed = self.sim_key();
        }
        let (Some(study), Some(key)) = (self.sim_study().cloned(), self.sim_key()) else { return };
        self.sim_reset_view();
        self.sim.viewing_saved = true;
        let input = SimInput { topo: self.sim_topo(), study, fidelity: self.sim.fidelity };
        let ui = &mut self.apps.stress;
        ui.cancel();
        (ui.test, ui.slim, ui.left) = (None, None, false);
        let (safety, holes, make) = (ui.safety, ui.keep_holes, ui.make());
        ui.auto_job = Some((key, Job::spawn(move |sh| st::auto(&input, safety, holes, make, sh))));
    }

    pub fn slim_start(&mut self) {
        let Some((_, t)) = self.apps.stress.test.clone() else { return };
        let Some(study) = self.sim_study().cloned() else { return };
        let topo = self.sim_topo();
        let ui = &mut self.apps.stress;
        let inp = SlimInput {
            topo,
            study,
            elements: [6_000, 16_000, 40_000][ui.resolution.min(2)],
            max: t.max,
            allow: t.allow,
            umax: t.umax,
            idle_below: ui.idle / 100.0,
            give: ui.give,
            keep_holes: ui.keep_holes,
            symmetry: ui.symmetry.checked_sub(1),
            make: ui.make(),
            auto: false,
        };
        ui.slim = None;
        ui.slim_job = Some(Job::spawn(move |sh| st::slim(&inp, sh)));
    }

    /// Shows a result with the hottest spot marked.
    fn stress_show(&mut self, out: Arc<crate::sim::run::SimOutput>, name: &str) {
        self.sim.probes.clear();
        self.apps_show(out.clone(), name);
        self.sim.field = 0;
        let v = &out.fields[0].vals;
        if let Some(i) = (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])) {
            let mut bary = [0.0; 3];
            bary[i % 3] = 1.0;
            self.sim.probes = vec![super::livesim::Probe { tri: i / 3, bary }];
        }
    }

    pub fn stress_busy(&self) -> bool {
        self.apps.stress.test_job.is_some() || self.apps.stress.slim_job.is_some() || self.apps.stress.auto_job.is_some()
    }

    pub fn stress_tick(&mut self) {
        // loads, material or shape changed: the result no longer belongs to the part
        let key = self.sim_key();
        if self.apps.stress.test_job.as_ref().is_some_and(|j| Some(j.0) != key)
            || self.apps.stress.auto_job.as_ref().is_some_and(|j| Some(j.0) != key)
            || self.apps.stress.test.as_ref().is_some_and(|t| Some(t.0) != key) {
            let ui = &mut self.apps.stress;
            ui.cancel();
            (ui.test, ui.slim, ui.left) = (None, None, false);
            self.sim.viewing_saved = false;
        }
        if let Some((k, r)) = self.apps.stress.test_job.as_ref().and_then(|(k, j)| Some((*k, j.take()?))) {
            self.apps.stress.test_job = None;
            match r {
                Ok(t) => {
                    let t = Arc::new(t);
                    self.stress_show(t.out.clone(), "Belastungstest");
                    let (_, head, _) = words(&t);
                    self.say(format!("Belastungstest: {head}. Höchste Spannung {} MPa.", fmt(t.max)), if t.max > t.allow { MsgKind::Warning } else { MsgKind::Success });
                    self.apps.stress.test = Some((k, t));
                }
                Err(e) if e == "abgebrochen" => {}
                Err(e) => self.say(format!("Belastungstest: {e}"), MsgKind::Error),
            }
        }
        self.auto_tick();
        let Some(j) = &self.apps.stress.slim_job else { return };
        let (partial, done) = (j.partial(), j.take());
        if let Some(p) = partial.filter(|_| self.tab == Tab::LiveSim && done.is_none()) {
            self.sim.probes.clear();
            self.apps_display(Arc::new(p));
        }
        let Some(r) = done else { return };
        self.apps.stress.slim_job = None;
        match r {
            Ok(s) => {
                self.stress_show(s.out.clone(), "Belastungstest – optimiert");
                self.say(format!("Optimiert: {:.0} % des Materials entfernt. {}", (1.0 - s.kept) * 100.0, s.reason), MsgKind::Success);
                self.apps.stress.slim = Some(Arc::new(s));
            }
            Err(e) if e == "abgebrochen" => {}
            Err(e) => self.say(format!("Optimieren: {e}"), MsgKind::Error),
        }
    }

    fn auto_tick(&mut self) {
        let Some((k, j)) = &self.apps.stress.auto_job else { return };
        let (k, partial, done) = (*k, j.partial(), j.take());
        if let Some(p) = partial.filter(|_| self.tab == Tab::LiveSim && done.is_none()) {
            self.sim.probes.clear();
            self.apps_display(Arc::new(p));
        }
        let Some(r) = done else { return };
        self.apps.stress.auto_job = None;
        let r = match r {
            Ok(r) => r,
            Err(e) if e == "abgebrochen" => return,
            Err(e) => return self.say(format!("Automatisch optimieren: {e}"), MsgKind::Error),
        };
        let t = Arc::new(r.test);
        self.stress_show(t.out.clone(), "Belastungstest");
        self.apps.stress.idle = t.idle_below * 100.0;
        self.apps.stress.test = Some((k, t));
        match r.slim {
            None => self.say("Automatisch optimieren: Das Teil ist schon überlastet, es darf nichts weg.", MsgKind::Warning),
            Some(Err(e)) => self.say(format!("Automatisch optimieren: {e}"), MsgKind::Warning),
            Some(Ok(s)) => {
                self.stress_show(s.out.clone(), "Belastungstest – optimiert");
                self.say(format!("Automatisch optimiert: {:.0} % des Materials entfernt und nachgeprüft.", (1.0 - s.kept) * 100.0), MsgKind::Success);
                self.apps.stress.slim = Some(Arc::new(s));
            }
        }
    }

    /// Writes the optimised shape next to the part and opens it; the part stays as it is.
    pub fn slim_open(&mut self) {
        let Some(s) = self.apps.stress.slim.clone() else { return };
        let dir = self.save_dir(self.path.as_ref());
        let base = self.data.name.to_lowercase();
        let name = |n: usize| if n == 1 { format!("{base}_optimiert.stl") } else { format!("{base}_optimiert-{n}.stl") };
        let p = (1..).map(|n| dir.join(name(n))).find(|p| !p.exists()).unwrap();
        match std::fs::write(&p, &s.stl) {
            Ok(()) => self.open_file(p),
            Err(e) => self.say(format!("Speichern fehlgeschlagen: {e}"), MsgKind::Error),
        }
    }

    pub fn stress_window(&mut self, ctx: &egui::Context) {
        let study = self.sim_study().filter(|s| s.kind == StudyKind::Structural).cloned();
        let mat = material(study.as_ref().map_or("Stahl", |s| s.material.as_str()));
        let items: Vec<SimItem> = study.map(|s| s.items).unwrap_or_default();
        let editing = self.sim.edit.is_some();
        let (mut pick_mat, mut add, mut edit, mut del) = (None, None, None, None);
        let mut hit = "";
        let key = self.sim_key();
        let ui_state = &mut self.apps.stress;
        let assumed = key.is_some() && ui_state.assumed == key;
        let times = |p: f32, s: String, t: std::time::Instant| (p, s, t.elapsed().as_secs_f64());
        let job = ui_state.test_job.as_ref().map(|(_, j)| times(j.progress(), j.stage(), j.started)).or(ui_state.auto_job.as_ref().map(|(_, j)| times(j.progress(), j.stage(), j.started)));
        let slim_job = ui_state.slim_job.as_ref().map(|j| (j.progress(), j.stage(), j.started.elapsed().as_secs_f64()));
        let idle_was = ui_state.idle;
        let safety_was = ui_state.safety;
        let open = cwin(ctx, "apps_stress", "Belastungstest", pos2(8.0, 180.0), 470.0, |ui| {
            pad(ui, 10.0, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                lbl_bold(ui, "1  Material");
                ui.horizontal(|ui| {
                    for g in Group::ALL {
                        if dlgkit::choice(ui, mat.group() == g, g.label()).clicked() && mat.group() != g {
                            pick_mat = all_materials().find(|m| m.group() == g).map(|m| m.name);
                        }
                    }
                    dlgkit::list("stress_mat").width(150.0).selected_text(mat.name).show_ui(ui, |ui| {
                        for m in all_materials().filter(|m| m.group() == mat.group()) {
                            if ui.selectable_label(m.name == mat.name, m.name).clicked() {
                                pick_mat = Some(m.name);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    lbl(ui, &format!("Hält bis {} MPa.  Gewünschte Sicherheit", fmt(mat.yield_mpa)));
                    ui.add(egui::DragValue::new(&mut ui_state.safety).range(1.0..=10.0).speed(0.05).max_decimals(1));
                });
                if let Some(n) = mat.note() {
                    ui.label(RichText::new(n).size(11.0).color(dlgkit_dim()));
                }
                hline(ui);
                lbl_bold(ui, "2  Halt und Last");
                for it in items.iter().filter(|i| !i.kind.is_thermal()) {
                    ui.horizontal(|ui| {
                        let v = V3::from_array(it.vec);
                        let what = match it.kind {
                            ItemKind::Force => format!(": {} N", fmt(v.length())),
                            ItemKind::Moment => format!(": {} N·mm", fmt(v.length())),
                            ItemKind::Pressure => format!(": {} MPa", fmt(it.value)),
                            _ => String::new(),
                        };
                        let faces = if it.kind.needs_faces() { format!(" ({} Fläche{})", it.faces.len(), if it.faces.len() == 1 { "" } else { "n" }) } else { String::new() };
                        lbl(ui, &format!("{}{what}{faces}", it.name));
                        if ui.add_enabled(!editing, egui::Button::new("Ändern").small()).clicked() {
                            edit = Some(it.id);
                        }
                        if ui.add_enabled(!editing, egui::Button::new("×").small()).on_hover_text("Entfernen").clicked() {
                            del = Some(it.id);
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!editing, |ui| {
                        for (label, kind) in [("Fläche festhalten", ItemKind::Fixed), ("Kraft", ItemKind::Force), ("Druck", ItemKind::Pressure), ("Eigengewicht", ItemKind::Gravity)] {
                            if ui.button(label).clicked() {
                                add = Some(kind);
                            }
                        }
                        if items.is_empty() && ui.button("Vorschlag").on_hover_text("Steht auf der untersten Fläche, 500 N drücken von oben").clicked() {
                            hit = "suggest";
                        }
                    });
                });
                ui.horizontal(|ui| {
                    lbl(ui, "Mindeststärke");
                    ui.add(egui::DragValue::new(&mut ui_state.thick).range(0.0..=100.0).speed(0.05).max_decimals(1).suffix(" mm")).on_hover_text("Dünner werden neue Streben und Wände beim Optimieren nicht. 0 = egal");
                    combo(ui, "stress_print", 190.0, &mut ui_state.print, &PRINT, true, None);
                });
                hline(ui);
                if let Some((p, s, t)) = &job {
                    if progress_row(ui, *p, s, *t) {
                        hit = "stop";
                    }
                } else {
                    ui.horizontal(|ui| {
                        if btn(ui, "Automatisch optimieren", 190.0, if editing { 2 } else { 1 }) && !editing {
                            hit = "auto";
                        }
                        if btn(ui, "Nur Belastungstest", 160.0, if items.is_empty() || editing { 2 } else { 0 }) && !items.is_empty() && !editing {
                            hit = "start";
                        }
                    });
                    if ui_state.test.is_none() {
                        ui.label(RichText::new("Automatisch: testet das Teil, sucht die leichteste Form, die hält, und prüft sie nach. Das dauert bis zu einigen Minuten.").size(11.0).color(dlgkit_dim()));
                    }
                }
                if assumed {
                    ui.label(RichText::new("⚠ Halt und Last sind nur angenommen: steht unten auf, 500 N drücken von oben. Bitte oben anpassen und neu starten.").color(WARN));
                }
                let Some((_, t)) = ui_state.test.clone() else { return };
                hline(ui);
                let (colour, head, text) = words(&t);
                ui.label(RichText::new(head).size(17.0).strong().color(colour));
                ui.label(text);
                kv(
                    ui,
                    "stress_kv",
                    &[
                        ("Höchste Spannung (markiert)".into(), format!("{} von {} MPa zulässig", fmt(t.max), fmt(t.allow))),
                        ("Größte Verformung".into(), mm(t.umax)),
                        ("Masse".into(), format!("{} kg", fmt(st::mass(&mat, t.volume)))),
                    ],
                );
                ui.label(RichText::new("Farben: Blau ist kaum belastet, Rot am stärksten. 100 % ist die zulässige Spannung.").size(11.0).color(dlgkit_dim()));
                if t.max > t.allow {
                    let s = t.suited();
                    ui.label(if s.is_empty() { "Keines der Materialien hier hält das aus: das Teil muss dicker werden.".to_string() } else { format!("Halten würden: {}.", s.join(", ")) });
                    return;
                }
                hline(ui);
                lbl_bold(ui, if ui_state.slim.as_ref().is_some_and(|s| s.auto) { "3  Leichteste Form, die hält" } else { "3  Unbelastetes Material entfernen?" });
                if let Some((p, s, secs)) = &slim_job {
                    if progress_row(ui, *p, s, *secs) {
                        hit = "stop";
                    }
                    return;
                }
                if ui_state.left && ui_state.slim.is_none() {
                    ui.horizontal(|ui| {
                        lbl(ui, "Das Teil bleibt, wie es ist.");
                        if ui.button("Doch optimieren").clicked() {
                            ui_state.left = false;
                        }
                    });
                    return;
                }
                let slim = ui_state.slim.clone();
                // (the automatic search has made these choices itself)
                if slim.as_ref().is_none_or(|s| !s.auto) {
                    ui.horizontal(|ui| {
                        lbl(ui, "Unbelastet: unter");
                        ui.add(egui::DragValue::new(&mut ui_state.idle).range(2.0..=80.0).speed(0.3).max_decimals(0).suffix(" %"));
                        lbl(ui, "   Darf sich verformen bis");
                        ui.add(egui::DragValue::new(&mut ui_state.give).range(1.0..=20.0).speed(0.05).max_decimals(1).suffix(" ×"));
                    });
                    ui.horizontal(|ui| {
                        dlgkit::check(ui, &mut ui_state.keep_holes, "Bohrungen behalten");
                        combo(ui, "stress_sym", 155.0, &mut ui_state.symmetry, &["Ohne Symmetrie", "Symmetrisch X", "Symmetrisch Y", "Symmetrisch Z"], true, None);
                        combo(ui, "stress_res", 80.0, &mut ui_state.resolution, &["Grob", "Mittel", "Fein"], true, None);
                    });
                    ui.horizontal(|ui| {
                        if btn(ui, if slim.is_some() { "Noch einmal" } else { "Optimieren" }, 130.0, if slim.is_none() && t.verdict() == Verdict::Slim { 1 } else { 0 }) {
                            hit = "slim";
                        }
                        if slim.is_none() && btn(ui, "So lassen", 100.0, if t.verdict() == Verdict::Fine { 1 } else { 0 }) {
                            ui_state.left = true;
                        }
                    });
                }
                let Some(s) = slim else { return };
                hline(ui);
                ui.label(RichText::new(format!("{:.0} % des Materials entfernt", (1.0 - s.kept) * 100.0)).size(17.0).strong().color(GOOD));
                ui.label(s.reason);
                if s.checked {
                    ui.label(RichText::new("✔ Mit feinerem Netz nachgeprüft: hält mit der gewünschten Sicherheit.").color(GOOD));
                }
                if let Some(d) = s.thin {
                    ui.label(RichText::new(format!("⚠ Dünnste Stelle etwa {d:.1} mm statt {:.1} mm.", s.thick)).color(WARN));
                }
                if let Some((a, up)) = s.up {
                    let lie = format!("Beim Drucken zeigt {} nach {}.", ["X", "Y", "Z"][a], if up { "oben" } else { "unten" });
                    let (c, text) = match (s.smooth, s.steep, s.own_steep) {
                        (false, ..) => (WARN, "⚠ Überhänge nicht geprüft: im Slicer nachsehen.".to_string()),
                        (_, now, _) if now < 20.0 => (GOOD, "✔ Druckbar ohne Stützen.".into()),
                        (_, now, was) if now < was + 20.0 => (WARN, format!("Stützen braucht nur, was schon vorher überhing ({now:.0} mm²).")),
                        (_, now, was) => (WARN, format!("⚠ Braucht Stützen: {now:.0} mm² Überhang (vorher {was:.0} mm²).")),
                    };
                    ui.label(RichText::new(format!("{text} {lie}")).color(c));
                }
                let m = st::mass(&mat, t.volume);
                kv(
                    ui,
                    "slim_kv",
                    &[
                        ("Masse".into(), format!("{} → {} kg", fmt(m), fmt(m * s.kept))),
                        ("Höchste Spannung".into(), format!("{} → {} MPa (zulässig {})", fmt(t.max), fmt(s.max), fmt(t.allow))),
                        ("Größte Verformung".into(), format!("{} → {}", mm(t.umax), mm(s.umax))),
                    ],
                );
                ui.horizontal(|ui| {
                    for (l, k) in [("Vorher", "before"), ("Nachher", "after"), ("Als neues Teil öffnen", "open"), ("STL speichern", "stl")] {
                        if ui.button(l).clicked() {
                            hit = k;
                        }
                    }
                });
                ui.label(RichText::new("Das ursprüngliche Teil bleibt unverändert.").size(11.0).color(dlgkit_dim()));
            });
        });
        // another idea of "safe" or "idle" needs the verdict again, not the solver
        if (idle_was, safety_was) != (self.apps.stress.idle, self.apps.stress.safety) {
            self.stress_rejudge();
        }
        if let Some(m) = pick_mat {
            self.stress_material(m);
        }
        if let Some(k) = add {
            self.stress_study();
            self.sim_new_item(k);
        }
        if let Some(id) = edit {
            self.stress_study();
            self.sim_edit_item(id);
        }
        if let Some(id) = del {
            self.sim_delete_item(id);
        }
        match hit {
            "suggest" => self.stress_suggest(),
            "start" => self.stress_start(),
            "auto" => self.auto_start(),
            "slim" => self.slim_start(),
            "open" => self.slim_open(),
            "stop" => {
                self.apps.stress.cancel();
                if let Some((_, t)) = self.apps.stress.test.clone() {
                    self.stress_show(t.out.clone(), "Belastungstest");
                }
            }
            "before" => {
                if let Some((_, t)) = self.apps.stress.test.clone() {
                    self.stress_show(t.out.clone(), "Belastungstest");
                }
            }
            "after" | "stl" => {
                if let Some(s) = self.apps.stress.slim.clone() {
                    if hit == "stl" {
                        self.apps_save_file("optimiert.stl", s.stl.clone());
                    } else {
                        self.stress_show(s.out.clone(), "Belastungstest – optimiert");
                    }
                }
            }
            _ => {}
        }
        if !open {
            self.apps.stress.open = false;
        }
    }

    fn stress_rejudge(&mut self) {
        let (safety, idle) = (self.apps.stress.safety, self.apps.stress.idle / 100.0);
        let Some((k, t)) = &self.apps.stress.test else { return };
        let (k, t) = (*k, t.rejudged(safety, idle));
        let recolour = t.allow != self.apps.stress.test.as_ref().unwrap().1.allow;
        let t = Arc::new(t);
        self.apps.stress.test = Some((k, t.clone()));
        if recolour {
            self.apps.stress.slim = None;
            self.stress_show(t.out.clone(), "Belastungstest");
        }
    }
}
