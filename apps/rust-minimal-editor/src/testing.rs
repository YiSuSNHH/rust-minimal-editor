//! Dựng app đầy đủ trên một thư mục tạm, để test module qua đúng đường phím và lệnh của app.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{self, Event, PointerButton, Pos2, Rect, pos2};
use editor::Session;

use crate::Gui;
use crate::document::engine::FileStore;
use crate::theme;
use crate::window::domain::{Input, Request};
use crate::window::handler::Sink;
use crate::window::engine::Module;

pub struct App {
    pub gui: Gui,
    pub ctx: egui::Context,
    /// Thư mục của test, có `a.md` (`alpha`) và `b.md` (`beta`).
    pub dir: PathBuf,
}

/// Góc trên trái của đoạn chữ đúng bằng `text` trong khung vừa vẽ.
pub fn text_at(output: &egui::FullOutput, text: &str) -> Option<Pos2> {
    output.shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(shape) if shape.galley.text() == text => Some(shape.pos),
        _ => None,
    })
}

fn temp_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yisus-app-{}-{number}-{tag}", std::process::id()));
    let folder = dir.join("p");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.md"), "alpha\n").unwrap();
    std::fs::write(folder.join("b.md"), "beta\n").unwrap();
    folder
}

/// `/tmp` thường nằm trong RAM: test đạt thì dọn thư mục của nó, test hỏng thì giữ lại để xem.
impl Drop for App {
    fn drop(&mut self) {
        if !std::thread::panicking()
            && let Some(dir) = self.dir.parent().filter(|dir| dir.starts_with(std::env::temp_dir()) && *dir != std::env::temp_dir())
        {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl App {
    fn build(bench: Session<FileStore>, dir: PathBuf, layout: Option<&str>, recent: Vec<PathBuf>) -> Self {
        Self::build_in(bench, dir, layout, recent, None)
    }

    fn build_in(
        bench: Session<FileStore>,
        dir: PathBuf,
        layout: Option<&str>,
        recent: Vec<PathBuf>,
        config: Option<PathBuf>,
    ) -> Self {
        let user = layout.map(|text| {
            let file = dir.with_file_name("layout.json");
            std::fs::write(&file, text).unwrap();
            file
        });
        let (registry, errors) = crate::window::catalog::registry(user.as_deref());
        assert!(errors.is_empty(), "{errors:?}");
        let mut gui = Gui::new(bench, registry, config, None, recent);
        // Test không được mở terminal thật.
        let fake: crate::terminal::Opener = Box::new(|_, _| Ok("giả".into()));
        let terminal = crate::terminal::Terminal::with(std::rc::Rc::clone(&gui.bench), fake);
        gui.shell.install(crate::terminal::NAME, Box::new(terminal));
        let ctx = egui::Context::default();
        theme::install(&ctx, "", 15);
        egui_extras::install_image_loaders(&ctx);
        Self { gui, ctx, dir }
    }

    pub fn folder(tag: &str) -> Self {
        let dir = temp_dir(tag);
        Self::build(Session::folder(FileStore, dir.clone()), dir, None, Vec::new())
    }

    pub fn file(tag: &str, name: &str) -> Self {
        let dir = temp_dir(tag);
        let bench = Session::file(FileStore, dir.clone(), &dir.join(name));
        Self::build(bench, dir, None, Vec::new())
    }

    /// Mở `name` với layout của người dùng.
    pub fn with_layout_file(tag: &str, name: &str, layout: &str) -> Self {
        let dir = temp_dir(tag);
        let bench = Session::file(FileStore, dir.clone(), &dir.join(name));
        Self::build(bench, dir, Some(layout), Vec::new())
    }

    pub fn with_layout(tag: &str, layout: &str) -> Self {
        let dir = temp_dir(tag);
        Self::build(Session::folder(FileStore, dir.clone()), dir, Some(layout), Vec::new())
    }

    /// Mở `a.md` với một thư mục cấu hình riêng.
    pub fn with_config(tag: &str) -> Self {
        Self::configured(tag, None)
    }

    /// Như `folder`, nhưng đã có sẵn `settings.toml`.
    pub fn with_settings_file(tag: &str, text: &str) -> Self {
        Self::configured(tag, Some(text))
    }

    fn configured(tag: &str, settings: Option<&str>) -> Self {
        let dir = temp_dir(tag);
        let config = dir.with_file_name("config");
        std::fs::create_dir_all(&config).unwrap();
        let bench = match settings {
            Some(text) => {
                std::fs::write(config.join("settings.toml"), text).unwrap();
                Session::folder(FileStore, dir.clone())
            }
            None => Session::file(FileStore, dir.clone(), &dir.join("a.md")),
        };
        Self::build_in(bench, dir, None, Vec::new(), Some(config))
    }

    pub fn config_dir(&self) -> PathBuf {
        self.dir.with_file_name("config")
    }

    fn page(&mut self) -> &mut crate::settings::SettingsPage {
        self.gui.shell.module_mut(crate::settings::NAME).expect("trang cài đặt")
    }

    /// Đổi một cài đặt như trang cài đặt làm.
    pub fn set(&mut self, key: &str, value: &str) {
        for request in self.page().set(key, value) {
            self.gui.shell.push(request);
        }
    }

    pub fn setting(&mut self, key: &str) -> String {
        self.page().store.borrow().text(key)
    }

    pub fn move_module(&mut self, module: &str, plug: &str) {
        for request in self.page().move_module(module, plug) {
            self.gui.shell.push(request);
        }
    }

    /// Bấm một tổ hợp phím, ví dụ `ctrl+shift+f`.
    pub fn press(&mut self, keys: &str) {
        let chord = crate::keymap::KeyChord::parse(keys).expect(keys);
        let chord = crate::window::domain::Chord { ctrl: chord.ctrl, alt: chord.alt, shift: chord.shift, key: chord.key };
        // Phải có một phím thật của egui sinh ra đúng tổ hợp này, nếu không người dùng bấm sẽ không có gì.
        let modifiers = egui::Modifiers { ctrl: chord.ctrl, alt: chord.alt, shift: chord.shift, ..Default::default() };
        let real = egui::Key::ALL.iter().any(|key| crate::window::handler::chord_of(*key, modifiers).as_ref() == Some(&chord));
        assert!(real, "{keys}: không phím nào của bàn phím sinh ra tổ hợp này");
        self.gui.shell.chord(chord);
        self.settle();
    }

    /// Thông báo đang hiện, đã viết thành câu.
    pub fn message(&self) -> String {
        self.gui.bench.borrow().notice().map(crate::notice::notice).unwrap_or_default()
    }

    /// Đã nhớ một thư mục khác (có `c.md`). `explorer` sai thì bắt đầu với sidebar đóng.
    pub fn with_recent(tag: &str, explorer: bool) -> Self {
        let dir = temp_dir(tag);
        let other = dir.with_file_name("q");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("c.md"), "c\n").unwrap();
        let recent = vec![other, dir.clone()];
        let mut app = Self::build(Session::folder(FileStore, dir.clone()), dir, None, recent);
        if !explorer {
            app.command("view.explorer");
        }
        app
    }

    pub fn other_folder(&self) -> PathBuf {
        self.dir.with_file_name("q")
    }

    /// Mở một file trong thư mục của test, như bấm vào nó.
    pub fn open(&mut self, name: &str) {
        self.gui.bench.borrow_mut().open_path(self.dir.join(name));
        for request in crate::shared::follow_up(&self.gui.bench) {
            self.gui.shell.push(request);
        }
    }

    /// Làm những việc khung để lại cho app, như đầu mỗi khung hình. Trả các yêu cầu đó.
    fn settle(&mut self) -> Vec<Request> {
        let left = self.gui.shell.outbox.clone();
        self.ctx.begin_pass(egui::RawInput::default());
        self.gui.keys(&self.ctx);
        let _ = self.ctx.end_pass();
        left
    }

    pub fn command(&mut self, name: &'static str) -> Vec<Request> {
        self.gui.shell.run_named(name);
        self.settle()
    }

    pub fn input(&mut self, input: Input) {
        self.gui.shell.input(input);
        self.settle();
    }

    pub fn show(&mut self, name: &str) {
        self.gui.shell.push(Request::Show(name.into()));
    }

    /// Chạy việc nền tới khi xong.
    pub fn scan(&mut self) {
        while self.gui.shell.tick() {}
    }

    pub fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, pos2(900.0, 600.0))),
            events,
            ..Default::default()
        };
        let gui = &mut self.gui;
        self.ctx.run_ui(input, |ui| {
            gui.shell.draw(ui);
        })
    }

    pub fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.draw(vec![Event::PointerMoved(at)]);
        self.draw(vec![button(true)]);
        self.draw(vec![button(false)]);
    }

    /// Kéo từ `from` tới `to` theo từng bước nhỏ, như chuột thật.
    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.drag_with(from, to, Default::default());
    }

    /// Kéo khi đang giữ các phím `modifiers`.
    pub fn drag_with(&mut self, from: Pos2, to: Pos2, modifiers: egui::Modifiers) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.draw(vec![Event::PointerMoved(from)]);
        self.draw(vec![button(from, true)]);
        for step in 1..=20 {
            self.draw(vec![Event::PointerMoved(from + (to - from) * (step as f32 / 20.0))]);
        }
        self.draw(vec![button(to, false)]);
        self.draw(Vec::new());
    }

    pub fn visible(&self, name: &str) -> bool {
        self.gui.shell.visible(name)
    }

    pub fn focus(&self) -> &str {
        &self.gui.shell.focus
    }

    pub fn text(&self) -> String {
        self.gui.bench.borrow().editor().document().to_text()
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.gui.bench.borrow().editor().path().map(PathBuf::from)
    }

    pub fn module<T: Module + 'static>(&self, name: &str) -> &T {
        self.gui.shell.module(name).expect(name)
    }

    /// Đổi tên thư mục đang mở, để lần đọc sau bị lỗi.
    pub fn move_folder_away(&self) {
        std::fs::rename(&self.dir, self.dir.with_file_name("moved")).unwrap();
    }
}
