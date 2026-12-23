//! Bemaßen im Skizzierer mit echten Eingabe-Frames: Linie, Bemaßung setzen, Wert tippen, Enter.

use eframe::egui::{self, Event, Key, PointerButton, Pos2, Rect};
use freo::app::sketcher::Tool;
use freo::app::{App, Pick};
use freo::kernel::math::*;
use freo::model::features::*;
use freo::sketch::sketch::SkCType;

struct Ui {
    ctx: egui::Context,
    /// whether the window reports the OS focus (macOS does not always)
    focused: bool,
}

impl Ui {
    fn frame(&self, app: &mut App, events: Vec<Event>) {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, focused: self.focused, ..Default::default() };
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| app.viewport_ui(ui));
        });
    }
    fn click(&self, app: &mut App, p: Pos2) {
        self.frame(app, vec![Event::PointerMoved(p)]);
        self.frame(app, vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        self.frame(app, vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        self.frame(app, vec![]);
    }
    fn key(&self, app: &mut App, k: Key) {
        self.frame(app, vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        self.frame(app, vec![Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: Default::default() }]);
    }
}

#[test]
fn typed_dimension_value_is_applied_with_enter() {
    for focused in [true, false] {
        dimension_and_type(focused);
    }
}

fn dimension_and_type(focused: bool) {
    let mut app = App::new(None);
    app.handle_pick(Some(Pick::Plane(TOP_ID)), false);
    app.start_feature(FeatureKind::new_extrude());
    let ui = Ui { ctx: egui::Context::default(), focused };
    ui.frame(&mut app, vec![]);
    ui.frame(&mut app, vec![]);
    let s = app.sketch.as_mut().unwrap();
    s.set_tool(Tool::Line);
    s.click_at(V2::new(-20.0, 10.0));
    s.click_at(V2::new(20.0, 10.0));
    s.end_chain();
    s.set_tool(Tool::Dimension);
    let mid = s.to_screen(V2::new(0.0, 10.0));
    let place = s.to_screen(V2::new(0.0, 25.0));
    ui.click(&mut app, mid);
    ui.click(&mut app, place);
    let dims = |app: &App| app.sketch.as_ref().unwrap().sketch.constraints.iter().filter(|c| !c.weak && c.ty.is_dimension()).map(|c| (c.ty, c.value)).collect::<Vec<(SkCType, f64)>>();
    assert_eq!(dims(&app).len(), 1, "window focus {focused}");
    // type 5, then 5 (one key per frame, as a person types), then Enter
    ui.frame(&mut app, vec![Event::Text("5".into())]);
    ui.frame(&mut app, vec![]);
    ui.frame(&mut app, vec![Event::Text("5".into())]);
    ui.frame(&mut app, vec![]);
    ui.key(&mut app, Key::Enter);
    ui.frame(&mut app, vec![]);
    let d = dims(&app);
    assert!(d.iter().any(|(_, v)| (v - 55.0).abs() < 1e-6), "window focus {focused}: {:?}", d);
}
