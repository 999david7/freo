//! 2D-Konstruktion in 3D: AutoCAD's 3D views of the drawing (3DORBIT, the preset views and the
//! visual styles), drawn by SolidWork's OpenGL renderer.
//!
//! The drawing is Z-up (AutoCAD's world UCS); the renderer and its camera are Y-up, so drawing
//! points (x, y, z) are shown at (x, z, −y). Solids and meshes are shaded with their edges;
//! every other object is drawn as lines at its elevation. Clicks talk to the running command
//! as in plan view: a selection prompt gets the object under the cursor, a point prompt the 3D
//! point there (on a solid's edge or face, else on the XY plane) typed as `x,y,z`.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};
use glam::{DMat3, DQuat};

use super::super::camera::Camera;
use super::super::render::{FrameData, ModelBuffers, Style};
use super::super::App;
use crate::draft::doc::{Drawing, Entity, EntityKind, Handle, Space};
use crate::draft::engine::cmd::solid3d;
use crate::draft::geom::Vec3 as G3;
use crate::draft::{de, Input};
use crate::kernel::math::{BBox, V3};

/// The visual styles, as AutoCAD names them in German.
pub const STYLES: &[(Style, &str)] = &[
    (Style::Wireframe, "Drahtkörper"),
    (Style::HiddenLine, "Verdeckt"),
    (Style::NoHidden, "Sichtbare Kanten"),
    (Style::Shaded, "Schattiert"),
    (Style::ShadedEdges, "Schattiert mit Kanten"),
    (Style::Reflect, "Realistisch"),
];

/// The preset views: name, German label, direction towards the viewer (drawing coordinates)
/// and the up direction on screen.
pub const VIEWS: &[(&str, &str, [f64; 3], [f64; 3])] = &[
    ("top", "Oben", [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ("bottom", "Unten", [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    ("front", "Vorne", [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ("back", "Hinten", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ("left", "Links", [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ("right", "Rechts", [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ("seiso", "SO-Isometrie", [1.0, -1.0, 1.0], [0.0, 0.0, 1.0]),
    ("swiso", "SW-Isometrie", [-1.0, -1.0, 1.0], [0.0, 0.0, 1.0]),
    ("neiso", "NO-Isometrie", [1.0, 1.0, 1.0], [0.0, 0.0, 1.0]),
    ("nwiso", "NW-Isometrie", [-1.0, 1.0, 1.0], [0.0, 0.0, 1.0]),
];

/// The view name a typed command stands for (English and German, as in AutoCAD's -VIEW).
pub fn view_named(t: &str) -> Option<&'static str> {
    let u = t.trim().trim_start_matches(['_', '-']).to_ascii_uppercase();
    Some(match u.as_str() {
        "SEISO" | "SOISO" => "seiso",
        "SWISO" => "swiso",
        "NEISO" | "NOISO" => "neiso",
        "NWISO" => "nwiso",
        "VORNE" | "FRONTANSICHT" => "front",
        "HINTEN" | "RÜCKANSICHT" => "back",
        "LINKS" | "LINKSANSICHT" => "left",
        "RECHTS" | "RECHTSANSICHT" => "right",
        "OBEN" | "DRAUFSICHT3D" => "top",
        "UNTEN" | "UNTERSICHT" => "bottom",
        _ => return None,
    })
}

/// Drawing → renderer coordinates.
pub fn gl(p: G3) -> V3 {
    V3::new(p.x, p.z, -p.y)
}

/// Renderer → drawing coordinates.
pub fn dw(p: V3) -> G3 {
    G3::new(p.x, -p.z, p.y)
}

/// What the renderer draws, built when the drawing changes.
pub struct Scene {
    buffers: Arc<ModelBuffers>,
    /// pos(3) rgba(4) per line end
    lines: Vec<f32>,
    /// triangles of solids and faces for picking (renderer coordinates)
    tris: Vec<(Handle, [V3; 3])>,
    /// visible edges and lines for picking and edge points (renderer coordinates)
    segs: Vec<(Handle, V3, V3, bool)>,
    /// pos(3) normal(3) of each solid's triangles, for the selection highlight
    shade: HashMap<Handle, Vec<f32>>,
    bbox: BBox,
}

pub struct View3d {
    pub cam: Camera,
    pub style: Style,
    /// the preset view last chosen (None after orbiting)
    pub named: Option<&'static str>,
    fit: bool,
    key: (u64, u64, u64),
    scene: Option<Arc<Scene>>,
    hover: Option<Handle>,
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 62);

impl View3d {
    pub fn new(view: &str) -> View3d {
        let mut v = View3d { cam: Camera::default(), style: Style::ShadedEdges, named: None, fit: true, key: (u64::MAX, 0, 0), scene: None, hover: None };
        v.set_view(view);
        v
    }

    /// Look from a preset view (the view is fitted again).
    pub fn set_view(&mut self, name: &str) {
        if let Some((n, _, d, u)) = VIEWS.iter().find(|v| v.0 == name) {
            self.look(G3::new(d[0], d[1], d[2]), G3::new(u[0], u[1], u[2]));
            self.named = Some(n);
            self.fit = true;
        }
    }

    /// Look along `-d` (d points towards the viewer) with `up` up.
    pub fn look(&mut self, d: G3, up: G3) {
        let back = gl(d).normalize_or_zero();
        if back == V3::ZERO {
            return;
        }
        let u0 = gl(up);
        let mut upv = (u0 - back * u0.dot(back)).normalize_or_zero();
        if upv == V3::ZERO {
            upv = back.any_orthonormal_vector();
        }
        let right = upv.cross(back);
        self.cam.rot = DQuat::from_mat3(&DMat3::from_cols(right, upv, back)).normalize();
    }

    /// The direction towards the viewer, in drawing coordinates.
    pub fn viewer_dir(&self) -> G3 {
        dw(self.cam.back())
    }

    pub fn style_name(&self) -> &'static str {
        STYLES.iter().find(|s| s.0 == self.style).map_or("", |s| s.1)
    }

    /// Orbit keeping the drawing's Z axis up (AutoCAD's constrained orbit).
    fn orbit(&mut self, dx: f32, dy: f32) {
        let k = 0.008;
        let yaw = DQuat::from_axis_angle(V3::Y, -f64::from(dx) * k);
        let q1 = yaw * self.cam.rot;
        let right = q1 * V3::X;
        let mut q = DQuat::from_axis_angle(right, -f64::from(dy) * k) * q1;
        // never past straight up or down
        if (q * V3::Y).y < 0.02 {
            q = q1;
        }
        let delta = q * self.cam.rot.inverse();
        self.cam.target = self.cam.spin_center + delta * (self.cam.target - self.cam.spin_center);
        self.cam.rot = q.normalize();
        self.named = None;
    }
}

fn rgbf(c: crate::draft::color::Rgb) -> [f32; 3] {
    [f32::from(c.0) / 255.0, f32::from(c.1) / 255.0, f32::from(c.2) / 255.0]
}

/// The colour an object is shown in: its own, its layer's; white and black (ACI 7) light grey.
fn entity_rgb(d: &Drawing, e: &Entity) -> [f32; 3] {
    let layer = d.layer(&e.common.layer).map_or(crate::draft::color::Color::Index(7), |l| l.color);
    let c = e.common.color.resolve(layer, crate::draft::color::Color::Index(7));
    let f = rgbf(c);
    let lum = f[0] * 0.3 + f[1] * 0.59 + f[2] * 0.11;
    if lum > 0.93 || lum < 0.06 { [0.78, 0.80, 0.83] } else { f }
}

/// The height a planar object lies at.
fn elevation(k: &EntityKind) -> f64 {
    match k {
        EntityKind::Circle(c) => c.center.z,
        EntityKind::Arc(a) => a.center.z,
        EntityKind::Ellipse(e) => e.center.z,
        EntityKind::LwPolyline(p) => p.elevation,
        EntityKind::Text(t) => t.insert.z,
        EntityKind::MText(m) => m.insert.z,
        EntityKind::Insert(i) => i.insert.z,
        EntityKind::Solid(s) | EntityKind::Trace(s) => s.corners[0].z,
        _ => 0.0,
    }
}

fn push_line(v: &mut Vec<f32>, a: V3, b: V3, c: [f32; 4]) {
    v.extend_from_slice(&[a.x as f32, a.y as f32, a.z as f32, c[0], c[1], c[2], c[3], b.x as f32, b.y as f32, b.z as f32, c[0], c[1], c[2], c[3]]);
}

fn build_scene(d: &Drawing) -> Scene {
    let mut solid: Vec<f32> = Vec::new();
    let mut edges: Vec<f32> = Vec::new();
    let mut lines: Vec<f32> = Vec::new();
    let mut tris = Vec::new();
    let mut segs = Vec::new();
    let mut shade: HashMap<Handle, Vec<f32>> = HashMap::new();
    let mut bbox = BBox::default();
    let mut planar: std::collections::BTreeMap<i64, Vec<&Entity>> = Default::default();
    let Some(store) = d.space(&Space::Model) else {
        return Scene { buffers: Arc::new(ModelBuffers::default()), lines, tris, segs, shade, bbox };
    };
    for e in store.iter() {
        if !d.is_visible(e) {
            continue;
        }
        let col = entity_rgb(d, e);
        let col4 = [col[0], col[1], col[2], 1.0];
        match &e.kind {
            EntityKind::PolyfaceMesh(m) => {
                // smooth normals within each face (polygons joined by invisible edges)
                let polys = solid3d::polys_of(m);
                let q = 1e-7 * m.vertices.iter().fold(1.0f64, |a, p| a.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()));
                let key = |p: G3, t: u32| ((p.x / q).round() as i64, (p.y / q).round() as i64, (p.z / q).round() as i64, t);
                let mut acc: HashMap<(i64, i64, i64, u32), V3> = HashMap::new();
                let normal = |pts: &[G3]| {
                    let mut n = V3::ZERO;
                    for i in 0..pts.len() {
                        n += gl(pts[i]).cross(gl(pts[(i + 1) % pts.len()]));
                    }
                    n
                };
                for p in &polys {
                    let n = normal(&p.pts);
                    for v in &p.pts {
                        *acc.entry(key(*v, p.tag)).or_insert(V3::ZERO) += n;
                    }
                }
                let mine = shade.entry(e.handle).or_default();
                for p in &polys {
                    let fnrm = normal(&p.pts).normalize_or_zero();
                    for k in 1..p.pts.len().saturating_sub(1) {
                        let tri = [p.pts[0], p.pts[k], p.pts[k + 1]];
                        for v in tri {
                            let s = acc.get(&key(v, p.tag)).copied().unwrap_or(fnrm).normalize_or_zero();
                            let n = if s.dot(fnrm) > 0.7 { s } else { fnrm };
                            let g = gl(v);
                            bbox.add(g);
                            solid.extend_from_slice(&[g.x as f32, g.y as f32, g.z as f32, n.x as f32, n.y as f32, n.z as f32, col[0], col[1], col[2]]);
                            mine.extend_from_slice(&[g.x as f32, g.y as f32, g.z as f32, n.x as f32, n.y as f32, n.z as f32]);
                        }
                        tris.push((e.handle, tri.map(gl)));
                    }
                }
                for (a, b) in solid3d::visible_edges(m) {
                    let (a, b) = (gl(a), gl(b));
                    edges.extend_from_slice(&[a.x as f32, a.y as f32, a.z as f32, b.x as f32, b.y as f32, b.z as f32]);
                    segs.push((e.handle, a, b, true));
                }
            }
            EntityKind::Face3d(f) => {
                let c = f.corners;
                let n = gl(c[1] - c[0]).cross(gl(c[2] - c[0])).normalize_or_zero();
                for tri in [[c[0], c[1], c[2]], [c[0], c[2], c[3]]] {
                    for v in tri {
                        let g = gl(v);
                        bbox.add(g);
                        solid.extend_from_slice(&[g.x as f32, g.y as f32, g.z as f32, n.x as f32, n.y as f32, n.z as f32, col[0], col[1], col[2]]);
                    }
                    tris.push((e.handle, tri.map(gl)));
                }
                for (a, b) in f.visible_edges() {
                    let (a, b) = (gl(a), gl(b));
                    edges.extend_from_slice(&[a.x as f32, a.y as f32, a.z as f32, b.x as f32, b.y as f32, b.z as f32]);
                    segs.push((e.handle, a, b, true));
                }
            }
            EntityKind::Line(l) => {
                let (a, b) = (gl(l.a), gl(l.b));
                bbox.add(a);
                bbox.add(b);
                push_line(&mut lines, a, b, col4);
                segs.push((e.handle, a, b, false));
            }
            EntityKind::Polyline3d(p) => {
                let n = p.points.len();
                let m = if p.closed { n } else { n.saturating_sub(1) };
                for i in 0..m {
                    let (a, b) = (gl(p.points[i]), gl(p.points[(i + 1) % n]));
                    bbox.add(a);
                    push_line(&mut lines, a, b, col4);
                    segs.push((e.handle, a, b, false));
                }
            }
            k => {
                let z = elevation(k);
                planar.entry((z * 1e6).round() as i64).or_default().push(e);
            }
        }
    }
    // planar objects through the 2D renderer, each height on its own
    let ext = d.extents(&Space::Model);
    let size = if ext.is_empty() { 100.0 } else { ext.width().max(ext.height()).max(1e-6) };
    let opts = crate::draft::render::Options { tolerance: size * 1e-3, min_dash: size * 2e-3, lineweights: false, view_height: size, on_screen: true, ..Default::default() };
    let bg = crate::draft::color::Rgb(236, 239, 243);
    for (zk, ents) in &planar {
        let z = *zk as f64 / 1e6;
        let list = crate::draft::render::build_entities(d, ents.iter().copied(), &opts);
        for prim in &list.prims {
            let c = prim.display_rgb(bg);
            let f = rgbf(c);
            let col = [f[0], f[1], f[2], f32::from(prim.alpha()) / 255.0];
            let pts = list.points(prim);
            match prim.kind {
                crate::draft::render::Kind::Polyline => {
                    for w in pts.windows(2) {
                        let (a, b) = (gl(w[0].to3(z)), gl(w[1].to3(z)));
                        bbox.add(a);
                        bbox.add(b);
                        push_line(&mut lines, a, b, col);
                        segs.push((prim.handle, a, b, false));
                    }
                }
                crate::draft::render::Kind::Point => {
                    if let Some(p) = pts.first() {
                        let g = gl(p.to3(z));
                        let s = size * 0.004;
                        push_line(&mut lines, g - V3::X * s, g + V3::X * s, col);
                        push_line(&mut lines, g - V3::Z * s, g + V3::Z * s, col);
                        segs.push((prim.handle, g, g, false));
                    }
                }
                _ => {}
            }
        }
    }
    let generation = GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Scene { buffers: Arc::new(ModelBuffers { generation, solid, edges, bodies: Default::default(), dirty: None }), lines, tris, segs, shade, bbox }
}

/// Where a ray first meets a triangle (Möller–Trumbore).
fn ray_tri(o: V3, d: V3, t: &[V3; 3]) -> Option<f64> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

fn dist_seg(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 < 1e-9 { 0.0 } else { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) };
    ((a + ab * t).distance(p), t)
}

/// What is under the cursor: (object, the 3D point picked there in renderer coordinates).
fn pick(scene: &Scene, cam: &Camera, rect: Rect, at: Pos2) -> (Option<Handle>, Option<V3>, bool) {
    let size = (rect.width().max(1.0), rect.height().max(1.0));
    let local = (at.x - rect.min.x, at.y - rect.min.y);
    let (o, d) = cam.ray(local, size);
    let proj = cam.projector(size);
    let sp = |p: V3| proj.project(p).map(|s| pos2(rect.min.x + s.0, rect.min.y + s.1));
    // the nearest solid face along the ray
    let hit = scene.tris.iter().filter_map(|(h, t)| ray_tri(o, d, t).map(|t| (*h, t))).min_by(|a, b| a.1.total_cmp(&b.1));
    // edges and lines within a few pixels, the nearest to the eye first
    let mut best: Option<(Handle, V3, f32, f64, bool)> = None;
    for (h, a, b, is_edge) in &scene.segs {
        let (Some(pa), Some(pb)) = (sp(*a), sp(*b)) else { continue };
        let (dist, t) = dist_seg(at, pa, pb);
        if dist > 7.0 {
            continue;
        }
        let q = *a + (*b - *a) * f64::from(t);
        let depth = (q - o).dot(d);
        // hidden behind a face: not this one
        if let Some((_, th)) = hit {
            if depth > th + cam.pixel_size(size.1) * 4.0 {
                continue;
            }
        }
        if best.as_ref().is_none_or(|x| dist < x.2 - 0.5 || (dist <= x.2 + 0.5 && depth < x.3)) {
            best = Some((*h, q, dist, depth, *is_edge));
        }
    }
    if let Some((h, q, _, _, is_edge)) = best {
        return (Some(h), Some(q), is_edge);
    }
    if let Some((h, t)) = hit {
        return (Some(h), Some(o + d * t), false);
    }
    // the XY plane (renderer y = 0)
    let ground = (d.y.abs() > 1e-12).then(|| -o.y / d.y).filter(|t| *t > 0.0).map(|t| o + d * t);
    (None, ground, false)
}

fn fmt(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    let s = format!("{r:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

impl App {
    /// Switch the 2D-Konstruktion to a 3D view (from plan view: south-east isometric).
    pub fn d2_view3d(&mut self, view: &str) {
        if matches!(self.d2.s.layout_space(), Space::Paper(_)) {
            let _ = self.d2.s.execute("layout.set", &serde_json::json!({ "name": "Model" }));
        }
        match &mut self.d2.view3d {
            Some(v) => v.set_view(view),
            None => self.d2.view3d = Some(View3d::new(view)),
        }
        let label = VIEWS.iter().find(|v| v.0 == view).map_or(view, |v| v.1);
        self.d2.s.echo(format!("3D-Ansicht: {label}. Mittlere Maustaste schwenkt, ⇧ + mittlere Maustaste (oder ⌥ + Ziehen) dreht, das Mausrad zoomt; DRAUFSICHT kehrt zur 2D-Ansicht zurück."));
    }

    /// Back to the plan view (2D wireframe).
    pub fn d2_plan(&mut self) {
        if self.d2.view3d.take().is_some() {
            self.d2.list = None;
            self.d2.fit = 1;
        }
    }

    /// The 3D view of the model, with the sheet tabs and the command line below it.
    pub(super) fn d2_viewport_3d(&mut self, ui: &mut egui::Ui) {
        let full = ui.available_rect_before_wrap();
        let cmd_h = 96.0;
        let tabs_h = 26.0;
        let rect = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - cmd_h - tabs_h));
        let tabs_rect = Rect::from_min_max(pos2(full.min.x, rect.max.y), pos2(full.max.x, rect.max.y + tabs_h));
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        super::super::ui::no_hand(ui.ctx(), resp.id);
        if resp.has_focus() || resp.drag_stopped() {
            resp.surrender_focus();
            self.d2.focus_cmd = true;
        }
        let size = (rect.width().max(1.0), rect.height().max(1.0));
        let aspect = size.0 / size.1;

        // the scene, rebuilt when the drawing changed
        let key = self.d2.s.state().map(|st| (st.uid, st.revision, self.d2.s.doc_epoch)).unwrap_or_default();
        let Some(v) = self.d2.view3d.as_mut() else { return };
        if v.key != key || v.scene.is_none() {
            if let Ok(d) = self.d2.s.doc() {
                v.scene = Some(Arc::new(build_scene(d)));
            }
            v.key = key;
        }
        let Some(scene) = v.scene.clone() else { return };
        if v.fit {
            v.cam.fit(&scene.bbox, aspect);
            v.fit = false;
        }
        if !scene.bbox.is_empty() {
            v.cam.depth = scene.bbox.diagonal() * 10.0 + 1000.0;
        }

        // navigation: wheel zooms at the cursor, the middle button pans, ⇧ middle (or ⌥ drag)
        // orbits; a trackpad pans with two fingers and zooms with a pinch
        let (zoom, mods, pointer) = ui.input(|i| (i.zoom_delta(), i.modifiers, i.pointer.clone()));
        let (mut wheel, mut pan) = ui.input(|i| super::wheel_and_pan(&i.raw.events));
        crate::app::navinput::prefs(ui.ctx()).nav.tune_2d(&mut wheel, &mut pan);
        let hover = resp.hover_pos();
        if let Some(hp) = hover {
            let local = (hp.x - rect.min.x, hp.y - rect.min.y);
            let mut k = 1.0 / f64::from(zoom);
            if wheel != 0.0 {
                k *= 1.2_f64.powf(-wheel);
            }
            if (k - 1.0).abs() > 1e-9 {
                v.cam.zoom_at(k, local, size);
            }
            if pan != egui::Vec2::ZERO {
                v.cam.pan(pan.x, pan.y, size.1);
            }
        }
        let delta = pointer.delta();
        let orbiting = (resp.dragged_by(egui::PointerButton::Middle) && mods.shift) || (resp.dragged_by(egui::PointerButton::Primary) && mods.alt);
        if orbiting {
            if resp.drag_started() {
                v.cam.spin_center = scene.bbox.center();
            }
            v.orbit(delta.x, delta.y);
        } else if resp.dragged_by(egui::PointerButton::Middle) {
            v.cam.pan(delta.x, delta.y, size.1);
        }
        if resp.double_clicked_by(egui::PointerButton::Middle) {
            v.fit = true;
        }

        // what the cursor is over
        let prompt = self.d2.s.current_prompt();
        let selecting = prompt.as_ref().is_some_and(|p| p.accept.select);
        let wants_point = prompt.as_ref().is_some_and(|p| p.accept.point) && !selecting;
        let under = hover.filter(|_| !orbiting).map(|hp| pick(&scene, &v.cam, rect, hp));
        v.hover = under.as_ref().and_then(|u| u.0).filter(|_| !wants_point);
        let cam = v.cam;
        let style = v.style;
        let hover_h = v.hover;

        // clicks
        if resp.clicked() && !mods.alt {
            if let Some((h, p, _)) = under {
                let r = if selecting {
                    match h {
                        Some(h) => self.d2.s.input(Input::Pick(vec![h])),
                        None => Ok(()),
                    }
                } else if wants_point {
                    match p {
                        Some(p) => {
                            let q = dw(p);
                            self.d2.s.cmdline(&format!("{},{},{}", fmt(q.x), fmt(q.y), fmt(q.z)))
                        }
                        None => Ok(()),
                    }
                } else if self.d2.s.running.is_none() {
                    let mut sel = if mods.shift || mods.command { self.d2.s.selection() } else { Vec::new() };
                    if let Some(h) = h {
                        if let Some(i) = sel.iter().position(|x| *x == h) {
                            sel.remove(i);
                        } else {
                            sel.push(h);
                        }
                    }
                    self.d2.s.set_selection(sel);
                    Ok(())
                } else {
                    Ok(())
                };
                if let Err(e) = r {
                    self.d2.s.echo(e.to_string());
                }
            }
            self.d2.focus_cmd = true;
        }
        if resp.secondary_clicked() {
            self.d2.type_line("");
        }

        // the picture
        let painter = ui.painter_at(rect);
        super::super::ui::graphics_background_bg(&painter, rect, self.creo.bg);
        let sel = self.d2.s.selection();
        let mut hl: Vec<f32> = Vec::new();
        let mut lines = scene.lines.clone();
        let sel_col = [0.05, 0.75, 0.30, 1.0];
        for h in &sel {
            if let Some(t) = scene.shade.get(h) {
                hl.extend_from_slice(t);
            }
            for (sh, a, b, _) in &scene.segs {
                if sh == h {
                    push_line(&mut lines, *a, *b, sel_col);
                }
            }
        }
        let mut hov: Vec<f32> = Vec::new();
        if let Some(h) = hover_h.filter(|h| !sel.contains(h)) {
            if let Some(t) = scene.shade.get(&h) {
                hov.extend_from_slice(t);
            }
            for (sh, a, b, _) in &scene.segs {
                if *sh == h {
                    push_line(&mut lines, *a, *b, [0.0, 0.55, 1.0, 1.0]);
                }
            }
        }
        // the XY grid's axes at the origin
        let reach = scene.bbox.diagonal().max(10.0) * 0.6;
        push_line(&mut lines, V3::ZERO, gl(G3::new(reach, 0.0, 0.0)), [0.85, 0.2, 0.2, 0.6]);
        push_line(&mut lines, V3::ZERO, gl(G3::new(0.0, reach, 0.0)), [0.15, 0.6, 0.25, 0.6]);
        push_line(&mut lines, V3::ZERO, gl(G3::new(0.0, 0.0, reach)), [0.2, 0.35, 0.9, 0.6]);
        let frame = FrameData {
            mvp: cam.proj(aspect) * cam.view(),
            view: cam.view(),
            model: scene.buffers.clone(),
            color: [1.0, 1.0, 1.0],
            opacity: 1.0,
            style,
            section: None,
            hl_tris: Arc::new(hl),
            hl_color: [0.10, 0.80, 0.30, 0.50],
            hover_tris: Arc::new(hov),
            overlay: Arc::new(Vec::new()),
            lines,
            glass: Vec::new(),
            depth_bias: 0.0004,
        };
        match &self.renderer {
            Some(rend) => {
                let rend = rend.clone();
                let frame = Arc::new(frame);
                let cb = eframe::egui_glow::CallbackFn::new(move |_info, p| {
                    rend.lock().unwrap().paint(p.gl(), &frame);
                });
                painter.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
            }
            None => {
                painter.text(rect.center(), Align2::CENTER_CENTER, "Die 3D-Ansicht braucht OpenGL.", FontId::proportional(15.0), Color32::from_gray(60));
            }
        }

        // the point a click would give, and the axis tripod
        let ink = Color32::from_rgb(40, 44, 52);
        if let (true, Some((_, Some(p), on_edge))) = (wants_point, under) {
            if let Some(s) = cam.project(p, size) {
                let c = pos2(rect.min.x + s.0, rect.min.y + s.1);
                if on_edge {
                    painter.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 0.0, Stroke::new(2.0_f32, Color32::from_rgb(235, 140, 0)), egui::StrokeKind::Middle);
                } else {
                    painter.circle_stroke(c, 4.0, Stroke::new(1.5_f32, Color32::from_rgb(235, 140, 0)));
                }
                let q = dw(p);
                let t = format!("X {}  Y {}  Z {}", de::num(q.x, 3), de::num(q.y, 3), de::num(q.z, 3));
                painter.text(c + vec2(14.0, 14.0), Align2::LEFT_TOP, t, FontId::proportional(12.0), ink);
            }
        }
        let o = pos2(rect.left() + 46.0, rect.bottom() - 46.0);
        for (dir, col, name) in [
            (G3::new(1.0, 0.0, 0.0), Color32::from_rgb(200, 50, 50), "X"),
            (G3::new(0.0, 1.0, 0.0), Color32::from_rgb(40, 150, 60), "Y"),
            (G3::new(0.0, 0.0, 1.0), Color32::from_rgb(50, 80, 210), "Z"),
        ] {
            let g = gl(dir);
            let sx = g.dot(cam.right()) as f32;
            let sy = -(g.dot(cam.up()) as f32);
            let tip = o + vec2(sx, sy) * 30.0;
            painter.arrow(o, tip - o, Stroke::new(1.8_f32, col));
            painter.text(tip + (tip - o).normalized() * 8.0, Align2::CENTER_CENTER, name, FontId::proportional(12.0), col);
        }
        let label = self.d2.view3d.as_ref().map(|v| format!("[{}]  [{}]", v.named.and_then(|n| VIEWS.iter().find(|x| x.0 == n)).map_or("Benutzerdefiniert", |x| x.1), v.style_name())).unwrap_or_default();
        painter.text(pos2(rect.left() + 10.0, rect.top() + 10.0), Align2::LEFT_TOP, label, FontId::proportional(13.0), ink);
        if hover.is_some() {
            ui.ctx().request_repaint();
        }

        self.d2_sheet_tabs(ui, tabs_rect);
        self.d2_status_toggles(ui, tabs_rect);
        let crect = Rect::from_min_max(pos2(full.min.x, tabs_rect.max.y), full.max);
        self.d2_cmdline(ui, crect);
        self.d2_windows(ui.ctx(), rect.min);
    }
}

/// The visual style a typed name stands for (VSCURRENT's options, English and German).
fn style_named(t: &str) -> Option<Style> {
    let u = t.trim().trim_start_matches('_').to_lowercase();
    Some(match u.as_str() {
        "2" | "2dwireframe" | "wireframe" | "w" | "drahtkörper" | "draht" => Style::Wireframe,
        "hidden" | "h" | "verdeckt" => Style::HiddenLine,
        "nohidden" | "sichtbar" | "sichtbare kanten" => Style::NoHidden,
        "shaded" | "s" | "schattiert" => Style::Shaded,
        "shadedwithedges" | "e" | "conceptual" | "c" | "konzeptuell" | "schattiert mit kanten" => Style::ShadedEdges,
        "realistic" | "r" | "realistisch" => Style::Reflect,
        _ => return None,
    })
}

impl App {
    /// The command line's view commands. Returns whether `typed` was one.
    ///
    /// 3DORBIT (3DO, ORBIT, 3DORBIT) and the preset views (SEISO, VORNE … and -VIEW / -ANSICHT
    /// with one of them) show the model in 3D; PLAN / DRSICHT return to the 2D plan view (in
    /// plan view they run the engine's PLAN, which also resets the view); VSCURRENT / VISSTIL
    /// with a style name sets the visual style.
    pub(super) fn d2_view_command(&mut self, typed: &str) -> bool {
        let words: Vec<&str> = typed.split_whitespace().collect();
        let Some(first) = words.first() else { return false };
        let head = first.trim_start_matches(['_', '-']).to_uppercase();
        let rest = words.get(1).copied();
        match head.as_str() {
            "3DORBIT" | "3DO" | "ORBIT" | "3DORBITC" | "3DFORBIT" | "3DFREIORBIT" => {
                if self.d2.view3d.is_none() {
                    self.d2_view3d("seiso");
                }
                self.d2.s.echo("3DORBIT: ⇧ + mittlere Maustaste oder ⌥ + Ziehen dreht die Ansicht um das Modell.");
                true
            }
            "PLAN" | "DRSICHT" if self.d2.view3d.is_some() => {
                self.d2_plan();
                self.d2.s.echo("Draufsicht (2D).");
                true
            }
            "VIEW" | "ANSICHT" | "VPOINT" | "APUNKT" if first.starts_with('-') || rest.is_some() => match rest.and_then(view_named) {
                Some(v) => {
                    self.d2_view3d(v);
                    true
                }
                None => false,
            },
            "VSCURRENT" | "VS" | "VISSTIL" | "VISUALSTYLES" => {
                match rest.and_then(style_named) {
                    Some(st) => self.d2_set_style(st),
                    None => {
                        let names: Vec<&str> = STYLES.iter().map(|s| s.1).collect();
                        self.d2.s.echo(format!("Visueller Stil: {} (z. B. VSCURRENT Schattiert).", names.join(", ")));
                    }
                }
                true
            }
            _ => match view_named(first) {
                Some(v) if words.len() == 1 => {
                    self.d2_view3d(v);
                    true
                }
                _ => false,
            },
        }
    }

    /// Set the visual style (a 3D style switches to the south-east view first).
    pub fn d2_set_style(&mut self, st: Style) {
        if self.d2.view3d.is_none() {
            if st == Style::Wireframe {
                return;
            }
            self.d2_view3d("seiso");
        }
        if let Some(v) = &mut self.d2.view3d {
            v.style = st;
        }
        let name = STYLES.iter().find(|s| s.0 == st).map_or("", |s| s.1);
        self.d2.s.echo(format!("Visueller Stil: {name}"));
    }

    /// The ribbon's Ansicht group on the 3D page: plan view, the preset views and the styles.
    pub(super) fn d2_view3d_group(&mut self, ui: &mut egui::Ui) {
        use super::super::icons::Icon;
        use super::super::ribbon::{group, large, small, stack};
        group(ui, "Ansicht", |ui| {
            if large(ui, Icon::ViewTop, "Draufsicht\n(2D)", true, self.d2.view3d.is_none()).on_hover_text("Zur 2D-Draufsicht zurück (DRSICHT)").clicked() {
                self.d2_plan();
            }
            if large(ui, Icon::ViewStandard, "3D-Orbit", true, false).on_hover_text("3D-Ansicht: ⇧ + mittlere Maustaste oder ⌥ + Ziehen dreht (3DORBIT)").clicked() {
                self.d2_view_command("3DORBIT");
            }
            let cur = self.d2.view3d.as_ref().and_then(|v| v.named);
            stack(ui, |ui| {
                for (n, icon) in [("front", Icon::ViewFront), ("right", Icon::ViewRight), ("seiso", Icon::Reorient)] {
                    let l = VIEWS.iter().find(|v| v.0 == n).map_or(n, |v| v.1);
                    if small(ui, icon, l, true, cur == Some(n)).clicked() {
                        self.d2_view3d(n);
                    }
                }
            });
            stack(ui, |ui| {
                for (n, icon) in [("back", Icon::ViewRear), ("left", Icon::ViewLeft), ("swiso", Icon::Reorient)] {
                    let l = VIEWS.iter().find(|v| v.0 == n).map_or(n, |v| v.1);
                    if small(ui, icon, l, true, cur == Some(n)).clicked() {
                        self.d2_view3d(n);
                    }
                }
            });
            stack(ui, |ui| {
                for (n, icon) in [("bottom", Icon::ViewBottom), ("neiso", Icon::Reorient), ("nwiso", Icon::Reorient)] {
                    let l = VIEWS.iter().find(|v| v.0 == n).map_or(n, |v| v.1);
                    if small(ui, icon, l, true, cur == Some(n)).clicked() {
                        self.d2_view3d(n);
                    }
                }
            });
        });
        group(ui, "Visueller Stil", |ui| {
            let cur = self.d2.view3d.as_ref().map(|v| v.style);
            let icons = [Icon::DispWire, Icon::DispHidden, Icon::DispNoHidden, Icon::DispShaded, Icon::DispShadedEdges, Icon::DispReflect];
            for chunk in [0usize, 3] {
                stack(ui, |ui| {
                    for i in chunk..chunk + 3 {
                        let (st, name) = STYLES[i];
                        if small(ui, icons[i], name, true, cur == Some(st)).clicked() {
                            self.d2_set_style(st);
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_styles_and_the_axis_swap() {
        assert_eq!(view_named("_SEISO"), Some("seiso"));
        assert_eq!(view_named("vorne"), Some("front"));
        assert_eq!(view_named("LINIE"), None);
        assert!(style_named("Schattiert") == Some(Style::Shaded));
        assert!(style_named("_hidden") == Some(Style::HiddenLine));
        let p = G3::new(1.0, 2.0, 3.0);
        assert_eq!(gl(p), V3::new(1.0, 3.0, -2.0));
        let q = dw(gl(p));
        assert!((q.x - 1.0).abs() + (q.y - 2.0).abs() + (q.z - 3.0).abs() < 1e-12);
        // the top view looks down the drawing's Z with Y up on screen
        let mut v = View3d::new("top");
        assert!((v.viewer_dir().z - 1.0).abs() < 1e-9);
        assert!((dw(v.cam.up()).y - 1.0).abs() < 1e-9);
        v.set_view("seiso");
        let d = v.viewer_dir();
        assert!(d.x > 0.0 && d.y < 0.0 && d.z > 0.0);
        assert!(dw(v.cam.up()).z > 0.0);
    }
}
