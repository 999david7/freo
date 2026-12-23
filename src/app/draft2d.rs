//! 2D-Konstruktion: SolidWork's 2D drafting application (Anwendungen ▸ 2D-Konstruktion or
//! Datei ▸ Neu ▸ 2D-Konstruktion). Separate from Zeichnungen (drawings derived from 3D models).
//!
//! The drafting itself — commands, prompts, object snaps, selection, grips, undo, DXF, plotting —
//! is the CADCraft engine (vendor/cadcraft, MIT OR Apache-2.0; see vendor/cadcraft/NOTICE). This
//! file is SolidWork's own user interface for it: the ribbon, the navigator panel, the drawing
//! area, the German command line and the dialogs. Drawing a display list with egui follows the
//! way CADCraft's own egui front end draws one.

use super::dlgkit::{self, btn, chk, combo, lbl, lbl_dim};
use super::icons::{self, Icon};
use super::ribbon::{group, group_drop, group_menu, large, menu_item, small, stack, theme::*};
use super::windows::SaveAnswer;
use super::*;
use crate::draft::color::Rgb;
use crate::draft::doc::{Handle, Space};
use crate::draft::engine::snap::{self, SnapHit};
use crate::draft::render::{DisplayList, Kind};
use crate::draft::{self, de, Input, Session, Vec2};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[path = "draft2d_extra.rs"]
mod extra;
#[path = "draft2d_catalog.rs"]
pub mod catalog;
#[path = "draft2d_cmds.rs"]
mod cmds;
#[path = "draft2d_view3d.rs"]
pub mod view3d;

const SELC: Color32 = Color32::from_rgb(0, 168, 60);
const PREC: Color32 = Color32::from_rgb(0, 150, 255);
const SNAPC: Color32 = Color32::from_rgb(235, 140, 0);
const GRIPC: Color32 = Color32::from_rgb(40, 110, 230);
const HOTC: Color32 = Color32::from_rgb(230, 40, 40);

/// Plotten dialog state.
#[derive(Clone, Debug)]
pub struct PlotDlg {
    pub paper: usize,
    pub portrait: bool,
    pub scale: usize,
    pub lineweights: bool,
}

impl Default for PlotDlg {
    fn default() -> Self {
        PlotDlg { paper: 1, portrait: false, scale: 0, lineweights: true }
    }
}

/// The module's ribbon pages, shown as contextual tabs while 2D-Konstruktion is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum D2Page {
    #[default]
    Start,
    Insert,
    Annotate,
    Param,
    View,
    Manage,
    Output,
    Blatt,
    Model3d,
}

/// "Neues Blatt" dialog state.
#[derive(Clone, Debug)]
pub struct SheetDlg {
    pub name: String,
    pub paper: usize,
    pub portrait: bool,
    /// Index into [`crate::draft::SCALES`] (0 = fit).
    pub scale: usize,
    pub frame: bool,
    pub fields: Vec<(String, String)>,
}

/// "Schriftfeld" dialog state: the title block reference and its values.
#[derive(Clone, Debug)]
pub struct TitleDlg {
    pub handle: String,
    pub layout: String,
    pub rename: String,
    pub fields: Vec<(String, String)>,
}

/// The cached display list of the drawing and what it was built for.
struct ListCache {
    key: (u64, u64, u64),
    space: Space,
    scale: f64,
    list: DisplayList,
}

pub struct D2Ui {
    pub open: bool,
    /// The CADCraft engine session holding the drawing.
    pub s: Session,
    list: Option<ListCache>,
    pub cmdline: String,
    pub focus_cmd: bool,
    /// The object snap the cursor is held by.
    pub snap: Option<SnapHit>,
    /// The effective cursor (snapped) in drawing coordinates.
    pub cursor: Option<Vec2>,
    pub hot_grips: Vec<(Handle, usize)>,
    pub layers_open: bool,
    pub plot: Option<PlotDlg>,
    /// White paper (true) or the graphics background of the settings.
    pub paper: bool,
    pub ribbon_guard: (u8, Option<std::time::Instant>),
    /// The drawing's file, when it was opened from or saved to one.
    pub path: Option<PathBuf>,
    /// The press that opened a selection window.
    press: Option<Pos2>,
    /// Text being edited in the properties panel: (key, text).
    prop_text: Option<(String, String)>,
    /// Frames left in which the view is fitted to the drawing (a new or opened drawing).
    pub fit: u8,
    /// The ribbon page (contextual tab) shown.
    pub page: D2Page,
    pub sheet_dlg: Option<SheetDlg>,
    pub title_dlg: Option<TitleDlg>,
    /// A symbol or block being placed by clicks: its block name.
    pub placing: Option<String>,
    /// The Parameter dialog is open.
    pub params_open: bool,
    /// Constraint glyphs drawn on the objects.
    pub show_constraints: bool,
    /// The symbol library is shown in the panel.
    pub symbols_open: bool,
    /// Dynamic input (F12): the prompt and what is typed follow the cursor, as in AutoCAD.
    pub dyn_input: bool,
    /// Lines entered on the command line, newest last (Up/Down recall them).
    pub hist: Vec<String>,
    hist_pos: Option<usize>,
    /// The settings dialog of a command (UNITS, DIMSTYLE …), when open.
    pub cmd_dlg: Option<cmds::CmdDlg>,
    /// "Alle Befehle" is open: its search text.
    pub browser: Option<String>,
    /// The model is shown in 3D (a preset view or 3DORBIT); None is the plan view.
    pub view3d: Option<view3d::View3d>,
}

impl Default for D2Ui {
    fn default() -> Self {
        D2Ui {
            open: false,
            s: draft::new_session(),
            list: None,
            cmdline: String::new(),
            focus_cmd: true,
            snap: None,
            cursor: None,
            hot_grips: Vec::new(),
            layers_open: false,
            plot: None,
            paper: true,
            ribbon_guard: (0, None),
            path: None,
            press: None,
            prop_text: None,
            fit: 3,
            page: D2Page::Start,
            sheet_dlg: None,
            title_dlg: None,
            placing: None,
            params_open: false,
            show_constraints: true,
            symbols_open: false,
            dyn_input: true,
            hist: Vec::new(),
            hist_pos: None,
            cmd_dlg: None,
            browser: None,
            view3d: None,
        }
    }
}

impl D2Ui {
    pub fn title(&self) -> String {
        format!("{}{}", draft::title(&self.s), if draft::dirty(&self.s) { " *" } else { "" })
    }
    /// Replace the session (a new or opened drawing): caches and transient state start afresh.
    pub fn set_session(&mut self, s: Session) {
        self.s = s;
        self.reset();
    }
    fn reset(&mut self) {
        self.list = None;
        self.snap = None;
        self.hot_grips.clear();
        self.press = None;
        self.prop_text = None;
        self.cmdline.clear();
        self.fit = 3;
        self.placing = None;
        self.title_dlg = None;
        self.sheet_dlg = None;
    }
    /// Show the Model tab or the sheet `name` (fitting the view the first time it is shown).
    pub fn show_space(&mut self, name: &str) {
        if self.s.running.is_some() {
            self.s.cancel();
        }
        let _ = self.s.execute("layout.set", &json!({ "name": name }));
        self.list = None;
        self.hot_grips.clear();
        self.fit = 2;
    }
    /// Run a typed line on the command line, with German command names and options.
    pub fn type_line(&mut self, text: &str) {
        let t = text.trim();
        let prompt = self.s.current_prompt();
        let r = if self.s.running.is_none() {
            if t.is_empty() {
                self.s.cmdline("")
            } else {
                self.s.cmdline(&de::command(t))
            }
        } else if t.is_empty() {
            self.s.input(Input::Enter)
        } else if let Some(k) = prompt.as_ref().and_then(|p| de::typed_keyword(t, &p.keywords)) {
            self.s.input(Input::Keyword(k))
        } else if prompt.as_ref().is_some_and(|p| p.accept.point && !(p.accept.number && de::is_decimal_comma(t))) && de::looks_like_coords(t) {
            // a coordinate: spaces inside must not split it (the engine reads a space as Enter)
            let relative = self.dyn_input && prompt.as_ref().is_some_and(|p| p.base.is_some());
            let c = de::coords_for_engine(t, relative);
            self.s.cmdline(&de::typed_point(&c, true))
        } else {
            // `12,5` is a point only where no number is asked for; elsewhere the comma is decimal
            let comma_point = prompt.as_ref().is_some_and(|p| p.accept.point && !p.accept.number);
            self.s.cmdline(&de::typed_point(t, comma_point))
        };
        if let Err(e) = r {
            self.s.echo(e.to_string());
        }
        self.hot_grips.clear();
    }
    /// Start an engine command (from the ribbon): a running one is cancelled first.
    pub fn start(&mut self, id: &str) {
        if self.s.running.is_some() {
            self.s.cancel();
        }
        self.hot_grips.clear();
        if let Err(e) = self.s.cmdline(id) {
            self.s.echo(e.to_string());
        }
        self.focus_cmd = true;
    }
    /// Run an engine command with parameters, reporting a failure on the command line.
    pub fn run(&mut self, id: &str, p: Value) -> Option<Value> {
        match self.s.execute(id, &p) {
            Ok(v) => Some(v),
            Err(e) => {
                self.s.echo(e.to_string());
                None
            }
        }
    }
    fn view(&self) -> crate::draft::engine::View {
        self.s.state().map(|st| st.view()).unwrap_or_default()
    }
    fn set_view(&mut self, center: Vec2, height: f64) {
        let a = self.s.active;
        if let Some(st) = self.s.docs.get_mut(a) {
            let v = st.view();
            st.set_view_quiet(crate::draft::engine::View { center, height: height.clamp(1e-6, 1e9), ..v });
        }
    }
}

/// Screen ↔ drawing transform of the drawing area (Y up).
#[derive(Clone, Copy)]
struct Xf {
    rect: Rect,
    center: Vec2,
    scale: f64,
    /// Working in model space through this sheet viewport: points are model points, shown where
    /// the viewport puts them on the sheet.
    vp: Option<VpMap>,
}

/// The model↔sheet mapping of a sheet viewport (a copyable extract of the engine's viewport).
#[derive(Clone, Copy)]
struct VpMap {
    center: Vec2,
    half: Vec2,
    view_center: Vec2,
    scale: f64,
    twist: f64,
}

impl VpMap {
    fn of(v: &crate::draft::doc::Viewport) -> VpMap {
        VpMap { center: v.center.xy(), half: Vec2::new(v.width / 2.0, v.height / 2.0), view_center: v.view_center, scale: v.scale(), twist: v.view_twist() }
    }
    fn model_to_paper(&self, m: Vec2) -> Vec2 {
        self.center + (m - self.view_center).rotate(self.twist) * self.scale
    }
    fn paper_to_model(&self, p: Vec2) -> Vec2 {
        self.view_center + ((p - self.center) / self.scale).rotate(-self.twist)
    }
    fn scale(&self) -> f64 {
        self.scale
    }
}

impl Xf {
    fn new(rect: Rect, center: Vec2, scale: f64) -> Xf {
        Xf { rect, center, scale, vp: None }
    }
    fn to_screen(self, p: Vec2) -> Pos2 {
        let p = self.vp.as_ref().map_or(p, |v| v.model_to_paper(p));
        let c = self.rect.center();
        pos2(c.x + ((p.x - self.center.x) * self.scale) as f32, c.y - ((p.y - self.center.y) * self.scale) as f32)
    }
    fn to_world(self, p: Pos2) -> Vec2 {
        let c = self.rect.center();
        let w = Vec2::new(self.center.x + f64::from(p.x - c.x) / self.scale, self.center.y - f64::from(p.y - c.y) / self.scale);
        self.vp.as_ref().map_or(w, |v| v.paper_to_model(w))
    }
    /// Screen pixels per drawing unit of the points this transform takes.
    fn px(&self) -> f64 {
        self.scale * self.vp.as_ref().map_or(1.0, |v| v.scale())
    }
    fn world_bounds(&self) -> crate::draft::geom::Bounds2 {
        let r = self.rect;
        crate::draft::geom::Bounds2::from_points([r.left_bottom(), r.right_top(), r.left_top(), r.right_bottom()].map(|c| self.to_world(c)))
    }
}

/// The wheel notches that zoom (a mouse wheel, without Shift) and the distance in points that
/// pans (a trackpad's two-finger scroll, or Shift + wheel) among this frame's events.
/// ⌘/Ctrl + scroll is left out: egui turns it into a zoom delta already.
fn wheel_and_pan(events: &[egui::Event]) -> (f64, egui::Vec2) {
    let mut notches = 0.0;
    let mut pan = egui::Vec2::ZERO;
    for e in events {
        if let egui::Event::MouseWheel { unit, delta, modifiers } = e {
            if modifiers.command || modifiers.ctrl {
                continue;
            }
            match unit {
                egui::MouseWheelUnit::Point => pan += *delta,
                egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                    let lines = if matches!(unit, egui::MouseWheelUnit::Page) { *delta * 3.0 } else { *delta };
                    if modifiers.shift {
                        // Shift + wheel pans sideways (macOS already swaps the wheel to x)
                        pan += egui::vec2(lines.x + lines.y, 0.0) * 40.0;
                    } else {
                        notches += f64::from(lines.y);
                    }
                }
            }
        }
    }
    (notches, pan)
}

fn c32(c: Rgb, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0, c.1, c.2, alpha)
}

/// Draw a display list: each primitive in its colour (black/white ones against `bg`), or all in
/// `over` (selection and rollover highlights). `only`: draw just these objects.
fn draw_list(p: &egui::Painter, xf: &Xf, list: &DisplayList, bg: Rgb, lwdisplay: bool, over: Option<(Color32, f32)>, only: Option<&[Handle]>) {
    let vis = xf.world_bounds();
    let mut shapes: Vec<Shape> = Vec::with_capacity(list.prims.len());
    let px = 1.0 / xf.scale;
    for prim in &list.prims {
        if let Some(o) = only {
            if !o.contains(&prim.handle) {
                continue;
            }
        }
        let col = match over {
            Some((c, _)) => c,
            None => c32(prim.display_rgb(bg), prim.alpha()),
        };
        let pts = list.points(prim);
        match prim.kind {
            Kind::Polyline => {
                let bb = crate::draft::geom::Bounds2::from_points(pts.iter().copied());
                if !bb.intersects(&vis) {
                    continue;
                }
                let w = match over {
                    Some((_, w)) => w,
                    None if lwdisplay && prim.lw > 0.0 => (prim.lw * 3.0).clamp(1.0, 8.0),
                    None => 1.0,
                };
                if bb.width() < px && bb.height() < px {
                    shapes.push(Shape::rect_filled(Rect::from_center_size(xf.to_screen(bb.center()), vec2(1.0, 1.0)), 0.0, col));
                    continue;
                }
                let screen: Vec<Pos2> = pts.iter().map(|q| xf.to_screen(*q)).collect();
                if screen.len() == 2 {
                    shapes.push(Shape::line_segment([screen[0], screen[1]], Stroke::new(w, col)));
                } else {
                    shapes.push(Shape::line(screen, Stroke::new(w, col)));
                }
            }
            Kind::Tris | Kind::Mask => {
                if over.is_some() {
                    continue;
                }
                let col = if prim.kind == Kind::Mask { c32(bg, 255) } else { col };
                let mut mesh = egui::Mesh::default();
                for tri in pts.chunks(3) {
                    if let [a, b, c] = tri {
                        let i = mesh.vertices.len() as u32;
                        for q in [a, b, c] {
                            mesh.colored_vertex(xf.to_screen(*q), col);
                        }
                        mesh.add_triangle(i, i + 1, i + 2);
                    }
                }
                if !mesh.vertices.is_empty() {
                    shapes.push(Shape::mesh(mesh));
                }
            }
            Kind::Point => {
                if let Some(q) = pts.first() {
                    if vis.contains(*q) {
                        shapes.push(Shape::rect_filled(Rect::from_center_size(xf.to_screen(*q), vec2(2.0, 2.0)), 0.0, col));
                    }
                }
            }
            Kind::Infinite { ray } => {
                if let (Some(b), Some(d)) = (pts.first(), pts.get(1)) {
                    let far = (vis.width() + vis.height()) * 2.0 + b.dist(vis.center());
                    let a = if ray { *b } else { *b - *d * far };
                    shapes.push(Shape::line_segment([xf.to_screen(a), xf.to_screen(*b + *d * far)], Stroke::new(1.0_f32, col)));
                }
            }
            Kind::Image { .. } => {}
        }
    }
    p.extend(shapes);
}

/// The German name of an object snap.
fn snap_name(name: &str) -> &str {
    match name {
        "Endpoint" => "Endpunkt",
        "Midpoint" => "Mittelpunkt",
        "Center" => "Zentrum",
        "Geometric Center" => "Geometrischer Mittelpunkt",
        "Node" => "Knoten",
        "Quadrant" => "Quadrant",
        "Intersection" => "Schnittpunkt",
        "Apparent Intersection" | "Apparent intersection" => "Angenommener Schnittpunkt",
        "Insertion" => "Einfügepunkt",
        "Perpendicular" => "Lot",
        "Tangent" => "Tangente",
        "Nearest" => "Nächster",
        "Extension" => "Verlängerung",
        "Parallel" => "Parallel",
        other => other,
    }
}

/// The marker of an object snap.
fn snap_marker(p: &egui::Painter, c: Pos2, mode: u32) {
    use snap::mode as m;
    let st = Stroke::new(2.0_f32, SNAPC);
    let s = 6.0;
    match mode {
        m::END => {
            p.rect_stroke(Rect::from_center_size(c, vec2(2.0 * s, 2.0 * s)), 0.0, st, egui::StrokeKind::Middle);
        }
        m::MID => {
            p.add(Shape::closed_line(vec![c + vec2(0.0, -s), c + vec2(s, s * 0.8), c + vec2(-s, s * 0.8)], st));
        }
        m::CEN | m::GCEN => {
            p.circle_stroke(c, s, st);
        }
        m::QUA => {
            p.add(Shape::closed_line(vec![c + vec2(0.0, -s), c + vec2(s, 0.0), c + vec2(0.0, s), c + vec2(-s, 0.0)], st));
        }
        m::INT | m::APP => {
            p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], st);
            p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st);
        }
        m::NOD => {
            p.circle_stroke(c, s, st);
            p.line_segment([c + vec2(-s * 0.7, -s * 0.7), c + vec2(s * 0.7, s * 0.7)], st);
            p.line_segment([c + vec2(-s * 0.7, s * 0.7), c + vec2(s * 0.7, -s * 0.7)], st);
        }
        m::PER => {
            p.add(Shape::line(vec![c + vec2(-s, -s), c + vec2(-s, s), c + vec2(s, s)], st));
            p.add(Shape::line(vec![c + vec2(-s, 0.0), c + vec2(0.0, 0.0), c + vec2(0.0, s)], st));
        }
        m::TAN => {
            p.circle_stroke(c + vec2(0.0, 2.0), s * 0.8, st);
            p.line_segment([c + vec2(-s, -s * 0.6), c + vec2(s, -s * 0.6)], st);
        }
        m::NEA => {
            p.add(Shape::closed_line(vec![c + vec2(-s, -s), c + vec2(s, -s), c + vec2(-s, s), c + vec2(s, s)], st));
        }
        _ => {
            p.rect_stroke(Rect::from_center_size(c, vec2(2.0 * s, 2.0 * s)), 2.0, st, egui::StrokeKind::Middle);
        }
    }
}

fn tooltip(p: &egui::Painter, at: Pos2, text: &str) {
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(12.0), Color32::BLACK);
    p.rect_filled(Rect::from_min_size(at, g.size() + vec2(8.0, 4.0)), 2.0, Color32::from_rgb(255, 250, 220));
    p.galley(at + vec2(4.0, 2.0), g, Color32::BLACK);
}

/// Ribbon icon of an engine command.
pub(super) fn cmd_icon(id: &str) -> Icon {
    match id {
        "line" => Icon::SkLine,
        "pline" => Icon::SkLineTangent,
        "circle" => Icon::SkCircle,
        "arc" => Icon::SkArc3,
        "rectang" => Icon::SkRect,
        "polygon" => Icon::SkCenterRect,
        "ellipse" => Icon::SkEllipse,
        "spline" => Icon::SkSpline,
        "point" => Icon::SkPoint,
        "xline" => Icon::SkCenterline,
        "text" | "mtext" => Icon::SkText,
        "erase" => Icon::Delete,
        "move" | "stretch" => Icon::FlexMove,
        "copy" => Icon::Copy,
        "rotate" => Icon::PrRotate,
        "scale" => Icon::PrScale,
        "mirror" => Icon::SkMirror,
        "offset" => Icon::SkOffset,
        "trim" => Icon::SkDeleteSeg,
        "extend" => Icon::Extend,
        "fillet" => Icon::SkFillet,
        "chamfer" => Icon::SkChamfer,
        "arrayrect" => Icon::Pattern,
        "arraypolar" => Icon::PatternCurve,
        "explode" => Icon::Explode,
        "join" => Icon::Merge,
        "break" => Icon::SkDivide,
        "dimlinear" => Icon::DwgDim,
        "dimaligned" => Icon::RefDim,
        "dimradius" => Icon::SkDimension,
        "dimdiameter" => Icon::MeasDiameter,
        "dimangular" => Icon::MeasAngle,
        "mleader" => Icon::Note,
        "hatch" => Icon::Hatch,
        "block" => Icon::UdfLib,
        "insert" => Icon::InsertHere,
        "dist" => Icon::MeasDistance,
        "area" => Icon::MeasArea,
        "box" | "wedge" | "pyramid" => Icon::Body,
        "cylinder" | "cone" | "sphere" | "torus" => Icon::RotBlend,
        "extrude" => Icon::Extrude,
        "presspull" => Icon::FlexMove,
        "revolve" => Icon::Revolve,
        "sweep" => Icon::Sweep,
        "loft" => Icon::Blend,
        "union" => Icon::Merge,
        "subtract" => Icon::RemoveMaterial,
        "intersect" => Icon::Intersect,
        "interfere" => Icon::Interference,
        "filletedge" => Icon::Round,
        "chamferedge" => Icon::Chamfer,
        "slice" => Icon::Cut,
        "section" => Icon::Section,
        "convtosolid" => Icon::Solidify,
        "3dmove" => Icon::FlexMove,
        "3drotate" | "rotate3d" => Icon::PrRotate,
        "3dscale" => Icon::PrScale,
        "mirror3d" => Icon::Mirror,
        "3darray" => Icon::Pattern,
        "flatshot" => Icon::GeneralView,
        "xedges" => Icon::SelEdge,
        "massprop" => Icon::MassProps,
        "stlout" => Icon::Export,
        _ => cmd_icon_family(id),
    }
}

/// Icons of the commands not named above, by family.
fn cmd_icon_family(id: &str) -> Icon {
    let base = id.trim_start_matches('-');
    let head = base.split('.').next().unwrap_or(base);
    match head {
        "circle" => return if base == "circle.3p" || base == "circle.ttt" { Icon::SkCircle3 } else { Icon::SkCircle },
        "arc" => return if base.starts_with("arc.c") { Icon::SkArcCenter } else { Icon::SkArc3 },
        "ellipse" => return Icon::SkEllipse,
        "spline" | "splinedit" => return Icon::SkSpline,
        "point" | "divide" | "measure" | "id" => return Icon::SkPoint,
        "zoom" => {
            return match base {
                "zoom.in" => Icon::ZoomIn,
                "zoom.out" => Icon::ZoomOut,
                "zoom.window" | "zoom.object" => Icon::ZoomSel,
                _ => Icon::Refit,
            }
        }
        "pan" => return Icon::Pan,
        "ucs" => return Icon::Csys,
        "vports" | "mview" | "vpclip" | "viewport" => return Icon::GeneralView,
        "layout" => return Icon::NewSheet,
        "regen" | "regenall" | "redraw" => return Icon::Repaint,
        "draworder" | "texttofront" | "hatchtoback" => return Icon::Columns,
        "attdisp" | "annovisible" | "constraintbar" | "dcdisplay" => return Icon::Show,
        "document" => return Icon::Windows,
        "revcloud" => return Icon::Note,
        "mleaderedit" | "mleaderalign" | "mleadercollect" | "leader" | "qleader" => return Icon::Note,
        "dimtedit" | "dimedit" | "dimstyle" => return Icon::EditDims,
        "array" | "arrayrect" | "arraypath" | "arrayedit" => return Icon::Pattern,
        "lay" => return Icon::Layers,
        "layer" | "layerstate" => return Icon::Layers,
        "copyclip" | "copybase" | "ncopy" => return Icon::Copy,
        "cutclip" | "cutbase" => return Icon::Cut,
        "pasteclip" | "pasteblock" | "pasteorig" => return Icon::Paste,
        _ => {}
    }
    if head.starts_with("lay") {
        return Icon::Layers;
    }
    if head.starts_with("dim") || head == "qdim" {
        return Icon::DwgDim;
    }
    if head.starts_with("gc") {
        return Icon::ConCoinc;
    }
    if head.starts_with("dc") {
        return Icon::SkDimension;
    }
    match head {
        "dim" => Icon::DwgDim,
        "rectang" => Icon::SkRect,
        "pline" | "pedit" | "3dpoly" => Icon::SkLineTangent,
        "mline" | "mledit" | "mlstyle" => Icon::SkOffset,
        "ray" | "xline" | "centerline" => Icon::SkCenterline,
        "centermark" => Icon::SkCircleConc,
        "helix" => Icon::HelicalSweep,
        "donut" => Icon::SkCircleConc,
        "solid" | "wipeout" | "region" | "boundary" => Icon::ShadeLoops,
        "gradient" | "hatchedit" | "hatch" => Icon::Hatch,
        "breakline" | "breakatpoint" => Icon::SkDivide,
        "lengthen" => Icon::Extend,
        "blend" => Icon::Blend,
        "align" | "mocoro" | "chspace" => Icon::FlexMove,
        "flatten" => Icon::AnnotFlat,
        "union" => Icon::Merge,
        "subtract" => Icon::RemoveMaterial,
        "intersect" => Icon::Intersect,
        "overkill" | "purge" | "audit" | "recover" | "drawingrecovery" => Icon::Cleanup,
        "erase" => Icon::Delete,
        "text" | "mtext" | "textedit" | "txt2mtxt" | "style" | "find" => Icon::SkText,
        "table" | "tablestyle" | "datalink" | "datalinkupdate" | "dataextraction" | "eattext" | "count" | "counttable" => Icon::Bom,
        "tolerance" => Icon::GeomTol,
        "block" | "bedit" | "base" | "wblock" | "blockreplace" | "blocks" => Icon::UdfLib,
        "insert" | "minsert" => Icon::InsertHere,
        "attdef" | "attedit" | "battman" | "attsync" | "burst" => Icon::Note,
        "xattach" | "xref" | "xbind" | "xopen" | "refedit" | "refset" | "refclose" | "xclip" => Icon::References,
        "imageattach" | "image" | "attach" => Icon::ImageEditor,
        "import" | "pdfimport" => Icon::GetData,
        "export" | "publish" => Icon::Export,
        "exportpdf" | "pdfbook" | "plot" | "preview" | "pagesetup" => Icon::Pdf,
        "plottermanager" | "stylesmanager" | "plotstyle" => Icon::Settings,
        "group" | "ungroup" | "groupedit" => Icon::CreateComp,
        "selectall" | "qselect" | "select" | "selectsimilar" => Icon::SelAll,
        "isolateobjects" | "hideobjects" => Icon::HideOthers,
        "unisolateobjects" => Icon::ShowAll,
        "radius" => Icon::MeasDiameter,
        "angle" => Icon::MeasAngle,
        "volume" | "massprop" => Icon::MassProps,
        "cal" | "quickcalc" => Icon::Relations,
        "list" | "status" | "time" => Icon::ModelInfo,
        "properties" | "matchprop" | "chprop" | "change" => Icon::EditDef,
        "color" => Icon::Appearance,
        "linetype" | "ltscale" => Icon::SkConstruction,
        "lweight" | "thickness" => Icon::Thickness,
        "units" | "limits" | "dsettings" | "options" | "setvar" | "ddptype" | "constraintsettings" | "aliasedit" => Icon::Options,
        "rename" => Icon::EditDef,
        "objectscale" | "aiobjectscaleadd" | "aiobjectscaleremove" | "annoreset" | "scalelistedit" => Icon::PrScale,
        "compare" => Icon::Deviation,
        "appload" | "script" | "lisp" => Icon::Trail,
        "extrim" => Icon::SkDeleteSeg,
        "parameters" => Icon::Parameters,
        "view" => Icon::SavedViews,
        "new" => Icon::New,
        "open" => Icon::Open,
        "qsave" => Icon::Save,
        "saveas" => Icon::SaveAs,
        "u" | "undo" => Icon::Undo,
        "redo" | "mredo" => Icon::Redo,
        _ => Icon::Refit,
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(13.5), TEXT);
    ui.painter().line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())], Stroke::new(1.0_f32, BORDER));
    ui.add_space(4.0);
}

/// The colours the layer and object colour lists offer: (German name, colour index).
const COLORS: &[(&str, u8)] = &[("Rot", 1), ("Gelb", 2), ("Grün", 3), ("Cyan", 4), ("Blau", 5), ("Magenta", 6), ("Schwarz/Weiß", 7), ("Grau", 8), ("Hellgrau", 9)];
const WEIGHTS: [f64; 9] = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];

/// German labels of the Properties rows the engine describes.
fn prop_label(en: &str) -> &str {
    match en {
        "General" => "Allgemein",
        "Geometry" => "Geometrie",
        "Misc" => "Sonstiges",
        "Color" => "Farbe",
        "Linetype" => "Linientyp",
        "Linetype scale" => "Linientypfaktor",
        "Lineweight" => "Linienstärke",
        "Transparency" => "Transparenz",
        "Thickness" => "Objekthöhe",
        "Center X" => "Mittelpunkt X",
        "Center Y" => "Mittelpunkt Y",
        "Center Z" => "Mittelpunkt Z",
        "Diameter" => "Durchmesser",
        "Circumference" => "Umfang",
        "Area" => "Fläche",
        "Length" => "Länge",
        "Angle" => "Winkel",
        "End X" => "Ende X",
        "End Y" => "Ende Y",
        "Start angle" => "Startwinkel",
        "End angle" => "Endwinkel",
        "Total angle" => "Gesamtwinkel",
        "Arc length" => "Bogenlänge",
        "Closed" => "Geschlossen",
        "Elevation" => "Erhebung",
        "Global width" => "Globale Breite",
        "Contents" => "Inhalt",
        "Height" => "Höhe",
        "Text height" => "Texthöhe",
        "Rotation" => "Drehung",
        "Width factor" => "Breitenfaktor",
        "Obliquing" => "Neigung",
        "Justification" | "Justify" => "Ausrichtung",
        "Text style" | "Style" => "Textstil",
        "Measurement" => "Messwert",
        "Text override" => "Text ersetzen",
        "Dim style" => "Bemaßungsstil",
        "Dim prefix" => "Präfix",
        "Dim suffix" => "Suffix",
        "Pattern" | "Pattern name" => "Muster",
        "Scale" => "Maßstab",
        "Spacing" => "Abstand",
        "Associative" => "Assoziativ",
        "Annotative" => "Beschriftungsabhängig",
        "Major radius" => "Hauptradius",
        "Minor radius" => "Nebenradius",
        "Radius ratio" => "Achsverhältnis",
        "Vertex X" => "Scheitelpunkt X",
        "Vertex Y" => "Scheitelpunkt Y",
        other => other,
    }
}

/// German names of the engine's object types.
fn type_label(en: &str) -> &str {
    match en {
        "Line" => "Linie",
        "Polyline" => "Polylinie",
        "Circle" => "Kreis",
        "Arc" => "Bogen",
        "Point" => "Punkt",
        "MText" | "Mtext" => "Absatztext",
        "Hatch" => "Schraffur",
        "Rotated Dimension" | "Linear Dimension" | "Dimension" => "Bemaßung",
        "Aligned Dimension" => "Ausgerichtete Bemaßung",
        "Radial Dimension" => "Radiusbemaßung",
        "Diametric Dimension" => "Durchmesserbemaßung",
        "Angular Dimension" => "Winkelbemaßung",
        "Block Reference" => "Blockreferenz",
        "Xline" => "Konstruktionslinie",
        "Ray" => "Strahl",
        "Multileader" => "Hinweislinie",
        other => other,
    }
}

impl App {
    // ------------------------------------------------------------------ opening and closing

    pub fn d2_open(&mut self) {
        if !self.enter_tool(Tab::Draft2d) {
            return;
        }
        self.d2.open = true;
        self.d2.focus_cmd = true;
        if self.d2.s.log.is_empty() {
            self.d2.s.echo("2D-Konstruktion bereit. Befehl eingeben (z. B. LINIE, KREIS, STUTZEN oder L, C, TR) oder im Menüband wählen.");
        }
    }

    /// A new, empty 2D-Konstruktion.
    pub fn d2_new(&mut self, name: &str) {
        // (a drawing stays loaded behind another tab, so it counts there too)
        let name = name.to_string();
        self.d2_discard_then(move |app| {
            app.new_dialog = None;
            app.leave_home();
            draft::new_drawing(&mut app.d2.s, &name);
            app.d2_source = None;
            app.d2.reset();
            app.d2.path = None;
            app.d2_open();
            app.say(format!("Neue 2D-Konstruktion {} erzeugt.", name), MsgKind::Info);
        });
    }

    pub fn d2_close(&mut self) {
        self.d2_discard_then(|app| {
            app.d2.open = false;
            app.d2.ribbon_guard = (0, None);
            app.d2.s.cancel();
            app.d2.hot_grips.clear();
            app.tab = app.tool_back_tab(Tab::Apps);
            app.leave_tools();
        });
    }

    /// `then` when the changes of the 2D-Konstruktion are saved or may go.
    pub(super) fn d2_discard_then(&mut self, then: impl FnOnce(&mut App) + 'static) {
        if !draft::dirty(&self.d2.s) || std::env::var_os("FREO_DEMO").is_some() || cfg!(test) {
            return then(self);
        }
        self.ask_save(&draft::title(&self.d2.s), |app, a| match a {
            SaveAnswer::Save => {
                app.d2_save(false);
                // (without a file yet, saving asks for one first: stay here)
                if !draft::dirty(&app.d2.s) {
                    then(app);
                }
            }
            SaveAnswer::Discard => then(app),
            SaveAnswer::Cancel => {}
        });
    }

    pub fn d2_tick(&mut self) {
        if self.tab != Tab::Draft2d {
            // another tab was chosen: the drawing stays loaded but its ribbon goes away
            self.leave_tools();
        }
    }

    // ------------------------------------------------------------------ files

    /// Open a DXF (or SVG) file in the 2D-Konstruktion.
    pub fn d2_load(&mut self, p: &Path) {
        match draft::open_file(&mut self.d2.s, p) {
            Ok(()) => {
                self.leave_home();
                self.d2.reset();
                self.d2_source = Some(p.to_path_buf());
                self.d2.path = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")).then(|| p.to_path_buf());
                self.d2_open();
                let n = self.d2.s.doc().map(|d| d.model.len()).unwrap_or(0);
                let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.d2.s.echo(format!("{name} geöffnet: {n} Objekt(e)."));
                self.say(format!("{} in der 2D-Konstruktion geöffnet.", p.display()), MsgKind::Success);
            }
            Err(e) => self.say(format!("Datei konnte nicht geöffnet werden: {}", e), MsgKind::Error),
        }
    }

    pub fn d2_open_dialog(&mut self) {
        let dir = self.work_dir.clone();
        self.pick(super::creo::PickMode::Open, "In 2D-Konstruktion öffnen", "DXF / SVG (.dxf, .svg)", draft::OPEN_EXT, Some(dir), "", |app, p| app.open_file(p));
    }

    pub fn d2_save(&mut self, save_as: bool) {
        if let (Some(p), false) = (self.d2.path.clone(), save_as) {
            self.d2_save_to(&p);
            return;
        }
        let (dir, name) = (self.work_dir.clone(), format!("{}.{}", draft::title(&self.d2.s).to_lowercase(), draft::SAVE_EXT));
        self.pick(super::creo::PickMode::Save, "2D-Konstruktion speichern", "DXF (.dxf)", &[draft::SAVE_EXT], Some(dir), &name, |app, p| app.d2_save_to(&p));
    }

    pub fn d2_save_to(&mut self, p: &Path) {
        match draft::save_file(&mut self.d2.s, p) {
            Ok(()) => {
                self.d2.path = Some(p.to_path_buf());
                self.d2.s.echo(format!("Gespeichert: {}", p.display()));
                self.say(format!("2D-Konstruktion gespeichert: {}", p.display()), MsgKind::Success);
            }
            Err(e) => self.say(format!("Speichern fehlgeschlagen: {}", e), MsgKind::Error),
        }
    }

    /// The plot of the drawing as the Plotten dialog is set up.
    pub fn d2_plot_bytes(&self, d: &PlotDlg, output: &str) -> Result<Vec<u8>, String> {
        if let Space::Paper(n) = self.d2.s.layout_space() {
            return draft::plot_layout(&self.d2.s, output, &n, d.lineweights);
        }
        let paper = draft::PAPERS[d.paper.min(draft::PAPERS.len() - 1)].1;
        draft::plot(&self.d2.s, output, paper, !d.portrait, draft::SCALES[d.scale.min(draft::SCALES.len() - 1)].1, d.lineweights)
    }

    fn d2_plot_save(&mut self, output: &str) {
        let Some(d) = self.d2.plot.clone() else { return };
        let (dir, name, out) = (self.work_dir.clone(), format!("{}.{}", draft::title(&self.d2.s).to_lowercase(), output), output.to_string());
        self.pick(super::creo::PickMode::Save, "Plotten", &format!("{} (.{})", output.to_uppercase(), output), &[output], Some(dir), &name, move |app, p| app.d2_plot_write(&d, &out, p));
    }

    fn d2_plot_write(&mut self, d: &PlotDlg, output: &str, p: std::path::PathBuf) {
        match self.d2_plot_bytes(&d, output).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) {
            Ok(()) => {
                self.say(format!("Geplottet: {}", p.display()), MsgKind::Success);
                self.d2.plot = None;
            }
            Err(e) => self.say(format!("Plotten fehlgeschlagen: {}", e), MsgKind::Error),
        }
    }

    // ------------------------------------------------------------------ ribbon

    pub fn d2_ribbon(&mut self, ui: &mut egui::Ui) {
        // the click that opened this ribbon must not land on the button now in its place
        let now = std::time::Instant::now();
        if self.d2.ribbon_guard.0 != 1 {
            self.d2.ribbon_guard = (1, Some(now));
        }
        let fresh = self.d2.ribbon_guard.1.is_some_and(|t| now.duration_since(t).as_secs_f32() < 0.4);
        if fresh {
            ui.ctx().request_repaint();
        }
        ui.push_id("d2_ribbon", |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // more groups than the window is wide: the ribbon scrolls sideways (mouse wheel)
            egui::ScrollArea::horizontal().id_salt(("d2_ribbon_scroll", self.d2.page as u8)).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    self.d2_ribbon_body(ui);
                    if fresh {
                        super::ribbon::shield(ui);
                    }
                });
            });
        });
    }

    fn d2_ribbon_body(&mut self, ui: &mut egui::Ui) {
        match self.d2.page {
            D2Page::Param => return self.d2_ribbon_param(ui),
            D2Page::Blatt => return self.d2_ribbon_sheet(ui),
            D2Page::Start => {}
            D2Page::Model3d => {
                self.d2_view3d_group(ui);
                self.d2_catalog_groups(ui, catalog::groups(D2Page::Model3d));
                self.d2_all_commands_group(ui);
                return self.d2_close_group(ui);
            }
            page => {
                self.d2_catalog_groups(ui, catalog::groups(page));
                self.d2_all_commands_group(ui);
                return self.d2_close_group(ui);
            }
        }
        let (_, t) = group_drop(ui, "Datei", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::New, "Neu", true, false).on_hover_text("Neue, leere 2D-Konstruktion").clicked() {
                    let n = format!("KONSTR{:04}", (draft::title(&self.d2.s).trim_start_matches("KONSTR").parse::<u32>().unwrap_or(0) + 1).min(9999));
                    self.d2_new(&n);
                }
                if small(ui, Icon::Open, "Öffnen", true, false).on_hover_text("DXF- oder SVG-Datei öffnen").clicked() {
                    self.d2_open_dialog();
                }
                if small(ui, Icon::Save, "Speichern", true, false).on_hover_text("Als DXF speichern (⌘S)").clicked() {
                    self.d2_save(false);
                }
            });
        });
        let mut save_as = false;
        group_menu(ui, "d2_file", &t, |ui| {
            save_as = menu_item(ui, Icon::SaveAs, "Speichern unter …", true);
        });
        if save_as {
            self.d2_save(true);
        }
        // Rarely used commands sit in each group's ▾ overflow menu, as in Creo, so the ribbon fits.
        self.d2_catalog_groups(ui, catalog::START);
        let (_, t) = group_drop(ui, "Layer", |ui| {
            if large(ui, Icon::Layers, "Layer-\nManager", true, self.d2.layers_open)
                .on_hover_text("Layer anlegen, ein-/ausschalten, frieren, sperren; Farbe, Linientyp und Linienstärke")
                .clicked()
            {
                self.d2.layers_open = !self.d2.layers_open;
            }
            ui.vertical(|ui| {
                ui.add_space(8.0);
                let (names, cur) = self.d2_layer_names();
                let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
                let mut i = names.iter().position(|n| *n == cur).unwrap_or(0);
                lbl_dim(ui, "Aktueller Layer");
                if combo(ui, "d2_cur_layer", 120.0, &mut i, &refs, true, None) {
                    let n = names[i].clone();
                    self.d2.run("layer.current", json!({ "name": n }));
                }
            });
        });
        let mut start = None;
        group_menu(ui, "d2_layer_tools", &t, |ui| {
            for (id, label) in catalog::LAYER_TOOLS {
                if menu_item(ui, cmd_icon(id), label, true) {
                    start = Some(*id);
                }
            }
        });
        if let Some(id) = start {
            self.d2_invoke(id);
        }
        let (_, t) = group_drop(ui, "Fang", |ui| {
            let st = self.d2.s.settings.clone();
            let os_on = st.osmode & snap::mode::OFF == 0 && st.osmode != 0;
            stack(ui, |ui| {
                if small(ui, Icon::Vertex, "Objektfang", true, os_on).on_hover_text("Objektfang ein/aus (F3): Endpunkt, Mittelpunkt, Zentrum …").clicked() {
                    self.d2_toggle(3);
                }
                if small(ui, Icon::ConH, "Ortho", true, st.orthomode).on_hover_text("Nur waagerecht und senkrecht (F8)").clicked() {
                    self.d2_toggle(8);
                }
                if small(ui, Icon::MeasAngle, "Polar", true, st.polarmode).on_hover_text("Polare Spur (F10)").clicked() {
                    self.d2_toggle(10);
                }
            });
            stack(ui, |ui| {
                if small(ui, Icon::Grid, "Raster", true, st.gridmode).on_hover_text("Raster anzeigen (F7)").clicked() {
                    self.d2_toggle(7);
                }
                if small(ui, Icon::Grid, "Rasterfang", true, st.snapmode).on_hover_text("Auf das Raster fangen (F9)").clicked() {
                    self.d2_toggle(9);
                }
                if small(ui, Icon::BgWhite, "Papier", true, self.d2.paper).on_hover_text("Weißer Zeichenhintergrund statt des Grafikhintergrunds").clicked() {
                    self.d2.paper = !self.d2.paper;
                }
            });
        });
        let st = self.d2.s.settings.clone();
        let (mut fit, mut lw) = (false, false);
        group_menu(ui, "d2_snap", &t, |ui| {
            fit = menu_item(ui, Icon::Refit, "Zoom Grenzen", true);
            lw = menu_item(ui, Icon::Thickness, if st.lwdisplay { "Linienstärken ausblenden" } else { "Linienstärken anzeigen" }, true);
        });
        if fit {
            let _ = self.d2.s.zoom_extents();
        }
        if lw {
            self.d2.s.settings.lwdisplay = !self.d2.s.settings.lwdisplay;
        }
        self.d2_all_commands_group(ui);
        group(ui, "Schließen", |ui| {
            if large(ui, Icon::Close, "Schließen", true, false).on_hover_text("Zurück zu Anwendungen").clicked() {
                self.d2_close();
            }
        });
    }

    /// Toggle a drafting aid by its function key: 3 object snap, 7 grid, 8 ortho, 9 grid snap,
    /// 10 polar tracking.
    pub fn d2_toggle(&mut self, key: u8) {
        use snap::mode;
        if key == 12 {
            self.d2.dyn_input = !self.d2.dyn_input;
            return;
        }
        let s = &mut self.d2.s.settings;
        match key {
            3 => {
                if s.osmode == 0 {
                    s.osmode = mode::END | mode::MID | mode::CEN | mode::INT | mode::NOD | mode::QUA;
                } else {
                    s.osmode ^= mode::OFF;
                }
            }
            7 => s.gridmode = !s.gridmode,
            8 => {
                s.orthomode = !s.orthomode;
                if s.orthomode {
                    s.polarmode = false;
                }
            }
            9 => s.snapmode = !s.snapmode,
            _ => {
                s.polarmode = !s.polarmode;
                if s.polarmode {
                    s.orthomode = false;
                }
            }
        }
    }

    /// The drawing's layer names and the current one.
    fn d2_layer_names(&self) -> (Vec<String>, String) {
        match self.d2.s.doc() {
            Ok(d) => (d.layers.iter().map(|l| l.name.clone()).collect(), d.header.str("CLAYER", "0").to_string()),
            Err(_) => (vec!["0".into()], "0".into()),
        }
    }

    // ------------------------------------------------------------------ navigator panel

    pub fn d2_panel(&mut self, ui: &mut egui::Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().rect_filled(r.expand2(vec2(4.0, 0.0)), 0.0, TITLE_BG);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(20.0, 20.0)), Icon::Fab2d, true);
        ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, format!("{} – 2D-Konstruktion", self.d2.title()), FontId::proportional(14.0), TEXT);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
            if self.d2.symbols_open || self.d2.placing.is_some() {
                section(ui, "Symbolbibliothek");
                self.d2_symbols(ui);
            }
            self.d2_layer_list(ui);
            self.d2_properties(ui);
            ui.add_space(14.0);
            lbl_dim(ui, "Zeichen-Engine: CADCraft (MIT/Apache-2.0)");
        });
    }

    fn d2_layer_list(&mut self, ui: &mut egui::Ui) {
        section(ui, "Layer");
        let Ok(d) = self.d2.s.doc() else { return };
        let cur = d.header.str("CLAYER", "0").to_string();
        let bg = Rgb(255, 255, 255);
        let rows: Vec<(String, Color32, bool, bool, bool, usize)> = d
            .layers
            .iter()
            .map(|l| {
                let c = crate::draft::color::display_rgb(l.color.resolve(l.color, l.color), l.color == crate::draft::color::Color::Index(7), bg);
                let n = d.model.iter().filter(|e| e.common.layer == l.name).count();
                (l.name.clone(), c32(c, 255), l.on && !l.frozen, l.locked, l.on, n)
            })
            .collect();
        let mut set_cur = None;
        let mut toggle: Option<(String, &str, bool)> = None;
        for (name, col, visible, locked, on, n) in &rows {
            let is_cur = *name == cur;
            // one row of the panel's width: name and count on the left, on/off and lock on the right
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            let r = Rect::from_min_max(row.min, pos2(row.right() - 52.0, row.bottom()));
            let resp = ui.interact(r, ui.id().with(("d2_layer", name)), Sense::click());
            if is_cur {
                ui.painter().rect_filled(r, 2.0, SEL_BG);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 2.0, HOVER_BG);
            }
            let sw = Rect::from_min_size(pos2(r.left() + 6.0, r.center().y - 6.0), vec2(12.0, 12.0));
            ui.painter().rect_filled(sw, 2.0, *col);
            ui.painter().rect_stroke(sw, 2.0, Stroke::new(1.0_f32, Color32::from_gray(150)), egui::StrokeKind::Inside);
            let tc = if *visible { TEXT } else { DIM_TEXT };
            ui.painter().text(pos2(r.left() + 26.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(13.0), tc);
            ui.painter().text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, format!("{}{}", n, if is_cur { "  ✓" } else { "" }), FontId::proportional(12.0), DIM_TEXT);
            if resp.on_hover_text("Klicken: aktueller Layer für neue Objekte").clicked() {
                set_cur = Some(name.clone());
            }
            let icon_btn = |ui: &mut egui::Ui, x: f32, key: &str, glyph: &str, tip: &str| {
                let b = Rect::from_center_size(pos2(x, row.center().y), vec2(24.0, 22.0));
                let resp = ui.interact(b, ui.id().with(("d2_layer_btn", name, key)), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(b, 2.0, HOVER_BG);
                }
                ui.painter().text(b.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(13.0), TEXT);
                resp.on_hover_text(tip).clicked()
            };
            if icon_btn(ui, row.right() - 39.0, "on", if *on { "👁" } else { "–" }, "Ein/Aus") {
                toggle = Some((name.clone(), "on", !*on));
            }
            if icon_btn(ui, row.right() - 13.0, "lock", if *locked { "🔒" } else { "🔓" }, "Sperren: Objekte sichtbar, aber nicht wählbar") {
                toggle = Some((name.clone(), "locked", !*locked));
            }
        }
        if let Some(n) = set_cur {
            self.d2.run("layer.current", json!({ "name": n }));
        }
        if let Some((n, key, v)) = toggle {
            let mut p = json!({ "name": n });
            p[key] = json!(v);
            self.d2.run("layer.set", p);
        }
        ui.add_space(4.0);
        if btn(ui, "Layer-Manager …", 140.0, 0) {
            self.d2.layers_open = true;
        }
    }

    fn d2_properties(&mut self, ui: &mut egui::Ui) {
        section(ui, "Eigenschaften");
        let sel = self.d2.s.selection();
        let Ok(d) = self.d2.s.doc() else { return };
        if sel.is_empty() {
            self.d2.prop_text = None;
            let ext = d.extents(&Space::Model);
            lbl_dim(ui, &format!("{} Objekt(e), {} Layer", d.model.len(), d.layers.len()));
            if !ext.is_empty() {
                lbl_dim(ui, &format!("Ausdehnung {} × {}", de::num(ext.width(), 2), de::num(ext.height(), 2)));
            }
            ui.add_space(4.0);
            lbl_dim(ui, "Objekte anklicken oder mit einem Fenster wählen,");
            lbl_dim(ui, "um Layer, Farbe und Maße zu ändern.");
            return;
        }
        let desc = crate::draft::engine::properties::describe(d, &sel, None);
        let types: Vec<String> = desc.types.iter().map(|t| format!("{} × {}", t.count, type_label(t.name))).collect();
        lbl(ui, &types.join(", "));
        let layers: Vec<String> = d.layers.iter().map(|l| l.name.clone()).collect();
        let linetypes: Vec<String> = d.linetypes.iter().map(|l| l.name.clone()).collect();
        let mut set: Option<(String, Value)> = None;
        for g in &desc.groups {
            if g.rows.is_empty() || g.name == "Misc" {
                continue;
            }
            ui.add_space(4.0);
            dlgkit::lbl_bold(ui, prop_label(g.name));
            egui::Grid::new(("d2_props", g.name)).num_columns(2).spacing([8.0, 3.0]).show(ui, |ui| {
                use crate::draft::engine::properties::Kind as K;
                for row in &g.rows {
                    lbl(ui, prop_label(row.label));
                    let key = row.key.to_string();
                    let editable = row.editable;
                    match row.kind {
                        K::Layer if editable => {
                            let refs: Vec<&str> = layers.iter().map(|s| s.as_str()).collect();
                            let mut i = layers.iter().position(|n| Some(n.as_str()) == row.value.as_str()).unwrap_or(0);
                            if ui.horizontal(|ui| combo(ui, &format!("d2_p_{key}"), 150.0, &mut i, &refs, true, None)).inner {
                                set = Some((key, json!(layers[i])));
                            }
                        }
                        K::Color if editable => {
                            let mut items = vec!["VonLayer", "VonBlock"];
                            items.extend(COLORS.iter().map(|c| c.0));
                            let mut i = match row.value.as_str() {
                                Some(s) if s.eq_ignore_ascii_case("ByLayer") => 0,
                                Some(s) if s.eq_ignore_ascii_case("ByBlock") => 1,
                                _ => COLORS.iter().position(|c| row.value.as_i64() == Some(i64::from(c.1)) || row.display == c.1.to_string()).map_or(0, |i| i + 2),
                            };
                            if ui.horizontal(|ui| combo(ui, &format!("d2_p_{key}"), 150.0, &mut i, &items, true, None)).inner {
                                let v = match i {
                                    0 => json!("ByLayer"),
                                    1 => json!("ByBlock"),
                                    _ => json!(COLORS[i - 2].1),
                                };
                                set = Some((key, v));
                            }
                        }
                        K::Linetype if editable => {
                            let mut items = vec!["ByLayer".to_string(), "ByBlock".to_string()];
                            items.extend(linetypes.iter().filter(|n| !n.eq_ignore_ascii_case("ByLayer") && !n.eq_ignore_ascii_case("ByBlock")).cloned());
                            let refs: Vec<&str> = items
                                .iter()
                                .map(|s| {
                                    if s == "ByLayer" {
                                        "VonLayer"
                                    } else if s == "ByBlock" {
                                        "VonBlock"
                                    } else {
                                        s.as_str()
                                    }
                                })
                                .collect();
                            let mut i = items.iter().position(|n| row.value.as_str().is_some_and(|v| v.eq_ignore_ascii_case(n))).unwrap_or(0);
                            if ui.horizontal(|ui| combo(ui, &format!("d2_p_{key}"), 150.0, &mut i, &refs, true, None)).inner {
                                set = Some((key, json!(items[i])));
                            }
                        }
                        K::Distance | K::Number | K::Angle | K::Direction | K::Text if editable => {
                            let shown = if matches!(row.kind, K::Text) { row.display.clone() } else { row.display.replace('.', ",") };
                            let mut text = match &self.d2.prop_text {
                                Some((k, t)) if *k == key => t.clone(),
                                _ => shown.clone(),
                            };
                            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(150.0));
                            if r.changed() {
                                self.d2.prop_text = Some((key.clone(), text.clone()));
                            }
                            if r.lost_focus() {
                                if let Some((k, t)) = self.d2.prop_text.take() {
                                    if k == key && t != shown {
                                        let v = if matches!(row.kind, K::Text) { Some(json!(t)) } else { t.trim().replace(',', ".").parse::<f64>().ok().map(|x| json!(x)) };
                                        if let Some(v) = v {
                                            set = Some((key, v));
                                        }
                                    }
                                }
                            }
                        }
                        K::Bool if editable => {
                            let mut b = row.value.as_bool().unwrap_or(false);
                            if dlgkit::check(ui, &mut b, "").changed() {
                                set = Some((key, json!(b)));
                            }
                        }
                        K::Choice if editable && !row.options.is_empty() => {
                            let labels: Vec<&str> = row.options.iter().map(|o| o.label.as_str()).collect();
                            let mut i = row.options.iter().position(|o| o.value == row.value).unwrap_or(0);
                            if ui.horizontal(|ui| combo(ui, &format!("d2_p_{key}"), 150.0, &mut i, &labels, true, None)).inner {
                                set = Some((key, row.options[i].value.clone()));
                            }
                        }
                        _ => {
                            let t = if row.varies { "*verschieden*".to_string() } else { row.display.replace("ByLayer", "VonLayer").replace("ByBlock", "VonBlock") };
                            lbl_dim(ui, &t);
                        }
                    }
                    ui.end_row();
                }
            });
        }
        if let Some((k, v)) = set {
            let hs: Vec<String> = sel.iter().map(|h| format!("{:X}", h.0)).collect();
            let mut p = json!({ "handles": hs });
            p[k.as_str()] = v;
            self.d2.run("properties.set", p);
        }
    }

    // ------------------------------------------------------------------ keyboard

    pub fn d2_shortcuts(&mut self, ctx: &egui::Context) {
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
        let typing_elsewhere = ctx.wants_keyboard_input() && !ctx.memory(|m| m.has_focus(egui::Id::new("d2_cmdline")));
        if pressed(egui::Key::Escape) {
            if self.d2.placing.take().is_some() {
            } else if self.d2.s.running.is_some() {
                self.d2.s.cancel();
                self.d2.s.echo("*Abbruch*");
            } else {
                self.d2.s.set_selection(Vec::new());
                self.d2.s.pending_window = None;
            }
            self.d2.hot_grips.clear();
            self.d2.cmdline.clear();
            self.d2.press = None;
        }
        for (k, f) in [(egui::Key::F3, 3), (egui::Key::F7, 7), (egui::Key::F8, 8), (egui::Key::F9, 9), (egui::Key::F10, 10), (egui::Key::F12, 12)] {
            if pressed(k) {
                self.d2_toggle(f);
            }
        }
        if typing_elsewhere {
            return;
        }
        let empty = self.d2.cmdline.is_empty();
        let undo = |s: &mut Session, redo: bool| {
            let r = if redo { s.redo() } else { s.undo() };
            match r {
                Ok(Some(m)) => s.echo(if redo { format!("Wiederhergestellt: {m}") } else { format!("Zurückgenommen: {m}") }),
                Ok(None) => s.echo(if redo { "Nichts wiederherzustellen" } else { "Nichts zurückzunehmen" }),
                Err(e) => s.echo(e.to_string()),
            }
        };
        if cmd && pressed(egui::Key::Z) && empty && self.d2.s.running.is_none() {
            undo(&mut self.d2.s, shift);
        }
        if cmd && pressed(egui::Key::Y) && empty && self.d2.s.running.is_none() {
            undo(&mut self.d2.s, true);
        }
        if cmd && pressed(egui::Key::S) {
            self.d2_save(shift);
        }
        if cmd && pressed(egui::Key::O) {
            self.d2_open_dialog();
        }
        if cmd && pressed(egui::Key::A) && empty {
            self.d2.run("selectall", json!({}));
        }
        if !cmd && empty && (pressed(egui::Key::Delete) || pressed(egui::Key::Backspace)) && self.d2.s.running.is_none() && !self.d2.s.selection().is_empty() {
            self.d2.start("erase");
        }
    }

    // ------------------------------------------------------------------ dialogs

    fn d2_windows(&mut self, ctx: &egui::Context, at: Pos2) {
        self.d2_extra_windows(ctx, at);
        self.d2_cmd_windows(ctx, at);
        if self.d2.layers_open {
            self.d2_layer_manager(ctx, at);
        }
        if let Some(mut d) = self.d2.plot.clone() {
            let mut save = None;
            let list = self.d2.list.as_ref().map(|c| &c.list);
            let ext = self.d2.s.doc().map(|d| d.extents(&Space::Model)).unwrap_or(crate::draft::geom::Bounds2::EMPTY);
            let mut close = false;
            let keep = dlgkit::cwin(ctx, "d2_plot", "Plotten", at + vec2(80.0, 60.0), 450.0, |ui| {
                dlgkit::pad(ui, 10.0, |ui| {
                    if let Space::Paper(name) = self.d2.s.layout_space() {
                        // a sheet is plotted as it is laid out: its paper, 1:1
                        let sh = self.d2.s.doc().ok().and_then(|doc| crate::draft::render::paper::sheet(doc, &name));
                        let size = sh.map_or(Vec2::new(420.0, 297.0), |s| s.size);
                        lbl(ui, &format!("Blatt „{name}“ – {} × {} mm, 1:1", de::num(size.x, 0), de::num(size.y, 0)));
                        chk(ui, &mut d.lineweights, "Linienstärken plotten", true);
                        let w = 320.0_f32;
                        let h = w * (size.y / size.x) as f32;
                        let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                        ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                        ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0_f32, BORDER), egui::StrokeKind::Inside);
                        if let Some(list) = list {
                            let xf = Xf::new(r, size * 0.5, f64::from(w) / size.x);
                            draw_list(&ui.painter().with_clip_rect(r), &xf, list, Rgb(255, 255, 255), false, None, None);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for (i, (l, o)) in [("PDF …", "pdf"), ("PNG …", "png"), ("SVG …", "svg")].into_iter().enumerate() {
                                if btn(ui, l, 96.0, u8::from(i == 0)) {
                                    save = Some(o);
                                }
                            }
                        });
                        return;
                    }
                    egui::Grid::new("d2_plot_g").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        let papers: Vec<&str> = draft::PAPERS.iter().map(|s| s.0).collect();
                        lbl(ui, "Blattgröße");
                        combo(ui, "d2_sheet", 160.0, &mut d.paper, &papers, true, None);
                        ui.end_row();
                        lbl(ui, "Ausrichtung");
                        let mut o = d.portrait as usize;
                        combo(ui, "d2_orient", 160.0, &mut o, &["Querformat", "Hochformat"], true, None);
                        d.portrait = o == 1;
                        ui.end_row();
                        let sc: Vec<&str> = draft::SCALES.iter().map(|s| s.0).collect();
                        lbl(ui, "Maßstab");
                        combo(ui, "d2_scale", 160.0, &mut d.scale, &sc, true, None);
                        ui.end_row();
                        lbl(ui, "");
                        chk(ui, &mut d.lineweights, "Linienstärken plotten", true);
                        ui.end_row();
                    });
                    // the sheet with the drawing on it
                    let (pw, ph) = {
                        let (a, b) = draft::paper_mm(draft::PAPERS[d.paper].1);
                        if d.portrait {
                            (b, a)
                        } else {
                            (a, b)
                        }
                    };
                    let k = draft::SCALES[d.scale].1;
                    let fit = if ext.is_empty() { 1.0 } else { ((pw - 20.0) / ext.width().max(1e-9)).min((ph - 20.0) / ext.height().max(1e-9)) };
                    let k = if k > 0.0 { k } else { fit };
                    let txt = if k >= 1.0 { format!("{}:1", de::num(k, 3)) } else { format!("1:{}", de::num(1.0 / k, 3)) };
                    lbl_dim(ui, &format!("Blatt {} × {} mm, Maßstab {}", de::num(pw, 0), de::num(ph, 0), txt));
                    let w = 320.0_f32;
                    let h = w * (ph / pw) as f32;
                    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0_f32, BORDER), egui::StrokeKind::Inside);
                    if let Some(list) = list {
                        let xf = Xf::new(r, ext.center(), k * f64::from(w) / pw);
                        draw_list(&ui.painter().with_clip_rect(r), &xf, list, Rgb(255, 255, 255), false, None, None);
                    }
                    match dlgkit::footer(ui, &[], &[("PDF …", true), ("PNG …", true), ("SVG …", true), ("Schließen", true)]) {
                        Some("Schließen") => close = true,
                        hit => save = hit.map(|l| ["pdf", "png", "svg"][["PDF …", "PNG …", "SVG …"].iter().position(|x| *x == l).unwrap_or(0)]),
                    }
                });
            });
            self.d2.plot = (keep && !close).then_some(d);
            if let Some(o) = save {
                self.d2_plot_save(o);
            }
        }
    }

    fn d2_layer_manager(&mut self, ctx: &egui::Context, at: Pos2) {
        let Ok(d) = self.d2.s.doc() else { return };
        let cur = d.header.str("CLAYER", "0").to_string();
        let layers: Vec<crate::draft::doc::Layer> = d.layers.iter().cloned().collect();
        let linetypes: Vec<String> = d.linetypes.iter().map(|l| l.name.clone()).filter(|n| !n.eq_ignore_ascii_case("ByLayer") && !n.eq_ignore_ascii_case("ByBlock")).collect();
        let mut set: Vec<(String, Value)> = Vec::new();
        let mut make_current = None;
        let mut new_layer = false;
        let mut delete = None;
        let mut close = false;
        let open = dlgkit::cwin(ctx, "d2_layers", "Layer-Manager", at + vec2(40.0, 40.0), 780.0, |ui| {
            dlgkit::pad(ui, 10.0, |ui| {
                egui::Grid::new("d2_layer_tab").num_columns(9).spacing([10.0, 6.0]).striped(true).show(ui, |ui| {
                    for h in ["Akt.", "Name", "Ein", "Frieren", "Sperren", "Drucken", "Farbe", "Linientyp", "Stärke"] {
                        dlgkit::lbl_bold(ui, h);
                    }
                    ui.end_row();
                    for (i, l) in layers.iter().enumerate() {
                        if dlgkit::choice(ui, l.name == cur, "").on_hover_text("Aktueller Layer").clicked() {
                            make_current = Some(l.name.clone());
                        }
                        lbl(ui, &l.name);
                        for (key, v) in [("on", l.on), ("frozen", l.frozen), ("locked", l.locked), ("plot", l.plot)] {
                            let mut b = v;
                            if dlgkit::check(ui, &mut b, "").changed() {
                                let mut p = json!({});
                                p[key] = json!(b);
                                set.push((l.name.clone(), p));
                            }
                        }
                        let aci = match l.color {
                            crate::draft::color::Color::Index(n) => Some(n),
                            _ => None,
                        };
                        let items: Vec<&str> = COLORS.iter().map(|c| c.0).collect();
                        let mut ci = COLORS.iter().position(|c| Some(c.1) == aci).unwrap_or(6);
                        if ui.horizontal(|ui| combo(ui, &format!("d2_lc{i}"), 120.0, &mut ci, &items, true, None)).inner {
                            set.push((l.name.clone(), json!({ "color": COLORS[ci].1 })));
                        }
                        let refs: Vec<&str> = linetypes.iter().map(|s| s.as_str()).collect();
                        let mut ti = linetypes.iter().position(|n| n.eq_ignore_ascii_case(&l.linetype)).unwrap_or(0);
                        if ui.horizontal(|ui| combo(ui, &format!("d2_lt{i}"), 140.0, &mut ti, &refs, true, None)).inner {
                            set.push((l.name.clone(), json!({ "linetype": linetypes[ti] })));
                        }
                        let ws: Vec<String> = WEIGHTS.iter().map(|w| format!("{} mm", de::num(*w, 2))).collect();
                        let wr: Vec<&str> = ws.iter().map(|s| s.as_str()).collect();
                        let mm = match l.lineweight {
                            crate::draft::doc::Lineweight::Mm100(v) => f64::from(v) / 100.0,
                            _ => 0.25,
                        };
                        let mut wi = WEIGHTS.iter().position(|w| (w - mm).abs() < 1e-6).unwrap_or(2);
                        if ui.horizontal(|ui| combo(ui, &format!("d2_lw{i}"), 90.0, &mut wi, &wr, true, None)).inner {
                            set.push((l.name.clone(), json!({ "lineweight": WEIGHTS[wi] })));
                        }
                        ui.end_row();
                    }
                });
                match dlgkit::footer(ui, &[("Neuer Layer", true), ("Aktuellen löschen", true)], &[("Schließen", true)]) {
                    Some("Neuer Layer") => new_layer = true,
                    Some("Aktuellen löschen") => delete = Some(cur.clone()),
                    Some(_) => close = true,
                    None => {}
                }
            });
        });
        self.d2.layers_open &= open && !close;
        if let Some(n) = make_current {
            self.d2.run("layer.current", json!({ "name": n }));
        }
        for (name, mut v) in set {
            v["name"] = json!(name);
            self.d2.run("layer.set", v);
        }
        if new_layer {
            let names = self.d2_layer_names().0;
            let mut k = 1;
            while names.iter().any(|n| n.eq_ignore_ascii_case(&format!("Layer{k}"))) {
                k += 1;
            }
            self.d2.run("layer.new", json!({ "name": format!("Layer{k}"), "color": COLORS[(k - 1) % 6].1, "current": true }));
        }
        if let Some(n) = delete {
            if n != "0" {
                self.d2.run("layer.current", json!({ "name": "0" }));
                self.d2.run("layer.delete", json!({ "name": n }));
            }
        }
    }

    // ------------------------------------------------------------------ drawing area

    pub fn d2_viewport(&mut self, ui: &mut egui::Ui) {
        if self.d2.view3d.is_some() {
            if matches!(self.d2.s.layout_space(), Space::Paper(_)) {
                self.d2.view3d = None;
            } else {
                return self.d2_viewport_3d(ui);
            }
        }
        let full = ui.available_rect_before_wrap();
        let cmd_h = 96.0;
        let tabs_h = 26.0;
        let rect = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - cmd_h - tabs_h));
        let tabs_rect = Rect::from_min_max(pos2(full.min.x, rect.max.y), pos2(full.max.x, rect.max.y + tabs_h));
        let space = self.d2.s.layout_space();
        let sheet = match (&space, self.d2.s.doc()) {
            (Space::Paper(n), Ok(d)) => crate::draft::render::paper::sheet(d, n),
            _ => None,
        };
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        super::ui::no_hand(ui.ctx(), resp.id);
        if resp.has_focus() || resp.drag_stopped() {
            // the keyboard belongs to the command line: typed values and coordinates go there
            resp.surrender_focus();
            self.d2.focus_cmd = true;
        }
        let painter = ui.painter().with_clip_rect(rect);
        // background
        let bg = if sheet.is_some() {
            // a sheet: grey surroundings, the paper drawn below once the view is known
            painter.rect_filled(rect, 0.0, Color32::from_rgb(196, 200, 205));
            Rgb(255, 255, 255)
        } else if self.d2.paper {
            painter.rect_filled(rect, 0.0, Color32::WHITE);
            Rgb(255, 255, 255)
        } else {
            super::ui::graphics_background_bg(&painter, rect, self.creo.bg);
            let (t, _) = self.creo.bg.colors();
            Rgb(t.r(), t.g(), t.b())
        };
        let dark = (u32::from(bg.0) + u32::from(bg.1) + u32::from(bg.2)) < 380;
        let first = self.d2.s.viewport_px != (f64::from(rect.width()), f64::from(rect.height()));
        self.d2.s.viewport_px = (f64::from(rect.width()), f64::from(rect.height()));
        if self.fit_pending || self.d2.fit > 0 || (first && self.d2.list.is_none()) {
            let _ = self.d2.s.zoom_extents();
            self.fit_pending = false;
            self.d2.fit = self.d2.fit.saturating_sub(1);
        }

        // navigation as in AutoCAD: the mouse wheel zooms at the cursor, the middle button pans,
        // a middle double click zooms to the extents. On a trackpad (no middle button) two fingers
        // pan and a pinch (or ⌘ + scroll) zooms, as in AutoCAD for Mac.
        let (zoom, mods, pointer) = ui.input(|i| (i.zoom_delta(), i.modifiers, i.pointer.clone()));
        let (mut wheel, mut pan) = ui.input(|i| wheel_and_pan(&i.raw.events));
        navinput::prefs(ui.ctx()).nav.tune_2d(&mut wheel, &mut pan);
        let v = self.d2.view();
        let mut xf = Xf::new(rect, v.center, f64::from(rect.height()) / v.height.max(1e-9));
        let mut moved = false;
        if let Some(hp) = resp.hover_pos() {
            let before = xf.to_world(hp);
            let mut k = f64::from(zoom);
            if wheel != 0.0 {
                k *= 1.2_f64.powf(wheel);
            }
            if k != 1.0 {
                xf.scale = (xf.scale * k).clamp(1e-6, 1e7);
                let after = xf.to_world(hp);
                xf.center += before - after;
                moved = true;
            }
            if pan != egui::Vec2::ZERO {
                xf.center -= Vec2::new(f64::from(pan.x) / xf.scale, -f64::from(pan.y) / xf.scale);
                moved = true;
            }
        }
        if resp.dragged_by(egui::PointerButton::Middle) {
            let d = pointer.delta();
            xf.center -= Vec2::new(f64::from(d.x) / xf.scale, -f64::from(d.y) / xf.scale);
            moved = true;
        }
        if moved {
            self.d2.set_view(xf.center, f64::from(rect.height()) / xf.scale);
        }
        if resp.double_clicked_by(egui::PointerButton::Middle) {
            let _ = self.d2.s.zoom_extents();
            let v = self.d2.view();
            xf = Xf::new(rect, v.center, f64::from(rect.height()) / v.height.max(1e-9));
        }

        // the sheet of a layout, with a shadow
        if let Some(sh) = &sheet {
            let a = xf.to_screen(Vec2::ZERO);
            let b = xf.to_screen(sh.size);
            let paper = Rect::from_two_pos(a, b);
            painter.rect_filled(paper.translate(vec2(4.0, 4.0)), 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 50));
            painter.rect_filled(paper, 0.0, Color32::WHITE);
            painter.rect_stroke(paper, 0.0, Stroke::new(1.0_f32, Color32::from_gray(150)), egui::StrokeKind::Outside);
        }
        // grid
        let settings = self.d2.s.drafting_settings();
        if settings.gridmode && sheet.is_none() {
            let base = settings.gridunit.x.max(1e-9);
            let mut step = base;
            while step * xf.scale < 12.0 {
                step *= 5.0;
            }
            let lo = xf.to_world(rect.left_bottom());
            let hi = xf.to_world(rect.right_top());
            let col = if dark { Color32::from_white_alpha(22) } else { Color32::from_rgb(232, 236, 242) };
            let major = if dark { Color32::from_white_alpha(45) } else { Color32::from_rgb(208, 216, 228) };
            let mut x = (lo.x / step).floor() * step;
            while x <= hi.x {
                let s = xf.to_screen(Vec2::new(x, 0.0)).x;
                let m = ((x / step).round() as i64) % 5 == 0;
                painter.line_segment([pos2(s, rect.top()), pos2(s, rect.bottom())], Stroke::new(1.0_f32, if m { major } else { col }));
                x += step;
            }
            let mut y = (lo.y / step).floor() * step;
            while y <= hi.y {
                let s = xf.to_screen(Vec2::new(0.0, y)).y;
                let m = ((y / step).round() as i64) % 5 == 0;
                painter.line_segment([pos2(rect.left(), s), pos2(rect.right(), s)], Stroke::new(1.0_f32, if m { major } else { col }));
                y += step;
            }
        }
        if sheet.is_none() {
            let o = xf.to_screen(Vec2::ZERO);
            painter.line_segment([pos2(rect.left(), o.y), pos2(rect.right(), o.y)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(210, 60, 60, 70)));
            painter.line_segment([pos2(o.x, rect.top()), pos2(o.x, rect.bottom())], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(40, 160, 60, 70)));
        }

        // the display list, rebuilt when the drawing changed or the zoom moved far
        let key = self.d2.s.state().map(|st| (st.uid, st.revision, self.d2.s.doc_epoch)).unwrap_or_default();
        let stale = self.d2.list.as_ref().is_none_or(|c| c.key != key || c.space != space || !(0.5..=2.0).contains(&(xf.scale / c.scale)));
        if stale {
            if let Ok(st) = self.d2.s.state() {
                let opts = crate::draft::render::Options {
                    tolerance: 0.5 / xf.scale,
                    min_dash: 2.0 / xf.scale,
                    lineweights: true,
                    view_height: st.view().height,
                    on_screen: true,
                    ..Default::default()
                };
                let list = crate::draft::render::build(&st.doc, &space, &opts);
                self.d2.list = Some(ListCache { key, space: space.clone(), scale: xf.scale, list });
            }
        }
        // `pxf` draws the sheet; `xf` takes and shows the points commands work with, which are
        // model points while a viewport of the sheet is active (double click into it).
        let pxf = xf;
        let active_vp = self.d2.s.state().ok().and_then(|st| st.active_viewport()).map(|(_, v)| VpMap::of(&v));
        let xf = Xf { vp: active_vp, ..pxf };
        if let Some(v) = &xf.vp {
            // the active viewport: a thicker frame
            let half = v.half;
            let c = v.center;
            let r = Rect::from_two_pos(pxf.to_screen(c - half), pxf.to_screen(c + half));
            painter.rect_stroke(r, 0.0, Stroke::new(2.0_f32, GRIPC), egui::StrokeKind::Outside);
        }
        let lwdisplay = self.d2.s.settings.lwdisplay;

        // cursor and snapping
        let hover = resp.hover_pos();
        let raw = hover.map(|h| xf.to_world(h));
        let prompt = self.d2.s.current_prompt();
        let wants_point = prompt.as_ref().is_some_and(crate::draft::engine::pointmod::accepts) || (self.d2.placing.is_some() && self.d2.s.running.is_none());
        self.d2.snap = None;
        let mut track = None;
        self.d2.cursor = raw;
        if let Some(rw) = raw {
            self.d2.s.cursor = rw;
            if wants_point && self.d2.s.pending_window.is_none() {
                let p = prompt.as_ref();
                let q = snap::tracking::CursorQuery {
                    base: p.and_then(|p| p.base),
                    deferred: p.is_some_and(|p| p.deferred),
                    corner: p.is_some_and(|p| p.corner),
                    aperture: self.d2.s.settings.aperture / xf.px(),
                    tol: 6.0 / xf.px(),
                    now: ui.input(|i| i.time),
                    shift: mods.shift,
                };
                let r = self.d2.s.snap_cursor(rw, &q);
                if r.wait {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                }
                self.d2.snap = r.snap;
                track = r.track;
                self.d2.cursor = Some(r.point);
                self.d2.s.cursor = r.point;
            } else if !wants_point {
                self.d2.s.tracking.clear();
            }
        }
        self.d2.s.shift_down = mods.shift;
        self.d2.s.ctrl_down = mods.ctrl;

        // grips of the selection (no command running)
        let sel = self.d2.s.selection();
        let grips: Vec<(Handle, usize, Vec2)> = if self.d2.s.running.is_none() && self.d2.s.shows_grips(sel.len()) {
            match self.d2.s.state() {
                Ok(st) => sel
                    .iter()
                    .filter_map(|h| st.doc.entity(*h).filter(|e| st.shows(e) && !st.doc.layer(&e.common.layer).is_some_and(|l| l.locked)).map(|e| (*h, e.kind.grips())))
                    .flat_map(|(h, g)| g.into_iter().enumerate().map(move |(i, p)| (h, i, p)))
                    .take(600)
                    .collect(),
                Err(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let grip_under = hover.and_then(|h| grips.iter().find(|g| xf.to_screen(g.2).distance(h) < 7.0).copied());

        // rollover highlight: the object a click would pick
        let hover_obj = match raw {
            Some(rw) if self.d2.s.pending_window.is_none() && grip_under.is_none() => {
                if self.d2.s.click_picks() {
                    self.d2.s.pick_candidates(rw).first().copied()
                } else if prompt.as_ref().is_some_and(|p| p.picks_objects()) {
                    let ap = self.d2.s.pixel_size() * self.d2.s.settings.pickbox.max(1.0) * 1.5;
                    self.d2.s.pick_object(&self.d2.s.space(), rw, ap).ok().flatten()
                } else {
                    None
                }
            }
            _ => None,
        };

        // mouse input: a drag from empty space opens a selection window
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(h) = pointer.press_origin() {
                let w = xf.to_world(h);
                let on_object = self.d2.s.click_picks() && !self.d2.s.pick_candidates(w).is_empty();
                let selecting = !wants_point || prompt.as_ref().is_some_and(|p| p.accept.select);
                if grip_under.is_none() && selecting && !on_object && self.d2.s.pending_window.is_none() && self.d2.s.begin_window(w) {
                    self.d2.press = Some(h);
                }
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) && self.d2.press.take().is_some() {
            if let Some(h) = hover.or(pointer.hover_pos()) {
                let w = xf.to_world(h);
                let r = if self.d2.s.running.is_some() { self.d2.s.input(Input::Point(w)) } else { self.d2.s.idle_click(w, mods.shift) };
                if let Err(e) = r {
                    self.d2.s.echo(e.to_string());
                }
            }
        }
        let placing = self.d2.placing.clone().filter(|_| self.d2.s.running.is_none());
        if let (true, Some(name), Some(p)) = (resp.clicked(), placing.as_ref(), self.d2.cursor) {
            let at = self.d2.snap.as_ref().map_or(p, |s| s.point);
            self.d2.run("insert", json!({ "name": name, "at": [at.x, at.y] }));
        } else if resp.clicked() {
            if let Some(p) = self.d2.cursor {
                let r = if self.d2.s.prompting() {
                    match self.d2.snap {
                        Some(hit) => self.d2.s.input_snapped(hit),
                        None => self.d2.s.input(Input::Point(p)),
                    }
                } else if let Some((h, i, _)) = grip_under {
                    self.d2.hot_grips = vec![(h, i)];
                    let hs = self.d2.hot_grips.clone();
                    self.d2.s.start_grip_edit(&hs)
                } else {
                    self.d2.s.idle_click(raw.unwrap_or(p), mods.shift)
                };
                if let Err(e) = r {
                    self.d2.s.echo(e.to_string());
                }
                if self.d2.s.running.is_none() {
                    self.d2.hot_grips.clear();
                }
            }
            self.d2.focus_cmd = true;
        }
        if resp.double_clicked() && sheet.is_some() && self.d2.s.running.is_none() {
            // on a sheet: double click into a viewport works on the model there, outside back on the paper
            if let Some(h) = hover {
                let at = pxf.to_world(h);
                let inside = self.d2.s.execute("mspace", &json!({ "at": [at.x, at.y] })).is_ok();
                if !inside {
                    let _ = self.d2.s.execute("pspace", &json!({}));
                }
                let _ = self.d2.s.execute("ai_deselect", &json!({}));
            }
        }
        if resp.secondary_clicked() {
            // right click: Enter (ends the input, or repeats the last command); ends placing symbols
            if self.d2.placing.take().is_none() {
                self.d2.type_line("");
            }
        }

        // ---- paint
        let drag = self.d2.cursor.and_then(|c| self.d2.s.drag(c));
        let preview_opts = crate::draft::render::Options { tolerance: 0.5 / xf.px(), min_dash: 2.0 / xf.px(), ..Default::default() };
        if let Some(c) = &self.d2.list {
            draw_list(&painter, &pxf, &c.list, bg, lwdisplay, None, None);
            if !sel.is_empty() {
                draw_list(&painter, &pxf, &c.list, bg, false, Some((SELC, 2.0)), Some(&sel));
            }
            if let Some(h) = hover_obj {
                match (self.d2.cursor.and_then(|cur| self.d2.s.highlight(h, cur)), self.d2.s.doc()) {
                    (Some(hl), Ok(d)) => {
                        let l = crate::draft::render::build_entities(d, hl.iter(), &preview_opts);
                        draw_list(&painter, &xf, &l, bg, false, Some((PREC, 2.0)), None);
                    }
                    _ => draw_list(&painter, &pxf, &c.list, bg, false, Some((PREC, 2.0)), Some(&[h])),
                }
            }
            // objects dragged by MOVE, COPY, ROTATE …: their outlines, transformed
            if let Some((d, extra)) = &drag {
                if !d.clipboard && xf.vp.is_none() {
                    let moved = DisplayList {
                        prims: c.list.prims.iter().filter(|p| d.handles.contains(&p.handle) && matches!(p.kind, Kind::Polyline | Kind::Point)).cloned().collect(),
                        verts: c.list.verts.iter().map(|v| d.matrix.apply(*v)).collect(),
                        ..Default::default()
                    };
                    draw_list(&painter, &xf, &moved, bg, false, Some((GRIPC, 1.2)), None);
                }
                if let Ok(doc) = self.d2.s.doc() {
                    let l = crate::draft::render::build_entities(doc, extra.iter(), &preview_opts);
                    draw_list(&painter, &xf, &l, bg, false, None, None);
                }
            }
        }
        // the command's rubber band and preview
        if let (Some(cur), Ok(doc)) = (self.d2.cursor, self.d2.s.doc()) {
            let prev = self.d2.s.preview(cur);
            if !prev.is_empty() {
                let l = crate::draft::render::build_entities(doc, prev.iter(), &preview_opts);
                draw_list(&painter, &xf, &l, bg, false, None, None);
            }
        }
        {
            let gx = xf;
            self.d2_constraint_glyphs(&painter, &move |p| gx.to_screen(p));
        }
        for (h, i, p) in &grips {
            let hot = self.d2.hot_grips.contains(&(*h, *i)) || grip_under.is_some_and(|g| g.0 == *h && g.1 == *i);
            painter.rect_filled(Rect::from_center_size(xf.to_screen(*p), vec2(8.0, 8.0)), 0.0, if hot { HOTC } else { GRIPC });
        }
        // selection window
        if let (Some(pw), Some(h)) = (self.d2.s.pending_window.as_ref(), hover) {
            let pa = xf.to_screen(pw.corner);
            let r = Rect::from_two_pos(pa, h);
            let crossing = self.d2.s.window_is_crossing(pw.corner, xf.to_world(h));
            let (fill, line) = if crossing {
                (Color32::from_rgba_unmultiplied(40, 180, 80, 40), Color32::from_rgb(40, 160, 70))
            } else {
                (Color32::from_rgba_unmultiplied(40, 110, 230, 40), Color32::from_rgb(40, 110, 230))
            };
            painter.rect_filled(r, 0.0, fill);
            if crossing {
                let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                painter.extend(Shape::dashed_line(&c, Stroke::new(1.0_f32, line), 6.0, 4.0));
            } else {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, line), egui::StrokeKind::Inside);
            }
        }
        // tracking paths
        if let Some(tr) = &track {
            let far = f64::from(rect.width() + rect.height()) / xf.px();
            for path in &tr.paths {
                use crate::draft::engine::snap::tracking::PathShape;
                let pts: Vec<Pos2> = match path.shape {
                    PathShape::Ray { origin, dir } => vec![xf.to_screen(origin), xf.to_screen(tr.point + dir * far)],
                    PathShape::Line { dir, .. } => vec![xf.to_screen(tr.point - dir * far), xf.to_screen(tr.point + dir * far)],
                    _ => Vec::new(),
                };
                if pts.len() == 2 {
                    painter.extend(Shape::dashed_line(&pts, Stroke::new(1.0_f32, SNAPC), 3.0, 3.0));
                }
            }
        }
        // crosshair cursor with pick box, snap marker and distance read-out
        if let Some(h) = hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            let c = if wants_point { self.d2.cursor.map(|p| xf.to_screen(p)).unwrap_or(h) } else { h };
            let ink = if dark { Color32::WHITE } else { Color32::from_rgb(40, 44, 52) };
            let arm = 28.0;
            painter.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], Stroke::new(1.0_f32, ink));
            painter.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], Stroke::new(1.0_f32, ink));
            if !wants_point || prompt.as_ref().is_some_and(|p| p.picks_objects()) {
                painter.rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 0.0, Stroke::new(1.0_f32, ink), egui::StrokeKind::Middle);
            }
            if let Some(s) = &self.d2.snap {
                let sp = xf.to_screen(s.point);
                snap_marker(&painter, sp, s.mode);
                tooltip(&painter, sp + vec2(12.0, 12.0), snap_name(s.name));
            } else if let Some(o) = track.as_ref().and_then(|t| t.object) {
                tooltip(&painter, c + vec2(14.0, 14.0), snap_name(o));
            }
            if let (true, Some(b), Some(cur)) = (wants_point, prompt.as_ref().and_then(|p| p.base), self.d2.cursor) {
                let d = cur - b;
                let t = format!("{}  <{}°", de::num(d.len(), 3), de::num(d.y.atan2(d.x).to_degrees().rem_euclid(360.0), 1));
                tooltip(&painter, c + vec2(14.0, -30.0), &t);
            }
            if self.d2.dyn_input {
                self.d2_dyn_box(&painter, c + vec2(18.0, 30.0), prompt.as_ref(), rect);
            }
        }
        // read-out of the coordinates and the drafting aids
        let m = self.d2.cursor.unwrap_or_default();
        let info = format!("X {}   Y {}", de::num(m.x, 3), de::num(m.y, 3));
        let ink = if dark { Color32::WHITE } else { Color32::from_rgb(60, 66, 74) };
        painter.text(pos2(rect.left() + 10.0, rect.bottom() - 14.0), Align2::LEFT_CENTER, &info, FontId::proportional(13.0), ink);
        let ucs = pos2(rect.left() + 26.0, rect.bottom() - 40.0);
        painter.arrow(ucs, vec2(34.0, 0.0), Stroke::new(1.6_f32, Color32::from_rgb(200, 50, 50)));
        painter.arrow(ucs, vec2(0.0, -34.0), Stroke::new(1.6_f32, Color32::from_rgb(40, 150, 60)));
        painter.text(ucs + vec2(40.0, 0.0), Align2::LEFT_CENTER, "X", FontId::proportional(12.0), Color32::from_rgb(200, 50, 50));
        painter.text(ucs + vec2(0.0, -40.0), Align2::CENTER_BOTTOM, "Y", FontId::proportional(12.0), Color32::from_rgb(40, 150, 60));
        if hover.is_some() || self.d2.s.pending_window.is_some() {
            ui.ctx().request_repaint();
        }

        if let Some(name) = &placing {
            if let Some(h) = hover {
                tooltip(&painter, h + vec2(14.0, 14.0), &format!("{}  (Klick setzt, Rechtsklick beendet)", crate::draft::symbols::label(name)));
            }
        }

        // ---- the Model tab and the sheets
        self.d2_sheet_tabs(ui, tabs_rect);
        self.d2_status_toggles(ui, tabs_rect);

        // ---- command line
        let crect = Rect::from_min_max(pos2(full.min.x, tabs_rect.max.y), full.max);
        self.d2_cmdline(ui, crect);
        self.d2_windows(ui.ctx(), rect.min);
    }

    /// AutoCAD's dynamic input: the prompt, its options and what is being typed, beside the cursor.
    fn d2_dyn_box(&self, p: &egui::Painter, at: Pos2, prompt: Option<&crate::draft::Prompt>, clip: Rect) {
        let typed = self.d2.cmdline.as_str();
        let running = self.d2.s.running.is_some();
        if !running && typed.is_empty() {
            return;
        }
        let mut head = match prompt {
            Some(pr) => de::prompt(&pr.message).trim_end_matches(':').to_string(),
            None => "Befehl".to_string(),
        };
        if let Some(pr) = prompt {
            if !pr.keywords.is_empty() {
                let k: Vec<String> = pr.keywords.iter().map(|k| de::keyword(k)).collect();
                head = format!("{head}  [{}]", k.join("/"));
            }
        }
        let font = FontId::proportional(12.5);
        let mono = FontId::monospace(13.0);
        let g1 = p.layout_no_wrap(head, font, Color32::from_rgb(40, 44, 52));
        let shown = if typed.is_empty() { " ".to_string() } else { format!("{typed}▏") };
        let g2 = p.layout_no_wrap(shown, mono, Color32::BLACK);
        let w = g1.size().x.max(g2.size().x + 10.0).max(60.0) + 12.0;
        let h = g1.size().y + g2.size().y + 14.0;
        let mut r = Rect::from_min_size(at, vec2(w, h));
        // keep the box inside the drawing area
        if r.right() > clip.right() - 4.0 {
            r = r.translate(vec2(clip.right() - 4.0 - r.right(), 0.0));
        }
        if r.bottom() > clip.bottom() - 4.0 {
            r = r.translate(vec2(0.0, -(h + 70.0)));
        }
        p.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(250, 251, 253, 235));
        p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(150, 160, 175)), egui::StrokeKind::Inside);
        let y1 = r.top() + 5.0;
        let h1 = g1.size().y;
        p.galley(pos2(r.left() + 6.0, y1), g1, Color32::BLACK);
        let field = Rect::from_min_size(pos2(r.left() + 5.0, y1 + h1 + 2.0), vec2(r.width() - 10.0, g2.size().y + 2.0));
        p.rect_filled(field, 2.0, Color32::WHITE);
        p.rect_stroke(field, 2.0, Stroke::new(1.0_f32, Color32::from_rgb(70, 130, 220)), egui::StrokeKind::Inside);
        p.galley(pos2(field.left() + 4.0, field.top() + 1.0), g2, Color32::BLACK);
    }

    /// The drafting aids as clickable buttons, right of the layout tabs (AutoCAD's status bar).
    fn d2_status_toggles(&mut self, ui: &mut egui::Ui, r: Rect) {
        let st = &self.d2.s.settings;
        let items: [(u8, &str, bool, &str); 6] = [
            (9, "FANG", st.snapmode, "Rasterfang (F9)"),
            (7, "RASTER", st.gridmode, "Raster (F7)"),
            (8, "ORTHO", st.orthomode, "Orthogonal (F8)"),
            (10, "POLAR", st.polarmode, "Polarer Spurmodus (F10)"),
            (3, "OFANG", st.osmode & snap::mode::OFF == 0 && st.osmode != 0, "Objektfang (F3)"),
            (12, "DYN", self.d2.dyn_input, "Dynamische Eingabe am Fadenkreuz (F12)"),
        ];
        let font = FontId::proportional(11.5);
        let mut x = r.right() - 6.0;
        let mut hit = None;
        for (key, label, on, tip) in items.iter().rev() {
            let w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), TEXT).size().x) + 14.0;
            let br = Rect::from_min_max(pos2(x - w, r.top() + 3.0), pos2(x, r.bottom() - 3.0));
            let resp = ui.interact(br, ui.id().with(("d2_aid", *key)), Sense::click()).on_hover_text(*tip);
            let fill = if *on {
                Color32::from_rgb(205, 225, 250)
            } else if resp.hovered() {
                HOVER_BG
            } else {
                PANEL_BG
            };
            ui.painter().rect_filled(br, 3.0, fill);
            if *on {
                ui.painter().rect_stroke(br, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(90, 140, 210)), egui::StrokeKind::Inside);
            }
            ui.painter().text(br.center(), Align2::CENTER_CENTER, *label, font.clone(), if *on { Color32::from_rgb(20, 70, 150) } else { LABEL });
            if resp.clicked() {
                hit = Some(*key);
            }
            x -= w + 3.0;
        }
        if let Some(k) = hit {
            self.d2_toggle(k);
            self.d2.focus_cmd = true;
        }
    }

    fn d2_cmdline(&mut self, ui: &mut egui::Ui, r: Rect) {
        ui.painter().rect_filled(r, 0.0, PANEL_BG);
        ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, BORDER));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 4.0))));
        let ui = &mut child;
        ui.spacing_mut().item_spacing = vec2(6.0, 1.0);
        // history: the last lines
        let n = self.d2.s.log.len();
        for t in self.d2.s.log[n.saturating_sub(3)..].iter() {
            let t = de::message(t);
            let low = t.to_lowercase();
            let bad = ["error", "invalid", "not ", "can't", "cannot", "unknown", "fehler", "unbekannt", "no such"].iter().any(|w| low.contains(w));
            let col = if bad { Color32::from_rgb(190, 40, 30) } else { Color32::from_rgb(90, 96, 104) };
            ui.label(egui::RichText::new(t).size(12.5).color(col));
        }
        for _ in n..3 {
            ui.label(egui::RichText::new(" ").size(12.5));
        }
        ui.add_space(3.0);
        let prompt = self.d2.s.current_prompt();
        let running = self.d2.s.running.as_ref().map(|r| r.id.clone());
        let mut kw_click: Option<String> = None;
        let mut submit = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("▸").size(14.0).color(super::themes::accent()));
            if let Some(id) = &running {
                let label = de::command_label(id).map(str::to_string).unwrap_or_else(|| id.to_uppercase());
                ui.label(egui::RichText::new(format!("{label}:")).size(13.5).color(super::themes::accent()).strong());
            }
            let msg = match &prompt {
                Some(p) => de::prompt(&p.message),
                None => "Befehl".to_string(),
            };
            ui.label(egui::RichText::new(msg.trim_end_matches(':')).size(13.5).color(TEXT).strong());
            if let Some(p) = &prompt {
                if !p.keywords.is_empty() {
                    ui.label(egui::RichText::new("[").size(13.5).color(TEXT));
                    for (i, k) in p.keywords.iter().enumerate() {
                        if i > 0 {
                            ui.label(egui::RichText::new("/").size(13.5).color(TEXT));
                        }
                        let resp =
                            ui.add(egui::Label::new(egui::RichText::new(de::keyword(k)).size(13.5).color(Color32::from_rgb(30, 100, 200)).underline()).sense(Sense::click()));
                        if resp.on_hover_text("Option wählen").clicked() {
                            kw_click = Some(k.clone());
                        }
                    }
                    ui.label(egui::RichText::new("]").size(13.5).color(TEXT));
                }
                if let Some(d) = &p.default {
                    ui.label(egui::RichText::new(format!("<{}>", de::keyword(d).replace('.', ","))).size(13.5).color(TEXT));
                }
            }
            ui.label(egui::RichText::new(":").size(13.5).color(TEXT));
            let id = egui::Id::new("d2_cmdline");
            let w = (ui.available_width() - 8.0).max(120.0);
            let hint = if running.is_none() { "Befehl eingeben, z. B. LINIE oder L" } else { if self.d2.dyn_input { "Wert oder Punkt: 30;0 relativ (DYN), #10;20 absolut, 50<45 polar – oder Option" } else { "Wert, Punkt (10;20, @30;0, @50<45) oder Option" } };
            let out = egui::TextEdit::singleline(&mut self.d2.cmdline).id(id).desired_width(w).font(FontId::monospace(13.5)).hint_text(hint).show(ui);
            let r = out.response;
            // keep the keyboard on the command line while nothing else has it
            let nothing_focused = ui.ctx().memory(|m| m.focused().is_none());
            if self.d2.focus_cmd || nothing_focused {
                r.request_focus();
                self.d2.focus_cmd = false;
            }
            // Enter submits whenever no other text field has the keyboard (the command line may
            // just have handed its focus back, or a click on the drawing may hold it)
            let other_field = ui.ctx().memory(|m| m.focused().is_some_and(|f| f != id));
            let enter = !other_field && ui.input(|i| i.key_pressed(egui::Key::Enter));
            // Up/Down recall earlier input, as in AutoCAD
            let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            if (up || down) && !other_field && !self.d2.hist.is_empty() {
                let n = self.d2.hist.len();
                let pos = match (self.d2.hist_pos, up) {
                    (None, true) => Some(n - 1),
                    (None, false) => None,
                    (Some(p), true) => Some(p.saturating_sub(1)),
                    (Some(p), false) => (p + 1 < n).then_some(p + 1),
                };
                self.d2.hist_pos = pos;
                self.d2.cmdline = pos.map(|p| self.d2.hist[p].clone()).unwrap_or_default();
                if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                    let end = egui::text::CCursor::new(self.d2.cmdline.chars().count());
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                    st.store(ui.ctx(), id);
                }
                self.d2.focus_cmd = true;
            }
            let text = self.d2.cmdline.clone();
            // space works as Enter except where the prompt takes text with spaces
            // … nor in the middle of a coordinate (`10, 20`, `@50 < 45`)
            let composing = {
                let t = text.trim_end();
                running.is_some()
                    && (t.ends_with([',', ';', '<', '@', '#'])
                        || (t.starts_with(['@', '#']) && !t.contains([',', ';', '<'])))
            };
            let space = text.ends_with(' ') && !composing && !self.d2.s.space_is_text(text.trim_end());
            if enter || space {
                submit = Some(text.trim().to_string());
                self.d2.cmdline.clear();
                self.d2.focus_cmd = true;
            }
            // Tab completes a German command name
            if running.is_none() && ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                if let Some((c, _)) = de::complete(&text).first() {
                    self.d2.cmdline = c.to_string();
                    self.d2.focus_cmd = true;
                }
            }
        });
        // command suggestions while typing a name
        if running.is_none() && !self.d2.cmdline.trim().is_empty() {
            let sug = de::complete(&self.d2.cmdline);
            if !sug.is_empty() {
                let at = pos2(r.left() + 30.0, r.top() - 6.0);
                egui::Area::new(egui::Id::new("d2_complete")).fixed_pos(at).pivot(Align2::LEFT_BOTTOM).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        for (s, label) in sug.iter().take(8) {
                            if ui.add(egui::Label::new(egui::RichText::new(format!("{s}  –  {label}")).size(12.5)).sense(Sense::click())).clicked() {
                                submit = Some(s.to_string());
                                self.d2.cmdline.clear();
                            }
                        }
                    });
                });
            }
        }
        if let Some(k) = kw_click {
            if let Err(e) = self.d2.s.input(Input::Keyword(k)) {
                self.d2.s.echo(e.to_string());
            }
            self.d2.focus_cmd = true;
        }
        if let Some(s) = submit {
            self.d2.hist_pos = None;
            if !s.is_empty() && self.d2.hist.last() != Some(&s) {
                self.d2.hist.push(s.clone());
                if self.d2.hist.len() > 200 {
                    self.d2.hist.remove(0);
                }
            }
            let typed_id = crate::draft::engine::cmd::resolve_alias(&de::command(&s));
            if running.is_none() && self.d2_view_command(&s) {
                // a 3D view or visual style
            } else if running.is_none() && (s == "?" || s.eq_ignore_ascii_case("HILFE")) {
                self.d2.s.echo("Alle Befehle: im Fenster „Alle Befehle“ suchen – außerdem gelten alle englischen AutoCAD-Befehlsnamen und Kürzel (L, C, TR, …) und die deutschen Kurzformen (K Kreis, B Bogen, RE Rechteck, SU Stutzen, …).");
                self.d2.browser = Some(String::new());
            } else if running.is_none() && !s.trim().is_empty() && cmds::needs_window(&typed_id) {
                // AutoCAD's dialog commands open their window here too
                self.d2.s.echo(format!("Befehl: {}", s.trim().to_uppercase()));
                self.d2_invoke(&typed_id);
            } else {
                self.d2.type_line(&s);
            }
        }
    }
}
