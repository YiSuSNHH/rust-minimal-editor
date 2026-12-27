//! Lệnh mở terminal ngoài tại thư mục đang mở.

use std::path::Path;

use yisus_core_entity::{Value, Values};

use super::engine;
use crate::shared::Shared;
use crate::window::domain::Request;
use crate::window::engine::Module;

pub const NAME: &str = "terminal";

/// Cách mở terminal. Test thay bằng hàm giả để không chạy chương trình thật.
pub type Opener = Box<dyn Fn(&str, &Path) -> Result<String, String>>;

pub struct Terminal {
    bench: Shared,
    open: Opener,
    /// Cài đặt `preferences.terminal`, trống là tự tìm.
    preferred: String,
}

impl Terminal {
    pub fn new(bench: Shared) -> Self {
        Self::with(bench, Box::new(engine::open))
    }

    pub fn with(bench: Shared, open: Opener) -> Self {
        Self { bench, open, preferred: String::new() }
    }
}

impl Module for Terminal {
    fn configure(&mut self, values: &Values) {
        if let Some(Value::Text(preferred)) = values.get("terminal") {
            self.preferred.clone_from(preferred);
        }
    }

    fn command(&mut self, name: &str) -> Option<Vec<Request>> {
        (name == "terminal.open").then(|| {
            let mut bench = self.bench.borrow_mut();
            bench.other_key();
            if let Err(error) = (self.open)(&self.preferred, bench.root()) {
                bench.report(error);
            }
            Vec::new()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;
    use crate::testing::App;

    #[test]
    fn terminal_opens_in_the_explorer_root() {
        let mut app = App::file("terminal", "a.md");
        let opened: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
        let log = Rc::clone(&opened);
        let fake: Opener = Box::new(move |_, dir| {
            log.borrow_mut().push(dir.to_path_buf());
            Err("không tìm thấy terminal".into())
        });
        app.gui.shell.install(NAME, Box::new(Terminal::with(Rc::clone(&app.gui.bench), fake)));
        app.command("terminal.open");
        assert_eq!(opened.borrow().as_slice(), std::slice::from_ref(&app.dir));
        assert!(app.gui.bench.borrow().notice().is_some(), "lỗi được báo");
    }
}
