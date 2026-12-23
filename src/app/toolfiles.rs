//! Project files of the tools: `.swslice` (Slicer), `.swcam` (CNC), `.swsim` (Live-Simulation),
//! `.swsch` (Leiterplatte: schematic and board) and `.swanim` (Mechanismus animation).
//!
//! Each file is JSON: a header naming the type, the part or assembly it belongs to, and the
//! tool's own data. Opening one opens that model (if it is not open already) and then the tool.
//! Printer network settings (host, API key) are never written into a slicer project.

use super::*;
use crate::filetypes as ft;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    /// the file type, e.g. "swcam"
    solidwork: String,
    version: u32,
    /// the part or assembly this file belongs to
    #[serde(default)]
    model: Option<PathBuf>,
    data: T,
}

#[derive(Serialize, Deserialize)]
pub struct SliceData {
    pub settings: crate::slicer::Settings,
    pub quality: usize,
    pub placement: crate::slicer::mesh::Placement,
}

#[derive(Serialize, Deserialize)]
pub struct CamData {
    pub setup: crate::cam::Setup,
}

#[derive(Serialize, Deserialize)]
pub struct SimData {
    pub studies: Vec<crate::model::sim::Study>,
    #[serde(default)]
    pub active: usize,
}

#[derive(Serialize, Deserialize)]
pub struct AnimData {
    pub mechanism: crate::model::mechanism::Mechanism,
}

/// Writes a tool file.
pub fn write<T: Serialize>(path: &Path, kind: &str, model: Option<PathBuf>, data: T) -> Result<(), String> {
    let env = Envelope { solidwork: kind.to_string(), version: VERSION, model, data };
    let json = serde_json::to_string_pretty(&env).map_err(|e| e.to_string())?;
    crate::model::fileio::write_atomic(path, json).map_err(|e| e.to_string())
}

/// Reads a tool file of the given type: (model it belongs to, data).
pub fn read<T: DeserializeOwned>(path: &Path, kind: &str) -> Result<(Option<PathBuf>, T), String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let env: Envelope<T> = serde_json::from_str(&s).map_err(|e| format!("keine gültige .{kind}-Datei ({e})"))?;
    if env.solidwork != kind {
        return Err(format!("die Datei ist eine .{}-Datei, keine .{kind}-Datei", env.solidwork));
    }
    if env.version > VERSION {
        return Err(format!("die Datei stammt aus einer neueren SolidWork-Version (Format {})", env.version));
    }
    // the model may have moved together with the project file: look next to it as well
    let model = env.model.map(|m| {
        if m.exists() {
            return m;
        }
        match (path.parent(), m.file_name()) {
            (Some(dir), Some(name)) if dir.join(name).exists() => dir.join(name),
            _ => m,
        }
    });
    Ok((model, env.data))
}

/// The model a project file belongs to.
pub(super) fn model_of(path: &Path, kind: &str) -> Option<PathBuf> {
    read::<serde::de::IgnoredAny>(path, kind).ok()?.0
}

pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

pub(super) fn label(kind: &str) -> &'static str {
    match kind {
        ft::MATERIAL => "Material",
        ft::LIBRARY => "Bibliothek",
        ft::RENDER => "Render-Projekt",
        ft::WIRING => "Verdrahtung",
        ft::BOM => "Stückliste",
        ft::PROJECT => "Projekt",
        ft::TEMPLATE => "Vorlage",
        ft::MACRO => "Makro",
        ft::FORMAT => "Format",
        ft::NOTEBOOK => "Notizbuch",
        ft::SLICE => "Slicer-Projekt",
        ft::CAM => "CNC-Projekt",
        ft::SIM => "Simulation",
        ft::SCHEMATIC => "Schaltplan",
        ft::ANIM => "Animation",
        _ => "Projekt",
    }
}

impl App {
    /// Saves the current tool's project file (`kind` is one of the `.sw*` tool types).
    pub fn save_tool_file(&mut self, kind: &'static str) {
        // the name given in Datei ▸ Neu, as long as it is still that part's project
        let named = |p: &Option<(String, String)>| p.as_ref().filter(|p| p.1 == self.data.name).map(|p| p.0.clone());
        let base = match kind {
            ft::SLICE => named(&self.print.project),
            ft::CAM => named(&self.cnc.project),
            ft::SCHEMATIC => Some(self.pcb.project.name.clone()).filter(|n| !n.is_empty()),
            _ => None,
        }
        .unwrap_or_else(|| self.data.name.clone())
        .to_lowercase();
        let dir = self.save_dir(self.path.as_ref());
        let what = label(kind);
        self.pick(super::creo::PickMode::Save, &format!("{what} speichern"), &format!("SolidWork {what} (.{kind})"), &[kind], Some(dir), &format!("{base}.{kind}"), move |app, mut path| {
            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case(kind)) {
                path.set_extension(kind);
            }
            app.save_tool_file_to(kind, &path);
        });
    }

    /// Writes the current tool's project file to `path` (also used by tests).
    pub fn save_tool_file_to(&mut self, kind: &'static str, path: &Path) {
        let model = self.path.clone();
        let res = match kind {
            ft::SLICE => {
                let mut settings = self.print.settings.clone();
                settings.events.clear();
                write(path, kind, model, SliceData { settings, quality: self.print.quality, placement: self.print.placement.clone() })
            }
            ft::CAM => write(path, kind, model, CamData { setup: self.cnc.setup.clone() }),
            ft::SIM => {
                if self.data.sims.is_empty() {
                    Err("dieses Teil hat noch keine Simulationsstudie".into())
                } else {
                    write(path, kind, model, SimData { studies: self.data.sims.clone(), active: self.data.sim_active })
                }
            }
            ft::SCHEMATIC => {
                let v: serde_json::Value = serde_json::from_str(&self.pcb.to_json()).unwrap_or_default();
                write(path, kind, None, v)
            }
            ft::ANIM => match self.asm.as_ref() {
                Some(a) if !a.data.mechanism.is_empty() => write(path, kind, model, AnimData { mechanism: a.data.mechanism.clone() }),
                Some(_) => Err("die Baugruppe hat noch keinen Mechanismus".into()),
                None => Err("eine Animation gehört zu einer Baugruppe".into()),
            },
            _ => self.save_project_file_to(kind, path),
        };
        match res {
            Ok(()) => {
                if kind == ft::SCHEMATIC {
                    self.pcb.mark_clean();
                }
                self.tool_doc(kind, path);
                self.say(format!("{} gespeichert: {}", label(kind), path.display()), MsgKind::Success)
            }
            Err(e) => self.say(format!("{} nicht gespeichert: {}", label(kind), e), MsgKind::Error),
        }
    }

    /// Opens a tool file: its model first (when it is not the open one), then the tool.
    pub fn open_tool_file(&mut self, path: &Path) {
        let Some(kind) = ft::path_ext(path) else { return };
        if let Err(e) = self.try_open_tool_file(kind, path) {
            self.say(format!("{} konnte nicht geöffnet werden: {}", label(kind), e), MsgKind::Error);
        }
    }

    /// Makes `model` the open part or assembly, synchronously. Ok(false) when the user is asked
    /// about unsaved work first: `file`, the tool file, opens again after that.
    pub(super) fn tool_file_model(&mut self, file: &Path, model: Option<&Path>, assembly: bool) -> Result<bool, String> {
        let Some(m) = model else {
            return Ok(true);
        };
        if self.path.as_deref().is_some_and(|p| same_file(p, m)) && !self.creo.home {
            return Ok(true);
        }
        if !m.exists() {
            return Err(format!("das zugehörige Modell {} wurde nicht gefunden", m.display()));
        }
        if assembly != ft::is_assembly(&m.to_string_lossy()) {
            return Err(format!("{} ist nicht der passende Modelltyp", m.display()));
        }
        if !self.creo.home && self.has_unsaved() {
            let (file, m) = (file.to_path_buf(), m.to_path_buf());
            self.discard_then(move |app| {
                app.load_now(m.clone());
                if app.path.as_deref().is_some_and(|p| same_file(p, &m)) {
                    app.open_tool_file(&file);
                } else {
                    app.say(format!("{} ließ sich nicht öffnen", m.display()), MsgKind::Error);
                }
            });
            return Ok(false);
        }
        self.load_now(m.to_path_buf());
        if !self.path.as_deref().is_some_and(|p| same_file(p, m)) {
            return Err(format!("{} ließ sich nicht öffnen", m.display()));
        }
        Ok(true)
    }

    fn try_open_tool_file(&mut self, kind: &'static str, path: &Path) -> Result<(), String> {
        match kind {
            ft::SLICE => {
                let (model, d): (_, SliceData) = read(path, kind)?;
                if !self.tool_file_model(path, model.as_deref(), false)? {
                    return Ok(());
                }
                if !d.settings.validate().is_empty() {
                    return Err("die Druckeinstellungen sind ungültig".into());
                }
                self.print.settings = d.settings;
                self.print.quality = d.quality.min(5);
                self.print.placement = d.placement;
                self.print_open();
            }
            ft::CAM => {
                let (model, d): (_, CamData) = read(path, kind)?;
                if !self.tool_file_model(path, model.as_deref(), false)? {
                    return Ok(());
                }
                if !d.setup.validate().is_empty() {
                    return Err("die CNC-Einrichtung ist ungültig".into());
                }
                self.cnc.setup = d.setup;
                self.cnc.out = None;
                self.cnc_open();
            }
            ft::SIM => {
                let (model, d): (_, SimData) = read(path, kind)?;
                if d.studies.is_empty() {
                    return Err("die Datei enthält keine Studie".into());
                }
                if !self.tool_file_model(path, model.as_deref(), false)? {
                    return Ok(());
                }
                if self.in_asm() || self.creo.home {
                    return Err("eine Simulation gehört zu einem Teil – zuerst das Teil öffnen".into());
                }
                let n = d.studies.len();
                let active = d.active.min(n - 1);
                self.commit(&format!("Simulation geöffnet ({n} Studie(n))."), |m| {
                    m.sims = d.studies;
                    m.sim_active = active;
                });
                self.sim_reset_view();
                self.tab = Tab::LiveSim;
            }
            ft::SCHEMATIC => {
                let (_, v): (Option<PathBuf>, serde_json::Value) = read(path, kind)?;
                self.pcb_discard_then(move |app| {
                    app.leave_home();
                    app.pcb.load_json(&v.to_string());
                    app.pcb.mark_clean();
                    app.pcb_open();
                });
            }
            ft::ANIM => {
                let (model, d): (_, AnimData) = read(path, kind)?;
                if !self.tool_file_model(path, model.as_deref(), true)? {
                    return Ok(());
                }
                let Some(a) = self.asm.as_mut() else {
                    return Err("eine Animation gehört zu einer Baugruppe – zuerst die Baugruppe öffnen".into());
                };
                let has_result = !d.mechanism.results.is_empty();
                a.data.mechanism = d.mechanism;
                self.dirty = true;
                self.mech_open();
                if has_result && self.mech.play.is_none() {
                    self.mech_toggle_playback();
                    if let Some(p) = self.mech.play.as_mut() {
                        p.playing = true;
                    }
                }
            }
            _ => {
                // materials, libraries, templates, macros … report on their own
                return self.open_project_file(kind, path);
            }
        }
        if matches!(kind, ft::SLICE | ft::CAM) {
            self.guest_model = self.path.clone();
        }
        self.tool_doc(kind, path);
        self.say(format!("{} geöffnet: {}", label(kind), path.display()), MsgKind::Success);
        Ok(())
    }
}

impl App {
    /// Ribbon group "Projekt" of a tool: save this tool's file, open one of the same type.
    pub fn tool_file_group(&mut self, ui: &mut eframe::egui::Ui, kind: &'static str, can_save: bool) {
        use super::icons::Icon;
        use super::ribbon::{group, small, stack};
        let what = label(kind);
        group(ui, "Projekt", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Save, "Speichern", can_save, false).on_hover_text(format!("{what} als .{kind}-Datei speichern")).clicked() {
                    self.save_tool_file(kind);
                }
                if small(ui, Icon::Open, "Öffnen", true, false).on_hover_text(format!("{what} (.{kind}) öffnen – das zugehörige Modell wird mitgeöffnet")).clicked() {
                    let dir = self.save_dir(self.path.as_ref());
                    self.pick(super::creo::PickMode::Open, &format!("{what} öffnen"), &format!("SolidWork {what} (.{kind})"), &[kind], Some(dir), "", |app, p| app.open_file(p));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh app with the demo bracket saved as `teil.swprt` in `dir`.
    fn app_with_part(dir: &Path) -> (App, PathBuf) {
        let mut app = App::new(None);
        app.leave_home();
        app.data = super::super::demo::bracket();
        let p = dir.join("teil.swprt");
        app.save_part_to(p.clone());
        (app, p)
    }

    fn fresh() -> App {
        let mut app = App::new(None);
        app.async_preview = false;
        app
    }

    #[test]
    fn slicer_and_cnc_projects_reopen_with_their_part() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, part) = app_with_part(dir.path());
        app.print.quality = 3;
        app.print.settings.events.clear();
        app.save_tool_file_to(ft::SLICE, &dir.path().join("teil.swslice"));
        app.save_tool_file_to(ft::CAM, &dir.path().join("teil.swcam"));

        let mut b = fresh();
        b.load(dir.path().join("teil.swslice"));
        assert!(b.path.as_deref().is_some_and(|p| same_file(p, &part)), "part not opened: {:?}", b.path);
        assert!(b.print.open && b.tab == Tab::Print);
        assert_eq!(b.print.quality, 3);
        assert_eq!(b.print.settings.printer.name(), app.print.settings.printer.name());

        // CNC project of the same, already open part: no reload, straight into the CNC
        b.load(dir.path().join("teil.swcam"));
        assert!(b.cnc.open && b.tab == Tab::Cnc && !b.print.open);
        assert_eq!(b.cnc.setup.ops.len(), app.cnc.setup.ops.len());
    }

    #[test]
    fn project_files_find_a_moved_model_next_to_them() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = app_with_part(dir.path());
        app.save_tool_file_to(ft::CAM, &dir.path().join("teil.swcam"));
        let moved = tempfile::tempdir().unwrap();
        for f in ["teil.swprt", "teil.swcam"] {
            std::fs::rename(dir.path().join(f), moved.path().join(f)).unwrap();
        }
        let mut b = fresh();
        b.load(moved.path().join("teil.swcam"));
        assert!(b.path.as_deref().is_some_and(|p| same_file(p, &moved.path().join("teil.swprt"))));
        assert!(b.cnc.open);
    }

    #[test]
    fn simulation_studies_reopen_on_the_part() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = app_with_part(dir.path());
        app.data.sims.push(crate::model::sim::Study::new(1, "Statik 1".into(), crate::model::sim::StudyKind::Structural));
        app.data.sims.push(crate::model::sim::Study::new(2, "Wärme 1".into(), crate::model::sim::StudyKind::Thermal));
        app.data.sim_active = 1;
        app.save_tool_file_to(ft::SIM, &dir.path().join("teil.swsim"));
        let mut b = fresh();
        b.load(dir.path().join("teil.swsim"));
        assert_eq!(b.data.sims.len(), 2);
        assert_eq!(b.data.sim_active, 1);
        assert_eq!(b.tab, Tab::LiveSim);
    }

    #[test]
    fn schematic_reopens_without_a_model() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(None);
        app.leave_home();
        app.pcb_open();
        app.pcb.project.board.rect_outline(0.0, 0.0, 70.0, 40.0);
        let outline = app.pcb.project.board.outline.clone();
        app.save_tool_file_to(ft::SCHEMATIC, &dir.path().join("platine.swsch"));
        let mut b = fresh();
        b.load(dir.path().join("platine.swsch"));
        assert!(b.pcb.open && b.tab == Tab::Pcb);
        assert_eq!(b.pcb.project.board.outline, outline);
    }

    #[test]
    fn animation_reopens_its_assembly_and_mechanism() {
        let dir = tempfile::tempdir().unwrap();
        let asm_path = dir.path().join("kurbel.swasm");
        std::fs::write(&asm_path, serde_json::to_string(&super::super::mechanism::demo_assembly()).unwrap()).unwrap();
        let mut app = fresh();
        app.load(asm_path.clone());
        assert!(app.in_asm());
        let joints = app.asm.as_ref().unwrap().data.mechanism.joints.len();
        assert!(joints > 0);
        app.save_tool_file_to(ft::ANIM, &dir.path().join("kurbel.swanim"));
        // the animation brings its mechanism into a copy of the assembly without one
        let mut bare = super::super::mechanism::demo_assembly();
        bare.mechanism = Default::default();
        std::fs::write(&asm_path, serde_json::to_string(&bare).unwrap()).unwrap();
        let mut b = fresh();
        b.load(dir.path().join("kurbel.swanim"));
        assert!(b.in_asm() && b.mech.active && b.tab == Tab::Mech);
        assert_eq!(b.asm.as_ref().unwrap().data.mechanism.joints.len(), joints);
    }

    #[test]
    fn wrong_file_type_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = app_with_part(dir.path());
        app.save_tool_file_to(ft::CAM, &dir.path().join("teil.swcam"));
        std::fs::rename(dir.path().join("teil.swcam"), dir.path().join("teil.swslice")).unwrap();
        assert!(read::<SliceData>(&dir.path().join("teil.swslice"), ft::SLICE).is_err());
    }
}
