//! The questions SolidWork asks before it replaces, deletes or closes something. They are
//! dialogs like all others (`dlgkit::Dlg`), so the answer comes a few frames later: whoever asks
//! hands over what happens then, instead of waiting for it.

use super::windows::SaveAnswer;
use super::*;
use eframe::egui;

type Then = Box<dyn FnOnce(&mut App, usize)>;

pub struct Question {
    title: String,
    text: String,
    /// the first one is the default (Enter)
    buttons: &'static [&'static str],
    /// what Esc and ✕ mean
    cancel: usize,
    /// answered with the keyboard in this frame
    key: Option<usize>,
    then: Then,
}

impl App {
    fn question(&mut self, title: &str, text: String, buttons: &'static [&'static str], cancel: usize, then: impl FnOnce(&mut App, usize) + 'static) {
        self.questions.push(Question { title: title.into(), text, buttons, cancel, key: None, then: Box::new(then) });
    }

    /// `buttons` is what is asked for and "Abbrechen"; `then` runs after the first one.
    pub(super) fn ask(&mut self, title: &str, text: impl Into<String>, buttons: &'static [&'static str; 2], then: impl FnOnce(&mut App) + 'static) {
        self.question(title, text.into(), buttons, 1, |app, i| {
            if i == 0 {
                then(app);
            }
        });
    }

    /// Before `path` is overwritten.
    pub(super) fn ask_replace(&mut self, title: &str, path: &std::path::Path, then: impl FnOnce(&mut App) + 'static) {
        self.ask(title, format!("{} existiert bereits. Ersetzen?", path.display()), &["Ersetzen", "Abbrechen"], then);
    }

    /// The same when keeping the file goes on too.
    pub(super) fn ask_replace_or(&mut self, title: &str, text: String, then: impl FnOnce(&mut App, bool) + 'static) {
        self.question(title, text, &["Ersetzen", "Abbrechen"], 1, |app, i| then(app, i == 0));
    }

    /// "Verwerfen" or "Weiter bearbeiten" for unfinished work; `then` runs when it is thrown
    /// away. Keeping the work is the default, so Enter never throws a sketch away.
    pub(super) fn ask_drop_work(&mut self, what: &str, detail: &str, then: impl FnOnce(&mut App) + 'static) {
        self.question("Abbrechen", format!("{} abbrechen?\n\n{}", what, detail), &["Weiter bearbeiten", "Verwerfen"], 0, |app, i| {
            if i == 1 {
                then(app);
            }
        });
    }

    /// Speichern / Nicht speichern / Abbrechen for the unsaved changes of `name`.
    pub(super) fn ask_save(&mut self, name: &str, then: impl FnOnce(&mut App, SaveAnswer) + 'static) {
        self.question("Nicht gespeicherte Änderungen", format!("Änderungen an {} speichern?", name), &["Speichern", "Nicht speichern", "Abbrechen"], 2, |app, i| {
            then(app, [SaveAnswer::Save, SaveAnswer::Discard, SaveAnswer::Cancel][i]);
        });
    }

    /// `then` once the open work may go: at once when it is saved, otherwise when the user has
    /// saved it or given it up.
    pub fn discard_then(&mut self, then: impl FnOnce(&mut App) + 'static) {
        if !self.has_unsaved() {
            return then(self);
        }
        self.ask_save(&self.unsaved_name(), |app, a| match a {
            SaveAnswer::Save => {
                let n = app.questions.len();
                app.save(false);
                // still unsaved when saving failed or needs a file name first: stay here
                app.after_question(n, |app| {
                    if !app.has_unsaved() {
                        then(app);
                    }
                });
            }
            SaveAnswer::Discard => then(app),
            SaveAnswer::Cancel => {}
        });
    }

    /// The same for whatever is behind the Startseite: that is kept in the session.
    pub(super) fn leave_then(&mut self, then: impl FnOnce(&mut App) + 'static) {
        if self.creo.home {
            then(self);
        } else {
            self.discard_then(then);
        }
    }

    /// `then` after the question asked since there were `n`, whatever the answer; at once when
    /// there was none.
    pub(super) fn after_question(&mut self, n: usize, then: impl FnOnce(&mut App) + 'static) {
        let Some(q) = self.questions.get_mut(n) else { return then(self) };
        let first = std::mem::replace(&mut q.then, Box::new(|_, _| {}));
        q.then = Box::new(move |app, i| {
            let n = app.questions.len();
            first(app, i);
            app.after_question(n, then);
        });
    }

    /// Answers the question on screen with its `i`th button.
    pub fn answer(&mut self, i: usize) {
        if !self.questions.is_empty() {
            (self.questions.remove(0).then)(self, i);
        }
    }

    /// The buttons of the question on screen, for tests and demos.
    pub fn question_buttons(&self) -> &'static [&'static str] {
        self.questions.first().map(|q| q.buttons).unwrap_or_default()
    }

    /// The question before closing the window (`close_question_ui`) comes first.
    pub(super) fn question_ui(&mut self, ctx: &egui::Context) {
        if self.close_ask.is_some() {
            return;
        }
        let Some(q) = self.questions.first_mut() else { return };
        let mut hit = q.key.take();
        let open = dlgkit::Dlg::new("question", q.title.clone()).modal().width(420.0).show(ctx, |ui| {
            ui.add(egui::Label::new(&q.text).wrap());
            let row: Vec<(&str, bool)> = q.buttons.iter().map(|b| (*b, true)).collect();
            if let Some(b) = dlgkit::footer(ui, &[], &row) {
                hit = q.buttons.iter().position(|x| *x == b);
            }
        });
        if !open {
            hit = Some(q.cancel);
        }
        if let Some(i) = hit {
            self.answer(i);
            ctx.request_repaint();
        }
    }

    /// While a question is open the keyboard belongs to it and nothing reaches the model.
    pub(super) fn question_keys(&mut self, ctx: &egui::Context) {
        if self.close_ask.is_some() {
            return;
        }
        let Some(q) = self.questions.first_mut() else { return };
        q.key = take_keys(ctx).map(|yes| if yes { 0 } else { q.cancel });
    }
}

/// Takes the keyboard of this frame for a question: Enter (true) or Esc (false).
pub(super) fn take_keys(ctx: &egui::Context) -> Option<bool> {
    ctx.input_mut(|i| {
        let a = if i.key_pressed(egui::Key::Escape) {
            Some(false)
        } else if i.key_pressed(egui::Key::Enter) {
            Some(true)
        } else {
            None
        };
        i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
        a
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unsaved(dir: &std::path::Path) -> App {
        let mut app = App::new(None);
        app.leave_home();
        app.data = demo::bracket();
        app.regenerate(false);
        app.work_dir = dir.to_path_buf();
        app.dirty = true;
        app
    }

    #[test]
    fn unsaved_work_is_only_given_up_on_purpose() {
        let t = tempfile::tempdir().unwrap();
        let mut app = unsaved(t.path());
        let name = app.data.name.clone();
        app.discard_then(|app| app.new_part_named("NEU"));
        assert_eq!(app.question_buttons(), ["Speichern", "Nicht speichern", "Abbrechen"]);
        app.answer(2);
        assert!(app.data.name == name && app.dirty && app.questions.is_empty());
        app.discard_then(|app| app.new_part_named("NEU"));
        app.answer(1);
        assert_eq!(app.data.name, "NEU");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 0);
        // nothing unsaved: no question
        app.discard_then(|app| app.new_part_named("NOCHEINS"));
        assert!(app.questions.is_empty() && app.data.name == "NOCHEINS");
    }

    #[test]
    fn saving_over_a_file_asks_and_then_goes_on() {
        let t = tempfile::tempdir().unwrap();
        let mut app = unsaved(t.path());
        let file = t.path().join(format!("{}.swprt", app.data.name.to_lowercase()));
        std::fs::write(&file, "alt").unwrap();
        // kept: the explorer asks for another name, and the work stays
        app.discard_then(|app| app.new_part_named("NEU"));
        app.answer(0);
        assert_eq!(app.question_buttons(), ["Ersetzen", "Abbrechen"]);
        app.answer(1);
        assert!(app.creo.browser.take().is_some() && app.dirty && app.data.name != "NEU");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "alt");
        // replaced: saved, and what was asked for happens
        app.discard_then(|app| app.new_part_named("NEU"));
        app.answer(0);
        app.answer(0);
        assert!(app.questions.is_empty() && app.data.name == "NEU");
        assert_ne!(std::fs::read_to_string(&file).unwrap(), "alt");
    }

    #[test]
    fn neu_waits_behind_the_question() {
        let t = tempfile::tempdir().unwrap();
        let mut app = unsaved(t.path());
        let n = assembly::NewSpec { kind: assembly::NewKind::Assembly, name: "BG".into(), ..Default::default() };
        assert!(!app.create_new(&n));
        app.new_dialog = Some(assembly::NewDialog::new(assembly::NewKind::Assembly));
        app.answer(2);
        assert!(app.new_dialog.is_some() && !app.in_asm());
        assert!(!app.create_new(&n));
        app.answer(1);
        assert!(app.new_dialog.is_none() && app.in_asm());
    }

    #[test]
    fn enter_keeps_a_sketch() {
        let mut app = App::new(None);
        app.leave_home();
        app.dirty = false;
        app.ask_drop_work("Skizze", "Die Änderungen an dieser Skizze gehen verloren.", |app| app.dirty = true);
        let ctx = egui::Context::default();
        let key = |key| egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() };
        let _ = ctx.run(key(egui::Key::Enter), |ctx| {
            app.question_keys(ctx);
            assert!(!ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))));
            app.question_ui(ctx);
        });
        assert!(app.questions.is_empty() && !app.dirty);
    }
}
