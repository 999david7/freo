//! The remaining SolidWork file types, beside the tool projects of `toolfiles`:
//!
//! - `.swmat`   material definition: density, colour and the mechanical/thermal values
//! - `.swtpl`   document template: a part or assembly that new documents start from
//! - `.swbom`   bill of materials of an assembly
//! - `.swlib`   component library: a collection of parts to build in or open
//! - `.swrnd`   rendering project: Render Studio settings and the view
//! - `.swwire`  electrical wiring of an assembly (Assembler wires and programs)
//! - `.swmacro` automation macro: modelling commands (the MCP tools) run on the open part
//! - `.swproj`  complete engineering project: the files that belong together
//!
//! All of them use the JSON envelope of `toolfiles` (type, version, model, data).

use super::toolfiles::{label, read, same_file, write};
use super::*;
use crate::filetypes as ft;
use crate::model::assembly::{self as am, AssemblyData};
use eframe::egui::{self, RichText};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- file contents

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MatData {
    pub name: String,
    /// kg/m³
    pub density: f64,
    pub color: [f32; 3],
    /// Elastizitätsmodul MPa
    pub e: f64,
    pub nu: f64,
    /// Wärmeausdehnung 1/K
    pub alpha: f64,
    /// Wärmeleitfähigkeit W/(m·K)
    pub k: f64,
    /// Streckgrenze MPa
    pub yield_mpa: f64,
}

#[derive(Serialize, Deserialize)]
pub struct TplData {
    #[serde(default)]
    pub part: Option<ModelData>,
    #[serde(default)]
    pub assembly: Option<AssemblyData>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BomLine {
    pub pos: usize,
    pub part: String,
    pub qty: usize,
    /// mm³
    pub volume: f64,
    /// kg, one piece
    pub mass: f64,
    #[serde(default)]
    pub file: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct BomFile {
    pub assembly: String,
    pub rows: Vec<BomLine>,
    pub count: usize,
    /// kg
    pub total_mass: f64,
}

#[derive(Serialize, Deserialize)]
pub struct LibData {
    pub name: String,
    pub parts: Vec<ModelData>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ViewData {
    pub target: [f64; 3],
    pub rot: [f64; 4],
    pub scale: f64,
    pub perspective: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RndData {
    pub scene: usize,
    pub material: usize,
    pub size: usize,
    pub ground: bool,
    pub mirror: bool,
    pub exposure: f64,
    pub light_az: f64,
    pub light_el: f64,
    pub quality: usize,
    #[serde(default)]
    pub view: Option<ViewData>,
}

#[derive(Serialize, Deserialize)]
pub struct WireData {
    pub wiring: crate::pcb::circuit::Wiring,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MacroStep {
    /// a modelling command, named like the MCP tools (add_extrude, add_hole, set_parameters …)
    pub tool: String,
    #[serde(default)]
    pub args: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MacroData {
    #[serde(default)]
    pub description: String,
    pub steps: Vec<MacroStep>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProjData {
    pub name: String,
    /// the file opened with the project, relative to the project file
    #[serde(default)]
    pub main: Option<String>,
    /// every file of the project, relative to the project file (absolute when elsewhere)
    pub files: Vec<String>,
}

/// Commands a macro may not use: they read or write files, which a macro from someone else
/// must never do behind the user's back.
pub const MACRO_BLOCKED: &[&str] = &["open_model", "save_model", "export_model", "import_geometry", "generate_component", "rebuild_component"];

// ---------------------------------------------------------------- windows

/// An opened component library.
pub struct LibView {
    pub name: String,
    pub parts: Vec<ModelData>,
}

/// An opened project: its files, resolved.
pub struct ProjView {
    pub name: String,
    pub main: Option<PathBuf>,
    pub files: Vec<PathBuf>,
}

fn rel_to(dir: &Path, p: &Path) -> String {
    p.strip_prefix(dir).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| p.to_string_lossy().to_string())
}

fn resolve(dir: &Path, s: &str) -> PathBuf {
    let p = PathBuf::from(s);
    if p.is_absolute() {
        p
    } else {
        dir.join(p)
    }
}

/// The mechanical values of a material of the simulation table with this density, if any.
fn known_material(rho: f64) -> Option<crate::model::sim::Material> {
    crate::model::sim::MATERIALS.iter().copied().find(|m| (m.rho - rho).abs() <= m.rho * 0.005)
}

impl App {
    fn part_open(&self) -> bool {
        !self.creo.home && !self.in_asm() && !self.drawing_active() && !self.page_open()
    }

    /// Writes one of the files of this module from the open document.
    pub(super) fn save_project_file_to(&mut self, kind: &'static str, path: &Path) -> Result<(), String> {
        let model = self.path.clone();
        match kind {
            ft::MATERIAL => {
                if !self.part_open() {
                    return Err("ein Material gehört zu einem Teil – zuerst ein Teil öffnen".into());
                }
                let rho = self.data.density * 1e9;
                let m = known_material(rho);
                let base = m.unwrap_or(crate::model::sim::MATERIALS[0]);
                let name = m.map(|m| m.name.to_string()).unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Eigenes Material".into()));
                let d = MatData { name, density: rho, color: self.data.appearance.color, e: base.e, nu: base.nu, alpha: base.alpha, k: base.k, yield_mpa: base.yield_mpa };
                write(path, kind, None, d)
            }
            ft::TEMPLATE => {
                if self.creo.home || self.drawing_active() || self.page_open() {
                    return Err("eine Vorlage entsteht aus einem Teil oder einer Baugruppe".into());
                }
                let d = match &self.asm {
                    Some(a) => TplData { part: None, assembly: Some(a.data.clone()) },
                    None => TplData { part: Some(self.data.clone()), assembly: None },
                };
                write(path, kind, None, d)
            }
            ft::BOM => {
                let Some(a) = &self.asm else {
                    return Err("eine Stückliste gehört zu einer Baugruppe".into());
                };
                let rows = am::bom(&a.data, &a.res);
                let lines: Vec<BomLine> = rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| BomLine { pos: i + 1, part: r.part.clone(), qty: r.qty, volume: r.volume, mass: r.mass, file: r.source.as_ref().map(|s| s.display().to_string()) })
                    .collect();
                let d = BomFile {
                    assembly: a.data.name.clone(),
                    count: rows.iter().map(|r| r.qty).sum(),
                    total_mass: rows.iter().map(|r| r.mass * r.qty as f64).sum(),
                    rows: lines,
                };
                write(path, kind, model, d)
            }
            ft::LIBRARY => {
                if self.creo.home || self.drawing_active() || self.page_open() {
                    return Err("in eine Bibliothek kommen Teile – zuerst ein Teil oder eine Baugruppe öffnen".into());
                }
                let new: Vec<ModelData> = match &self.asm {
                    Some(a) => a.data.parts.iter().map(|p| p.data.clone()).collect(),
                    None => vec![self.data.clone()],
                };
                if new.is_empty() {
                    return Err("die Baugruppe enthält noch keine Teile".into());
                }
                // an existing library keeps its parts; parts of the same name are replaced
                let mut lib = if path.exists() {
                    read::<LibData>(path, kind)?.1
                } else {
                    LibData { name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Bibliothek".into()), parts: vec![] }
                };
                for p in new {
                    lib.parts.retain(|q| !q.name.eq_ignore_ascii_case(&p.name));
                    lib.parts.push(p);
                }
                write(path, kind, None, lib)
            }
            ft::RENDER => {
                if self.creo.home || self.drawing_active() {
                    return Err("ein Render-Projekt gehört zu einem Teil oder einer Baugruppe".into());
                }
                let a = &self.apps;
                let c = self.camera;
                let view = ViewData { target: c.target.to_array(), rot: c.rot.to_array(), scale: c.scale, perspective: c.perspective };
                let d = RndData {
                    scene: a.render_scene,
                    material: a.render_mat,
                    size: a.render_size,
                    ground: a.render_ground,
                    mirror: a.render_mirror,
                    exposure: a.render_exposure,
                    light_az: a.render_az,
                    light_el: a.render_el,
                    quality: a.render_quality,
                    view: Some(view),
                };
                write(path, kind, model, d)
            }
            ft::WIRING => match &self.asm {
                Some(a) if !a.data.wiring.is_empty() => write(path, kind, model, WireData { wiring: a.data.wiring.clone() }),
                Some(_) => Err("die Baugruppe hat noch keine Verdrahtung".into()),
                None => Err("eine Verdrahtung gehört zu einer Baugruppe".into()),
            },
            ft::MACRO => {
                if !self.part_open() {
                    return Err("ein Makro entsteht aus einem Teil".into());
                }
                if self.data.parameters.is_empty() {
                    return Err("das Teil hat keine Parameter (Werkzeuge ▸ Parameter) – ein Makro speichert die Parameterwerte".into());
                }
                let mut params = Map::new();
                for p in &self.data.parameters {
                    params.insert(p.name.clone(), Value::String(p.expr.clone()));
                }
                let mut args = Map::new();
                args.insert("parameters".into(), Value::Object(params));
                let d = MacroData { description: format!("Parameter von {}", self.data.name), steps: vec![MacroStep { tool: "set_parameters".into(), args }] };
                write(path, kind, None, d)
            }
            ft::PROJECT => {
                let Some(main) = self.path.clone() else {
                    return Err("zuerst das Modell speichern – ein Projekt fasst gespeicherte Dateien zusammen".into());
                };
                let pdir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                let mdir = main.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut files: Vec<PathBuf> = std::fs::read_dir(&mdir)
                    .map(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_file() && ft::path_ext(p).is_some_and(|e| e != ft::PROJECT))
                            .collect()
                    })
                    .unwrap_or_default();
                // parts of the assembly that live in other folders
                if let Some(a) = &self.asm {
                    for p in a.data.parts.iter().filter_map(|p| p.source.clone()) {
                        if !files.iter().any(|f| same_file(f, &p)) {
                            files.push(p);
                        }
                    }
                }
                files.sort();
                let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Projekt".into());
                let d = ProjData { name, main: Some(rel_to(&pdir, &main)), files: files.iter().map(|f| rel_to(&pdir, f)).collect() };
                write(path, kind, None, d)
            }
            _ => Err(format!("unbekannter Dateityp .{kind}")),
        }
    }

    /// Opens one of the files of this module. Reports success itself.
    pub(super) fn open_project_file(&mut self, kind: &'static str, path: &Path) -> Result<(), String> {
        match kind {
            ft::MATERIAL => {
                let (_, d): (Option<PathBuf>, MatData) = read(path, kind)?;
                if !(d.density.is_finite() && d.density > 0.0) {
                    return Err("die Dichte muss größer als null sein".into());
                }
                if !self.part_open() {
                    return Err("ein Material wird einem Teil zugewiesen – zuerst ein Teil öffnen".into());
                }
                let (rho, color, name) = (d.density, d.color, d.name.clone());
                self.commit(&format!("Material {name} zugewiesen."), |m| {
                    m.density = rho * 1e-9;
                    m.appearance.color = color;
                });
                self.say(format!("Material {} zugewiesen: Dichte {} kg/m³.", name, crate::apps::num(rho)), MsgKind::Success);
            }
            ft::TEMPLATE => {
                let (_, d): (Option<PathBuf>, TplData) = read(path, kind)?;
                if d.part.is_none() && d.assembly.is_none() {
                    return Err("die Vorlage ist leer".into());
                }
                let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.leave_then(move |app| app.from_template(d, &name));
            }
            ft::BOM => {
                let (_, d): (Option<PathBuf>, BomFile) = read(path, kind)?;
                let mut t = format!("STÜCKLISTE DER BAUGRUPPE {}\n================================================\n\n", d.assembly.to_uppercase());
                t += &format!("{:<5} {:<28} {:>6} {:>14} {:>12} {:>12}\n", "Pos.", "Teil", "Menge", "Volumen mm³", "Masse kg", "Gesamt kg");
                for r in &d.rows {
                    t += &format!("{:<5} {:<28} {:>6} {:>14.2} {:>12.4} {:>12.4}\n", r.pos, r.part, r.qty, r.volume, r.mass, r.mass * r.qty as f64);
                }
                t += &format!("\n{:<34} {:>6} {:>40.4}\n", "Summe", d.count, d.total_mass);
                self.creo.tools.info = Some((format!("Informationsfenster ({})", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()), t));
                self.say(format!("Stückliste {} geöffnet ({} Positionen).", d.assembly, d.rows.len()), MsgKind::Success);
            }
            ft::LIBRARY => {
                let (_, d): (Option<PathBuf>, LibData) = read(path, kind)?;
                if d.parts.is_empty() {
                    return Err("die Bibliothek ist leer".into());
                }
                let n = d.parts.len();
                self.lib_view = Some(LibView { name: d.name, parts: d.parts });
                self.say(format!("Bibliothek mit {n} Teil(en) geöffnet."), MsgKind::Success);
            }
            ft::RENDER => {
                let (model, d): (_, RndData) = read(path, kind)?;
                let asm = model.as_deref().is_some_and(|m| ft::is_assembly(&m.to_string_lossy()));
                if !self.tool_file_model(path, model.as_deref(), asm)? {
                    return Ok(());
                }
                if self.creo.home {
                    return Err("zuerst ein Teil oder eine Baugruppe öffnen".into());
                }
                let a = &mut self.apps;
                a.render_scene = d.scene.min(2);
                a.render_mat = d.material.min(crate::apps::raytrace::MATERIALS.len() - 1);
                a.render_size = d.size.min(3);
                a.render_ground = d.ground;
                a.render_mirror = d.mirror;
                a.render_exposure = d.exposure;
                a.render_az = d.light_az;
                a.render_el = d.light_el;
                a.render_quality = d.quality.min(2);
                a.render_open = true;
                a.render_auto = true;
                if let Some(v) = d.view {
                    self.camera.target = V3::from_array(v.target);
                    self.camera.rot = glam::DQuat::from_array(v.rot).normalize();
                    self.camera.scale = v.scale.max(1e-6);
                    self.camera.perspective = v.perspective;
                    self.fit_pending = false;
                }
                self.say(format!("Render-Projekt geöffnet: {}", path.display()), MsgKind::Success);
            }
            ft::WIRING => {
                let (model, d): (_, WireData) = read(path, kind)?;
                if !self.tool_file_model(path, model.as_deref(), true)? {
                    return Ok(());
                }
                let Some(a) = self.asm.as_mut() else {
                    return Err("eine Verdrahtung gehört zu einer Baugruppe – zuerst die Baugruppe öffnen".into());
                };
                let n = d.wiring.wires.len();
                a.data.wiring = d.wiring;
                a.assembler.active = true;
                self.dirty = true;
                self.tab = Tab::Tools;
                self.say(format!("Verdrahtung geöffnet: {n} Leitung(en)."), MsgKind::Success);
            }
            ft::MACRO => {
                let (_, d): (Option<PathBuf>, MacroData) = read(path, kind)?;
                let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.run_macro(&name, &d)?;
            }
            ft::PROJECT => {
                let (_, d): (Option<PathBuf>, ProjData) = read(path, kind)?;
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                let files: Vec<PathBuf> = d.files.iter().map(|f| resolve(&dir, f)).collect();
                let main = d.main.as_deref().map(|m| resolve(&dir, m));
                let missing = files.iter().filter(|f| !f.exists()).count();
                self.proj_view = Some(ProjView { name: d.name.clone(), main: main.clone(), files });
                if let Some(m) = main.filter(|m| m.exists()) {
                    let open = self.path.as_deref().is_some_and(|p| same_file(p, &m));
                    if !open {
                        self.leave_then(|app| app.load(m));
                    }
                }
                let note = if missing > 0 { format!(" – {missing} Datei(en) fehlen") } else { String::new() };
                self.say(format!("Projekt {} geöffnet{note}.", d.name), if missing > 0 { MsgKind::Warning } else { MsgKind::Success });
            }
            _ => return Err(format!("unbekannter Dateityp .{kind}")),
        }
        Ok(())
    }

    fn from_template(&mut self, d: TplData, name: &str) {
        match (d.part, d.assembly) {
            (_, Some(asm)) => {
                self.new_part_named("ASM0001");
                let mut asm = asm;
                asm.name = "ASM0001".into();
                self.data = asm.skeleton.clone();
                self.asm = Some(assembly::AsmSession::new(asm));
                self.asm_regenerate(false);
            }
            (Some(part), None) => {
                self.new_part_named("PRT0001");
                let mut part = part;
                part.name = "PRT0001".into();
                self.data = part;
                self.regenerate(false);
            }
            (None, None) => {},
        }
        self.path = None;
        self.mark_saved();
        self.fit_pending = true;
        self.say(format!("Neues Dokument aus der Vorlage {} erzeugt.", name), MsgKind::Success);
    }

    /// Runs a macro on the open part (a new part when none is open). All steps or none: a
    /// failing step leaves the part unchanged. One undo step.
    pub fn run_macro(&mut self, name: &str, m: &MacroData) -> Result<(), String> {
        if m.steps.is_empty() {
            return Err("das Makro enthält keine Schritte".into());
        }
        if let Some(s) = m.steps.iter().find(|s| MACRO_BLOCKED.contains(&s.tool.as_str())) {
            return Err(format!("Makros dürfen keine Dateien lesen oder schreiben ({} ist nicht erlaubt)", s.tool));
        }
        if self.creo.home {
            self.new_part();
        }
        if !self.part_open() {
            return Err("ein Makro arbeitet an einem Teil – zuerst ein Teil öffnen".into());
        }
        let mut s = crate::mcp::Session::new();
        s.load(self.data.clone(), None);
        for (i, st) in m.steps.iter().enumerate() {
            s.call(&st.tool, &st.args).map_err(|e| format!("Schritt {} ({}): {} – das Teil bleibt unverändert", i + 1, st.tool, e))?;
        }
        let data = s.data.clone();
        let n = m.steps.len();
        self.commit(&format!("Makro {name} ausgeführt."), |d| *d = data);
        self.say(format!("Makro {name} ausgeführt ({n} Schritt(e)). Rückgängig macht es in einem Schritt rückgängig."), MsgKind::Success);
        Ok(())
    }

    /// Datei ▸ Makro ausführen …
    pub fn run_macro_dialog(&mut self) {
        let dir = self.save_dir(self.path.as_ref());
        self.pick(super::creo::PickMode::Open, "Makro ausführen", "SolidWork-Makro (.swmacro)", &[ft::MACRO], Some(dir), "", |app, p| app.open_tool_file(&p));
    }

    /// Datei ▸ SolidWork-Dateien: the entries of the file menu. Returns true when one was chosen.
    pub fn file_menu_sw_items(&mut self, ui: &mut egui::Ui, item: impl Fn(&mut egui::Ui, super::icons::Icon, &str, bool) -> egui::Response) -> bool {
        use super::icons::Icon;
        let part = self.part_open();
        let model = !self.creo.home && !self.drawing_active() && !self.page_open();
        let asm = self.in_asm();
        let wiring = self.asm.as_ref().is_some_and(|a| !a.data.wiring.is_empty());
        let saved = self.path.is_some();
        let params = part && !self.data.parameters.is_empty();
        let entries: [(Icon, &str, bool, Option<&'static str>); 9] = [
            (Icon::SaveAs, "Als Vorlage speichern (.swtpl)", model, Some(ft::TEMPLATE)),
            (Icon::SaveAs, "Material speichern (.swmat)", part, Some(ft::MATERIAL)),
            (Icon::SaveAs, "Zur Bibliothek hinzufügen (.swlib)", model, Some(ft::LIBRARY)),
            (Icon::SaveAs, "Stückliste speichern (.swbom)", asm, Some(ft::BOM)),
            (Icon::SaveAs, "Verdrahtung speichern (.swwire)", wiring, Some(ft::WIRING)),
            (Icon::SaveAs, "Render-Projekt speichern (.swrnd)", model, Some(ft::RENDER)),
            (Icon::SaveAs, "Makro speichern (.swmacro)", params, Some(ft::MACRO)),
            (Icon::SaveAs, "Projekt speichern (.swproj)", saved, Some(ft::PROJECT)),
            (Icon::Open, "Makro ausführen …", true, None),
        ];
        for (icon, text, on, kind) in entries {
            if item(ui, icon, text, on).clicked() {
                match kind {
                    Some(k) => self.save_tool_file(k),
                    None => self.run_macro_dialog(),
                }
                return true;
            }
        }
        false
    }

    /// The windows of an opened library and an opened project.
    pub fn project_windows(&mut self, ctx: &egui::Context) {
        if let Some(lib) = self.lib_view.take() {
            let mut open = true;
            let mut act: Option<(usize, bool)> = None;
            let can_insert = self.in_asm() && !self.busy();
            open &= dlgkit::Dlg::new("sw_library", format!("Bibliothek {}", lib.name)).width(420.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (i, p) in lib.parts.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&p.name).strong());
                            ui.weak(format!("{} Features", p.features.len()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Öffnen").on_hover_text("Als neues, ungespeichertes Teil öffnen").clicked() {
                                    act = Some((i, false));
                                }
                                if ui.add_enabled(can_insert, egui::Button::new("Einbauen")).on_hover_text("In die offene Baugruppe einbauen").on_disabled_hover_text("Einbauen geht in einer offenen Baugruppe").clicked() {
                                    act = Some((i, true));
                                }
                            });
                        });
                    }
                });
            });
            if let Some((i, insert)) = act {
                let data = lib.parts[i].clone();
                if insert {
                    self.stage_device_part(data, None, None, None);
                } else {
                    self.leave_then(|app| {
                        app.new_part_named(&data.name);
                        app.data = data;
                        app.regenerate(false);
                        app.mark_saved();
                    });
                }
            }
            if open {
                self.lib_view = Some(lib);
            }
        }
        if let Some(pv) = self.proj_view.take() {
            let mut open = true;
            let mut load = None;
            open &= dlgkit::Dlg::new("sw_project", format!("Projekt {}", pv.name)).width(420.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for f in &pv.files {
                        let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        let kind = ft::path_ext(f).map(label_of).unwrap_or("Datei");
                        let main = pv.main.as_deref().is_some_and(|m| same_file(m, f));
                        ui.horizontal(|ui| {
                            let t = RichText::new(&name);
                            ui.label(if main { t.strong() } else { t });
                            ui.weak(kind);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if f.exists() {
                                    if ui.button("Öffnen").clicked() {
                                        load = Some(f.clone());
                                    }
                                } else {
                                    ui.weak("fehlt");
                                }
                            });
                        });
                    }
                });
            });
            if let Some(f) = load {
                self.open_file(f);
            }
            if open {
                self.proj_view = Some(pv);
            }
        }
    }
}

fn label_of(kind: &str) -> &'static str {
    match kind {
        ft::PART => "Teil",
        ft::ASSEMBLY => "Baugruppe",
        ft::DRAWING => "Zeichnung",
        k => label(k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> App {
        let mut app = App::new(None);
        app.async_preview = false;
        app
    }

    fn with_part(dir: &Path) -> App {
        let mut app = fresh();
        app.leave_home();
        app.data = super::super::demo::bracket();
        app.regenerate(false);
        app.save_part_to(dir.join("teil.swprt"));
        app
    }

    #[test]
    fn material_round_trip_sets_density_and_colour() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_part(dir.path());
        app.data.density = 2700.0e-9;
        app.data.appearance.color = [0.8, 0.2, 0.1];
        let p = dir.path().join("alu.swmat");
        app.save_tool_file_to(ft::MATERIAL, &p);
        let (_, m): (Option<PathBuf>, MatData) = read(&p, ft::MATERIAL).unwrap();
        assert_eq!(m.name, "Aluminium");
        app.data.density = 7850.0e-9;
        app.load(p);
        assert!((app.data.density - 2700.0e-9).abs() < 1e-15);
        assert_eq!(app.data.appearance.color, [0.8, 0.2, 0.1]);
    }

    #[test]
    fn template_starts_an_unsaved_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_part(dir.path());
        let n = app.data.features.len();
        app.save_tool_file_to(ft::TEMPLATE, &dir.path().join("vorlage.swtpl"));
        let mut b = fresh();
        b.load(dir.path().join("vorlage.swtpl"));
        assert_eq!(b.data.features.len(), n);
        assert!(b.path.is_none() && !b.dirty);
        assert_eq!(b.data.name, "PRT0001");
    }

    #[test]
    fn library_collects_parts_and_builds_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_part(dir.path());
        let p = dir.path().join("eigene.swlib");
        app.save_tool_file_to(ft::LIBRARY, &p);
        app.data.name = "ZWEITES".into();
        app.save_tool_file_to(ft::LIBRARY, &p);
        app.save_tool_file_to(ft::LIBRARY, &p); // same name again: replaced, not doubled
        let mut b = fresh();
        b.load(p);
        assert_eq!(b.lib_view.as_ref().map(|l| l.parts.len()), Some(2));
    }

    #[test]
    fn macro_applies_parameters_in_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_part(dir.path());
        app.commit("p", |d| d.parameters.push(Parameter { name: "BREITE".into(), expr: "42".into(), note: String::new(), kind: Default::default(), unit: String::new() }));
        let p = dir.path().join("param.swmacro");
        app.save_tool_file_to(ft::MACRO, &p);
        app.commit("p", |d| d.parameters[0].expr = "10".into());
        let undo = app.undo.len();
        app.load(p);
        assert_eq!(app.data.parameters.iter().find(|q| q.name == "BREITE").map(|q| q.expr.as_str()), Some("42"));
        assert_eq!(app.undo.len(), undo + 1);
    }

    #[test]
    fn macros_may_not_touch_files_and_fail_atomically() {
        let mut app = fresh();
        app.leave_home();
        app.new_part();
        let blocked = MacroData { description: String::new(), steps: vec![MacroStep { tool: "save_model".into(), args: Map::new() }] };
        assert!(app.run_macro("x", &blocked).is_err());
        let before = app.data.clone();
        let mut args = Map::new();
        args.insert("parameters".into(), serde_json::json!({ "A": 5 }));
        let half = MacroData { description: String::new(), steps: vec![MacroStep { tool: "set_parameters".into(), args }, MacroStep { tool: "no_such_tool".into(), args: Map::new() }] };
        assert!(app.run_macro("x", &half).is_err());
        assert_eq!(app.data.parameters, before.parameters);
    }

    #[test]
    fn bom_render_wiring_and_project_files() {
        let dir = tempfile::tempdir().unwrap();
        let asm_path = dir.path().join("kurbel.swasm");
        std::fs::write(&asm_path, serde_json::to_string(&super::super::mechanism::demo_assembly()).unwrap()).unwrap();
        let mut app = fresh();
        app.load(asm_path.clone());
        assert!(app.in_asm());

        // bill of materials: written from the assembly, shown in the information window
        let bom = dir.path().join("kurbel.swbom");
        app.save_tool_file_to(ft::BOM, &bom);
        let (_, b): (Option<PathBuf>, BomFile) = read(&bom, ft::BOM).unwrap();
        assert!(!b.rows.is_empty() && b.count >= b.rows.len());
        app.creo.tools.info = None;
        app.load(bom);
        assert!(app.creo.tools.info.as_ref().is_some_and(|(_, t)| t.contains("STÜCKLISTE")));

        // render project: settings and view come back
        app.apps.render_scene = 2;
        app.apps.render_exposure = 1.7;
        app.camera.scale = 77.0;
        app.save_tool_file_to(ft::RENDER, &dir.path().join("kurbel.swrnd"));
        let mut r = fresh();
        r.load(dir.path().join("kurbel.swrnd"));
        assert!(r.in_asm() && r.apps.render_open);
        assert_eq!((r.apps.render_scene, r.apps.render_exposure, r.camera.scale), (2, 1.7, 77.0));

        // wiring of the assembly
        app.asm.as_mut().unwrap().data.wiring.programs.push(crate::pcb::circuit::Program { comp: 1, pin: "GPIO2".into(), mode: crate::pcb::circuit::Mode::High });
        app.save_tool_file_to(ft::WIRING, &dir.path().join("kurbel.swwire"));
        let mut w = fresh();
        w.load(dir.path().join("kurbel.swwire"));
        assert_eq!(w.asm.as_ref().unwrap().data.wiring.programs.len(), 1);

        // project: every SolidWork file of the folder, the assembly opened with it
        app.save_tool_file_to(ft::PROJECT, &dir.path().join("kurbel.swproj"));
        let mut p = fresh();
        p.load(dir.path().join("kurbel.swproj"));
        let pv = p.proj_view.as_ref().unwrap();
        assert!(pv.files.len() >= 4, "{:?}", pv.files);
        assert!(p.in_asm());
    }
}
