//! Navigation with mouse and trackpad: what the user set (Einstellungen ▸ Maus, Trackpad) and
//! how a view turns this frame's input into orbit, pan and zoom. Every work area reads it here,
//! so a change applies to the model, the slicer, the CNC simulation, boards and drawings alike.

use super::camera::Camera;
use super::keymap::{Act, KeyOptions, Keymap};
use eframe::egui::{self, Event, MouseWheelUnit, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Move {
    Off,
    Orbit,
    Pan,
    Zoom,
}

impl Move {
    pub const ALL: [Move; 4] = [Move::Orbit, Move::Pan, Move::Zoom, Move::Off];
    pub fn name(self) -> &'static str {
        match self {
            Move::Off => "Nichts",
            Move::Orbit => "Drehen",
            Move::Pan => "Verschieben",
            Move::Zoom => "Zoomen",
        }
    }
}

/// What scrolls: a wheel (in notches) or a touch surface (in points).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Device {
    #[default]
    Wheel,
    Pad,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DeviceChoice {
    Auto,
    Wheel,
    Pad,
}

/// The rows of `NavPrefs::drag`.
pub const DRAGS: [&str; 3] = ["Mittlere Taste", "Rechte Taste", "⌥ + linke Taste"];
/// The columns of `NavPrefs::drag` (the last one is not there for the left button) …
pub const DRAG_MODS: [&str; 4] = ["ohne", "⇧", "⌃", "⌥"];
/// … and those of `NavPrefs::scroll`; scrolling with ⌘ or ⌃ always zooms.
pub const SCROLL_MODS: [&str; 3] = ["ohne", "⇧", "⌥"];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NavPrefs {
    pub drag: [[Move; 4]; 3],
    /// wheel, trackpad
    pub scroll: [[Move; 3]; 2],
    pub device: DeviceChoice,
    pub orbit_speed: f32,
    pub pan_speed: f32,
    /// wheel, trackpad
    pub zoom_speed: [f32; 2],
    pub pinch: bool,
    pub pinch_speed: f32,
    /// scrolling zooms / moves the other way round: wheel, trackpad
    pub flip_zoom: [bool; 2],
    pub flip_move: [bool; 2],
    pub flip_x: bool,
    pub flip_y: bool,
    /// zoom towards the pointer, else the middle of the view
    pub zoom_at_pointer: bool,
    /// the vertical axis stays upright while turning
    pub upright: bool,
    pub smooth_wheel: bool,
    pub list_speed: f32,
    pub double_click: f32,
    pub click_dist: f32,
    /// steps of the view keys: degrees, share of the view height, zoom factor (percent)
    pub key_turn: f32,
    pub key_move: f32,
    pub key_zoom: f32,
}

const CLASSIC: [[Move; 4]; 3] = {
    use Move::*;
    [[Orbit, Pan, Zoom, Orbit], [Orbit, Pan, Zoom, Orbit], [Orbit, Pan, Zoom, Off]]
};
const SCROLL_ZOOM: [Move; 3] = [Move::Zoom, Move::Pan, Move::Orbit];

impl Default for NavPrefs {
    fn default() -> Self {
        NavPrefs {
            drag: CLASSIC,
            scroll: [SCROLL_ZOOM; 2],
            device: DeviceChoice::Auto,
            orbit_speed: 1.0,
            pan_speed: 1.0,
            zoom_speed: [1.0; 2],
            pinch: true,
            pinch_speed: 1.0,
            flip_zoom: [false; 2],
            flip_move: [false; 2],
            flip_x: false,
            flip_y: false,
            zoom_at_pointer: true,
            upright: false,
            smooth_wheel: true,
            list_speed: 1.0,
            double_click: 0.3,
            click_dist: 6.0,
            key_turn: 15.0,
            key_move: 10.0,
            key_zoom: 20.0,
        }
    }
}

/// Button layouts of other programs: name, drag, scroll.
pub const PRESETS: [(&str, [[Move; 4]; 3], [[Move; 3]; 2]); 7] = {
    use Move::*;
    [
        ("SolidWork (Standard)", CLASSIC, [SCROLL_ZOOM; 2]),
        ("Creo Parametric", [[Orbit, Pan, Zoom, Orbit], [Off; 4], [Orbit, Pan, Zoom, Off]], [SCROLL_ZOOM; 2]),
        ("SolidWorks", [[Orbit, Zoom, Pan, Orbit], [Off; 4], [Orbit, Zoom, Pan, Off]], [SCROLL_ZOOM; 2]),
        ("Fusion 360", [[Pan, Orbit, Zoom, Pan], [Off; 4], [Orbit, Pan, Zoom, Off]], [[Zoom, Pan, Orbit], [Pan, Orbit, Zoom]]),
        ("Onshape", [[Pan, Pan, Pan, Pan], [Orbit, Orbit, Pan, Orbit], [Orbit, Pan, Zoom, Off]], [SCROLL_ZOOM; 2]),
        ("Blender", [[Orbit, Pan, Zoom, Orbit], [Off; 4], [Orbit, Pan, Zoom, Off]], [[Zoom, Pan, Orbit], [Orbit, Pan, Zoom]]),
        ("Trackpad (zwei Finger drehen)", CLASSIC, [SCROLL_ZOOM, [Orbit, Pan, Zoom]]),
    ]
};

impl NavPrefs {
    pub fn preset(&self) -> Option<usize> {
        PRESETS.iter().position(|(_, d, s)| *d == self.drag && *s == self.scroll)
    }

    pub fn set_preset(&mut self, i: usize) {
        (self.drag, self.scroll) = (PRESETS[i].1, PRESETS[i].2);
    }

    /// Every way to do `what`, for the overview of the controls.
    pub fn ways(&self, what: Move) -> String {
        let with = |m: &str, t: &str| if m == "ohne" { t.to_string() } else { format!("{m} + {t}") };
        let mut out = vec![];
        for (row, name) in self.drag.iter().zip(DRAGS) {
            // ⌥ beside a middle or right button that does the same without it says nothing new
            let n = if name == DRAGS[2] { 3 } else { 4 };
            for (i, _) in row[..n].iter().enumerate().filter(|(i, f)| **f == what && !(*i == 3 && row[0] == what)) {
                out.push(with(DRAG_MODS[i], &format!("{name} ziehen")));
            }
        }
        for (row, name) in self.scroll.iter().zip(["Mausrad", "Zwei-Finger-Scrollen"]) {
            for (i, _) in row.iter().enumerate().filter(|(_, f)| **f == what) {
                out.push(with(SCROLL_MODS[i], name));
            }
        }
        if what == Move::Zoom {
            if self.pinch {
                out.push("Zusammenziehen".into());
            }
            out.push("⌘ + Scrollen".into());
        }
        if out.is_empty() {
            "nicht belegt".into()
        } else {
            out.join(" · ")
        }
    }

    /// Values from a file, kept within what the sliders allow.
    fn checked(mut self) -> Self {
        let fix = |v: &mut f32, lo: f32, hi: f32, def: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { def };
        for v in [&mut self.orbit_speed, &mut self.pan_speed, &mut self.pinch_speed, &mut self.list_speed] {
            fix(v, 0.1, 4.0, 1.0);
        }
        for v in &mut self.zoom_speed {
            fix(v, 0.1, 4.0, 1.0);
        }
        fix(&mut self.double_click, 0.1, 1.0, 0.3);
        fix(&mut self.click_dist, 1.0, 20.0, 6.0);
        fix(&mut self.key_turn, 1.0, 90.0, 15.0);
        fix(&mut self.key_move, 1.0, 50.0, 10.0);
        fix(&mut self.key_zoom, 2.0, 100.0, 20.0);
        self
    }

    /// Speed and direction for the 2D-Konstruktion, which has AutoCAD's own layout.
    pub fn tune_2d(&self, notches: &mut f64, pan: &mut Vec2) {
        *notches *= f64::from(self.zoom_speed[0]) * if self.flip_zoom[0] { -1.0 } else { 1.0 };
        *pan *= self.pan_speed * if self.flip_move[1] { -1.0 } else { 1.0 };
    }
}

/// Everything of the input pages, as stored in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct InputPrefs {
    pub keys: Keymap,
    pub nav: NavPrefs,
    pub ctrl_is_cmd: bool,
    pub single_keys: bool,
    /// commands (by name, "" for none) on a middle double click and the two side buttons
    pub middle_double: String,
    pub side_back: String,
    pub side_forward: String,
}

impl Default for InputPrefs {
    fn default() -> Self {
        let o = KeyOptions::default();
        let id = |a: Option<Act>| a.map(|a| a.def().id.to_string()).unwrap_or_default();
        InputPrefs {
            keys: Keymap::default(),
            nav: NavPrefs::default(),
            ctrl_is_cmd: o.ctrl_is_cmd,
            single_keys: o.single_keys,
            middle_double: id(Some(Act::Fit)),
            side_back: id(o.side_back),
            side_forward: id(o.side_forward),
        }
    }
}

impl InputPrefs {
    pub fn from_json(s: &str) -> Option<InputPrefs> {
        let mut p: InputPrefs = serde_json::from_str(s).ok()?;
        p.nav = p.nav.checked();
        Some(p)
    }

    pub fn options(&self) -> KeyOptions {
        KeyOptions { ctrl_is_cmd: self.ctrl_is_cmd, single_keys: self.single_keys, side_back: Act::from_id(&self.side_back), side_forward: Act::from_id(&self.side_forward) }
    }
}

// ---- shared with everything that draws ----

fn prefs_id() -> egui::Id {
    egui::Id::new("sw_input_prefs")
}
fn device_id() -> egui::Id {
    egui::Id::new("sw_scroll_device")
}
fn asked_id() -> egui::Id {
    egui::Id::new("sw_asked_acts")
}

/// The input settings (the defaults in a window that never published any, as in tests).
pub fn prefs(ctx: &egui::Context) -> Arc<InputPrefs> {
    ctx.data(|d| d.get_temp(prefs_id())).unwrap_or_default()
}

pub fn publish(ctx: &egui::Context, p: Arc<InputPrefs>) {
    let n = &p.nav;
    ctx.options_mut(|o| {
        o.line_scroll_speed = 40.0 * n.list_speed;
        o.input_options.max_double_click_delay = f64::from(n.double_click);
        o.input_options.max_click_dist = n.click_dist;
    });
    ctx.data_mut(|d| d.insert_temp(prefs_id(), p));
}

/// "Speichern (⌘S)" with the key the command has now.
pub fn tip(ctx: &egui::Context, text: &str, a: Act) -> String {
    match prefs(ctx).keys.hint(a) {
        h if h.is_empty() => text.to_string(),
        h => format!("{text} ({h})"),
    }
}

/// The key of a command for the right side of a menu row.
pub fn hint(ctx: &egui::Context, a: Act) -> String {
    prefs(ctx).keys.hint(a)
}

/// Commands asked for by a view (middle double click), run in the next frame.
pub fn take_asked(ctx: &egui::Context) -> Vec<Act> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<Act>>(asked_id())))
}

/// The device that scrolled last (a wheel's motion goes on for some frames after its event).
pub fn device(ctx: &egui::Context) -> Device {
    ctx.data(|d| d.get_temp(device_id())).unwrap_or_default()
}

/// Notes which device scrolls and applies the pinch settings, before egui reads the events.
pub fn prepare(ctx: &egui::Context, raw: &mut egui::RawInput, n: &NavPrefs) {
    raw.events.retain(|e| n.pinch || !matches!(e, Event::Zoom(_)));
    for e in &mut raw.events {
        match e {
            Event::Zoom(f) if n.pinch_speed != 1.0 => *f = f.powf(n.pinch_speed),
            Event::MouseWheel { unit, modifiers, .. } => {
                let dev = match n.device {
                    DeviceChoice::Wheel => Device::Wheel,
                    DeviceChoice::Pad => Device::Pad,
                    DeviceChoice::Auto if *unit == MouseWheelUnit::Point => Device::Pad,
                    DeviceChoice::Auto => Device::Wheel,
                };
                ctx.data_mut(|d| d.insert_temp(device_id(), dev));
                // with ⇧ egui makes every scroll sideways, but two fingers move in both directions
                if *unit == MouseWheelUnit::Point {
                    modifiers.shift = false;
                }
            }
            _ => {}
        }
    }
}

// ---- reading a view's input ----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    /// a 3D view; `left`: a plain left drag turns it as well
    Space { left: bool },
    /// a sheet, board or page: what would turn it moves it; `follows`: scrolling moves the
    /// content with the fingers, not the window over it
    Flat { follows: bool },
}

/// What this frame's input does to a view.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Nav {
    pub orbit: Vec2,
    pub pan: Vec2,
    /// magnification of a scroll or pinch, towards `at`
    pub zoom: f32,
    pub at: Option<Pos2>,
    /// magnification of a zoom drag, towards the middle
    pub zoom_mid: f32,
    /// a button that moves the view is held and dragged
    pub dragging: bool,
    upright: bool,
}

pub fn read(ui: &egui::Ui, resp: &egui::Response, view: View, scrolls: bool) -> Nav {
    let ctx = ui.ctx();
    let all = prefs(ctx);
    let p = &all.nav;
    let dev = device(ctx) as usize;
    let mut out = Nav { orbit: Vec2::ZERO, pan: Vec2::ZERO, zoom: 1.0, at: None, zoom_mid: 1.0, dragging: false, upright: p.upright };
    let flat = matches!(view, View::Flat { .. });
    let (smooth, raw, pinch, mods, pointer) = ui.input(|i| (i.smooth_scroll_delta, i.raw_scroll_delta, i.zoom_delta(), i.modifiers, i.pointer.clone()));
    if let Some(hp) = resp.hover_pos() {
        out.zoom = pinch;
        out.at = p.zoom_at_pointer.then_some(hp);
        // ⌘ and ⌃ + scroll are in `pinch` already
        let raw = if mods.command || mods.ctrl { Vec2::ZERO } else { raw };
        let mut by = if dev == 0 && !p.smooth_wheel { raw } else { smooth };
        if dev == 0 {
            by /= p.list_speed;
        }
        if scrolls && by != Vec2::ZERO {
            let col = if mods.shift { 1 } else { 2 * usize::from(mods.alt) };
            let what = p.scroll[dev][col];
            match what {
                Move::Off => {}
                Move::Zoom => {
                    // ⇧ turns a wheel's motion sideways
                    let d = if mods.shift && by.y == 0.0 { by.x } else { by.y };
                    out.zoom *= (d * 0.0025 * p.zoom_speed[dev] * if p.flip_zoom[dev] { -1.0 } else { 1.0 }).exp();
                }
                Move::Orbit | Move::Pan => {
                    let by = by * if p.flip_move[dev] { -1.0 } else { 1.0 };
                    if view == (View::Flat { follows: true }) {
                        out.pan += by * p.pan_speed;
                    } else if flat || what == Move::Pan {
                        out.pan -= by * p.pan_speed;
                    } else {
                        out.orbit -= p.turn(by);
                    }
                }
            }
        }
    }
    let row = if pointer.middle_down() {
        Some(0)
    } else if pointer.secondary_down() {
        Some(1)
    } else if pointer.primary_down() && (mods.alt || view == (View::Space { left: true })) {
        Some(2)
    } else {
        None
    };
    if let Some(row) = row.filter(|r| resp.dragged() && !(flat && *r == 2)) {
        out.dragging = true;
        let col = if mods.shift {
            1
        } else if mods.ctrl {
            2
        } else if mods.alt && row != 2 {
            3
        } else {
            0
        };
        let d = pointer.delta();
        match p.drag[row][col] {
            Move::Off => {}
            Move::Zoom => out.zoom_mid = (-d.y * 0.01 * p.zoom_speed[0]).exp(),
            Move::Orbit if !flat => out.orbit += p.turn(d),
            Move::Orbit | Move::Pan => out.pan += d * p.pan_speed,
        }
    }
    if resp.double_clicked_by(egui::PointerButton::Middle) {
        if let Some(a) = Act::from_id(&all.middle_double) {
            ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Act>>(asked_id()).push(a));
            ctx.request_repaint();
        }
    }
    out
}

impl NavPrefs {
    fn turn(&self, d: Vec2) -> Vec2 {
        egui::vec2(if self.flip_x { -d.x } else { d.x }, if self.flip_y { -d.y } else { d.y }) * self.orbit_speed
    }
}

impl Nav {
    /// Moves a 3D camera whose view fills `rect`.
    pub fn apply(&self, cam: &mut Camera, rect: Rect) {
        let size = (rect.width().max(1.0), rect.height().max(1.0));
        let mid = (size.0 / 2.0, size.1 / 2.0);
        if self.zoom != 1.0 {
            cam.zoom_at(1.0 / f64::from(self.zoom), self.at.map_or(mid, |p| (p.x - rect.min.x, p.y - rect.min.y)), size);
        }
        if self.zoom_mid != 1.0 {
            cam.zoom_at(1.0 / f64::from(self.zoom_mid), mid, size);
        }
        if self.pan != Vec2::ZERO {
            cam.pan(self.pan.x, self.pan.y, size.1);
        }
        if self.orbit != Vec2::ZERO {
            if self.upright {
                cam.orbit_upright(self.orbit.x, self.orbit.y);
            } else {
                cam.orbit(self.orbit.x, self.orbit.y);
            }
        }
    }

    /// For flat views: the points the content moves by, and the magnification with its centre.
    pub fn flat(&self, rect: Rect) -> (Vec2, f32, Pos2) {
        if self.zoom_mid != 1.0 {
            (self.pan, self.zoom_mid, rect.center())
        } else {
            (self.pan, self.zoom, self.at.unwrap_or(rect.center()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, Modifiers, PointerButton, RawInput, Sense};

    /// Runs `frames` of events over a 400 x 300 view and adds up what they do.
    fn drive(p: &NavPrefs, view: View, mods: Modifiers, frames: Vec<Vec<Event>>) -> (Nav, egui::Context) {
        let ctx = egui::Context::default();
        publish(&ctx, Arc::new(InputPrefs { nav: p.clone(), ..Default::default() }));
        let mut sum: Option<Nav> = None;
        for (i, events) in std::iter::once(vec![Event::PointerMoved(pos2(100.0, 100.0))]).chain(frames).enumerate() {
            let mut raw =
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), time: Some(i as f64 * 0.05), modifiers: mods, events, ..Default::default() };
            prepare(&ctx, &mut raw, p);
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let (_, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                    let n = read(ui, &resp, view, true);
                    sum = Some(match sum {
                        None => n,
                        Some(s) => {
                            Nav { orbit: s.orbit + n.orbit, pan: s.pan + n.pan, zoom: s.zoom * n.zoom, zoom_mid: s.zoom_mid * n.zoom_mid, dragging: s.dragging || n.dragging, ..n }
                        }
                    });
                });
            });
        }
        (sum.unwrap(), ctx)
    }

    fn drag(button: PointerButton, mods: Modifiers) -> Vec<Vec<Event>> {
        let b = |pos, pressed| Event::PointerButton { pos, button, pressed, modifiers: mods };
        vec![vec![b(pos2(100.0, 100.0), true)], vec![Event::PointerMoved(pos2(120.0, 100.0))], vec![Event::PointerMoved(pos2(140.0, 110.0))], vec![b(pos2(140.0, 110.0), false)]]
    }

    fn scroll(unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) -> Vec<Vec<Event>> {
        std::iter::once(vec![Event::MouseWheel { unit, delta, modifiers }]).chain((0..20).map(|_| vec![])).collect()
    }

    const SPACE: View = View::Space { left: false };

    #[test]
    fn standard_buttons() {
        let p = NavPrefs::default();
        for b in [PointerButton::Middle, PointerButton::Secondary] {
            let n = drive(&p, SPACE, Modifiers::NONE, drag(b, Modifiers::NONE)).0;
            assert!(n.orbit.x > 0.0 && n.pan == Vec2::ZERO && n.dragging);
            let n = drive(&p, SPACE, Modifiers::SHIFT, drag(b, Modifiers::SHIFT)).0;
            assert!(n.pan.x > 0.0 && n.orbit == Vec2::ZERO);
            let n = drive(&p, SPACE, Modifiers::CTRL, drag(b, Modifiers::CTRL)).0;
            assert!(n.zoom_mid < 1.0 && n.orbit == Vec2::ZERO);
            assert!(drive(&p, View::Flat { follows: true }, Modifiers::NONE, drag(b, Modifiers::NONE)).0.pan.x > 0.0);
        }
        // the left button selects, unless ⌥ is held or the view has nothing to select
        let left = |v, m| drive(&p, v, m, drag(PointerButton::Primary, m)).0;
        assert!(!left(SPACE, Modifiers::NONE).dragging);
        assert!(left(SPACE, Modifiers::ALT).orbit.x > 0.0);
        assert!(left(View::Space { left: true }, Modifiers::NONE).orbit.x > 0.0);
        assert!(!left(View::Flat { follows: true }, Modifiers::ALT).dragging);
    }

    #[test]
    fn own_buttons_and_speeds() {
        let mut p = NavPrefs::default();
        let base = drive(&p, SPACE, Modifiers::NONE, drag(PointerButton::Middle, Modifiers::NONE)).0;
        p.orbit_speed = 2.0;
        p.flip_x = true;
        let n = drive(&p, SPACE, Modifiers::NONE, drag(PointerButton::Middle, Modifiers::NONE)).0;
        assert_eq!(n.orbit, vec2(-2.0 * base.orbit.x, 2.0 * base.orbit.y));
        p.drag[1][0] = Move::Off;
        let n = drive(&p, SPACE, Modifiers::NONE, drag(PointerButton::Secondary, Modifiers::NONE)).0;
        assert!(n.orbit == Vec2::ZERO && n.pan == Vec2::ZERO && n.zoom_mid == 1.0);
    }

    #[test]
    fn wheel_and_trackpad_have_their_own_settings() {
        let mut p = NavPrefs::default();
        p.scroll[1][0] = Move::Orbit;
        let wheel = drive(&p, SPACE, Modifiers::NONE, scroll(MouseWheelUnit::Line, vec2(0.0, 1.0), Modifiers::NONE)).0;
        assert!(wheel.zoom > 1.05 && wheel.orbit == Vec2::ZERO);
        let pad = drive(&p, SPACE, Modifiers::NONE, scroll(MouseWheelUnit::Point, vec2(3.0, 5.0), Modifiers::NONE)).0;
        assert!(pad.zoom == 1.0 && pad.orbit == vec2(-3.0, -5.0));
        // a faster list scrolls lists, not the view
        p.list_speed = 3.0;
        let fast = drive(&p, SPACE, Modifiers::NONE, scroll(MouseWheelUnit::Line, vec2(0.0, 1.0), Modifiers::NONE)).0;
        assert!((fast.zoom / wheel.zoom - 1.0).abs() < 0.01, "{} {}", fast.zoom, wheel.zoom);
        p.flip_zoom[0] = true;
        assert!(drive(&p, SPACE, Modifiers::NONE, scroll(MouseWheelUnit::Line, vec2(0.0, 1.0), Modifiers::NONE)).0.zoom < 1.0);
    }

    #[test]
    fn two_fingers_with_shift_move_both_ways() {
        let n = drive(&NavPrefs::default(), SPACE, Modifiers::SHIFT, scroll(MouseWheelUnit::Point, vec2(3.0, 5.0), Modifiers::SHIFT)).0;
        assert_eq!(n.pan, vec2(-3.0, -5.0));
    }

    #[test]
    fn pinch_can_be_switched_off() {
        let mut p = NavPrefs::default();
        let z = |p: &NavPrefs| drive(p, SPACE, Modifiers::NONE, vec![vec![Event::Zoom(1.2)]]).0.zoom;
        assert!((z(&p) - 1.2).abs() < 1e-4);
        p.pinch_speed = 2.0;
        assert!((z(&p) - 1.44).abs() < 1e-4);
        p.pinch = false;
        assert_eq!(z(&p), 1.0);
    }

    #[test]
    fn middle_double_click_asks_for_its_command() {
        let b = |pressed| Event::PointerButton { pos: pos2(100.0, 100.0), button: PointerButton::Middle, pressed, modifiers: Modifiers::NONE };
        let (_, ctx) = drive(&NavPrefs::default(), SPACE, Modifiers::NONE, vec![vec![b(true)], vec![b(false)], vec![b(true)], vec![b(false)]]);
        assert_eq!(take_asked(&ctx), vec![Act::Fit]);
        assert!(take_asked(&ctx).is_empty());
    }

    #[test]
    fn upright_turning_keeps_the_horizon() {
        let mut cam = Camera::default();
        for i in 0..40 {
            cam.orbit_upright(17.0 - i as f32, 3.0);
        }
        assert!(cam.right().y.abs() < 1e-9, "{:?}", cam.right());
    }

    #[test]
    fn settings_survive_and_are_checked() {
        let mut p = InputPrefs::default();
        p.nav.set_preset(3);
        p.nav.zoom_speed[1] = 2.5;
        p.side_back.clear();
        let back = InputPrefs::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        assert_eq!((back.nav.preset(), back.options().side_back), (Some(3), None));
        // a file of another version: missing entries are the defaults, wild ones are limited
        let odd = InputPrefs::from_json(r#"{"nav":{"orbit_speed":900.0,"new_thing":1}}"#).unwrap();
        assert_eq!((odd.nav.orbit_speed, odd.nav.preset(), odd.single_keys), (4.0, Some(0), true));
        for (i, a) in PRESETS.iter().enumerate() {
            assert!(!PRESETS[..i].iter().any(|b| b.1 == a.1 && b.2 == a.2), "{}", a.0);
        }
    }
}
