//! Gom các báo đổi file rồi mới đọc lại, vì một lần lưu sinh ra nhiều sự kiện.

use crate::i18n::tf;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use editor::ChangeSource;

use crate::shared::Shared;

/// Chờ từ lần báo đầu tiên tới lúc đọc lại, bằng VS Code.
const DELAY: Duration = Duration::from_millis(75);

pub struct Reloader {
    source: Box<dyn ChangeSource>,
    pending: BTreeSet<PathBuf>,
    since: Option<Instant>,
    failed: bool,
}

/// Việc cần làm sau một lượt.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Idle,
    /// Còn chờ; gọi lại sau khoảng này.
    Wait(Duration),
    Reloaded,
}

impl Reloader {
    pub fn new(source: Box<dyn ChangeSource>) -> Self {
        Self { source, pending: BTreeSet::new(), since: None, failed: false }
    }

    pub fn step(&mut self, bench: &Shared, now: Instant) -> Step {
        let files = bench.borrow().open_files();
        if let Err(error) = self.source.follow(&files)
            && !self.failed
        {
            self.failed = true;
            let detail = match error {
                editor::StoreError::Io(error) => error.to_string(),
                other => format!("{other:?}"),
            };
            bench.borrow_mut().report(tf("watch.failed", &[&detail]));
        }
        self.pending.extend(self.source.drain());
        if self.pending.is_empty() {
            return Step::Idle;
        }
        let waited = now.saturating_duration_since(*self.since.get_or_insert(now));
        if waited < DELAY {
            return Step::Wait(DELAY - waited);
        }
        self.since = None;
        let paths: Vec<PathBuf> = std::mem::take(&mut self.pending).into_iter().collect();
        if bench.borrow_mut().reload_changed(&paths) { Step::Reloaded } else { Step::Idle }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use editor::StoreError;

    use super::*;
    use crate::testing::App;
    use crate::window::domain::Input;

    type Reports = Rc<RefCell<Vec<PathBuf>>>;

    struct Fake(Reports);

    impl ChangeSource for Fake {
        fn follow(&mut self, _files: &[PathBuf]) -> Result<(), StoreError> {
            Ok(())
        }
        fn drain(&mut self) -> Vec<PathBuf> {
            std::mem::take(&mut self.0.borrow_mut())
        }
    }

    /// Chương trình khác ghi `text` vào `a.md`, rồi nguồn báo, rồi hết thời gian chờ.
    fn change(app: &mut App, text: &str) -> Step {
        let file = app.dir.join("a.md");
        std::fs::write(&file, text).unwrap();
        let reports: Reports = Rc::new(RefCell::new(vec![file]));
        let mut reloader = Reloader::new(Box::new(Fake(reports)));
        let start = Instant::now();
        assert_eq!(reloader.step(&app.gui.bench, start), Step::Wait(DELAY));
        reloader.step(&app.gui.bench, start + DELAY)
    }

    #[test]
    fn an_unchanged_tab_takes_the_new_content_and_can_undo_it() {
        let mut app = App::file("reload", "a.md");
        app.input(Input::Move { motion: crate::window::domain::Motion::End, extend: false });
        assert_eq!(change(&mut app, "alpha beta\ngamma\n"), Step::Reloaded);
        assert_eq!(app.text(), "alpha beta\ngamma\n");
        assert!(!app.gui.bench.borrow().editor().document().is_modified());
        assert_eq!(app.gui.bench.borrow().editor().document().cursor(), editor::Pos { line: 0, col: 5 });
        app.command("file.save");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::Saved { .. })), "không xung đột");
        app.command("edit.undo");
        assert_eq!(app.text(), "alpha\n");
    }

    #[test]
    fn a_tab_with_unsaved_text_is_left_alone_and_save_still_warns() {
        let mut app = App::file("reload-dirty", "a.md");
        app.input(Input::Text("X".into()));
        assert_eq!(change(&mut app, "from outside\n"), Step::Idle);
        assert_eq!(app.text(), "Xalpha\n");
        app.command("file.save");
        assert!(matches!(app.gui.bench.borrow().notice(), Some(editor::Notice::Conflict)));
        assert_eq!(std::fs::read_to_string(app.dir.join("a.md")).unwrap(), "from outside\n");
    }

    #[test]
    fn a_tab_in_the_background_reloads_too() {
        let mut app = App::file("reload-background", "a.md");
        app.open("b.md");
        assert_eq!(change(&mut app, "new\n"), Step::Reloaded);
        app.command("tab.prev");
        assert_eq!(app.text(), "new\n");
    }
}
