//! App-Design: a click on a card shows that theme, and „Als Standard festlegen“ makes it the one
//! the next start uses.
#![cfg(unix)] // the settings folder can be redirected there

use eframe::egui::{self, pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use freo::app::themes::{shown, Theme};
use freo::app::App;

/// One frame of the Einstellungen window; gives the texts drawn and their centres.
fn frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) -> Vec<(String, Pos2)> {
    fn texts(s: &Shape, out: &mut Vec<(String, Pos2)>) {
        match s {
            Shape::Text(t) => out.push((t.galley.text().to_string(), t.pos + t.galley.rect.center().to_vec2())),
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))), events, ..Default::default() };
    let out = ctx.run(input, |ctx| app.settings_window(ctx));
    let mut found = Vec::new();
    out.shapes.iter().for_each(|s| texts(&s.shape, &mut found));
    found
}

fn click(app: &mut App, ctx: &egui::Context, label: &str) {
    for _ in 0..3 {
        frame(app, ctx, vec![]); // the window finds its place
    }
    let at = frame(app, ctx, vec![]).into_iter().rfind(|(t, _)| t == label).unwrap_or_else(|| panic!("{label} not shown")).1;
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(app, ctx, vec![Event::PointerMoved(at)]);
    frame(app, ctx, vec![button(true)]);
    frame(app, ctx, vec![button(false)]);
    frame(app, ctx, vec![Event::PointerMoved(pos2(1.0, 1.0))]);
}

/// SolidWork as it starts with the settings on disk.
fn start() -> App {
    let mut app = App::new(None);
    app.load_prefs(|_| None);
    app
}

#[test]
fn chosen_standard_is_used_at_the_next_start() {
    // never the settings of the person running the tests
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", home.path());
    std::env::set_var("XDG_DATA_HOME", home.path());
    std::env::remove_var("FREO_DEMO_THEME");
    let ctx = egui::Context::default();

    let mut app = start();
    assert_eq!(shown(), Theme::Original);
    app.open_settings(None);
    click(&mut app, &ctx, "Rot");
    assert_eq!(shown(), Theme::Red, "a click shows the theme at once");
    app.save_prefs();
    start();
    assert_eq!(shown(), Theme::Original, "looking at a theme does not make it the standard");

    click(&mut app, &ctx, "Rot");
    click(&mut app, &ctx, "Als Standard festlegen");
    app.save_prefs();
    let mut app = start();
    assert_eq!(shown(), Theme::Red);

    // and back again
    app.open_settings(None);
    click(&mut app, &ctx, "Original");
    click(&mut app, &ctx, "Als Standard festlegen");
    app.save_prefs();
    start();
    assert_eq!(shown(), Theme::Original);
}
