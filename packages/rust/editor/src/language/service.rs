//! Giữ các server đang chạy, gửi văn bản của tab cho chúng và giữ lỗi, gợi ý nhận về.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::completion::domain::Completion;
use crate::completion::domain::local::{Names, local};
use crate::document::domain::text::{Document, Pos};
use crate::engine::LanguageServer;
use crate::file_view::domain::LanguageTable;
use crate::language::domain::{Action, Diagnostic, Event, Family, FileEdit, Progress, Target, TextEdit, family_in, inside};

/// Chờ từ lần gõ cuối tới lúc gửi văn bản.
const DELAY: Duration = Duration::from_millis(300);

struct Sent {
    revision: u64,
    modified: bool,
    seen: u64,
    since: Instant,
}

struct Server {
    link: Box<dyn LanguageServer>,
    files: BTreeMap<PathBuf, Sent>,
}

/// Câu hỏi gợi ý đang chờ, cùng phiên bản các tab lúc hỏi.
struct Asked {
    family: Family,
    revisions: BTreeMap<PathBuf, u64>,
}

/// Việc app phải làm sau một lượt.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Khai báo để nhảy tới. Rỗng là không tìm thấy.
    Jump(Vec<Target>),
    /// Khai báo chỉ có trong thư viện đi kèm server.
    Library,
    Apply(Vec<FileEdit>),
    Refused,
    Stopped(Family, String),
}

/// Một việc nền đang chạy của server. Mục `percent` và `message` chưa có thì là `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub family: Family,
    pub title: String,
    pub message: Option<String>,
    pub percent: Option<u32>,
}

#[derive(Default)]
pub struct Languages {
    /// Bảng ngôn ngữ của app: quyết định file nào có server nào.
    table: Rc<LanguageTable>,
    servers: BTreeMap<Family, Server>,
    diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
    /// Việc nền đang chạy, theo (server, mã việc).
    tasks: BTreeMap<(Family, String), Task>,
    actions: Option<Vec<Action>>,
    asked: Option<Asked>,
    /// Gợi ý khi gõ đã về nhưng chưa ai lấy: các mục, và danh sách có còn thiếu không.
    completions: Option<(Vec<Completion>, bool)>,
    import: Option<Vec<TextEdit>>,
    /// Hàm và class có sẵn của PHP.
    pub names: Names,
}

impl Languages {
    pub fn set_table(&mut self, table: LanguageTable) {
        self.table = Rc::new(table);
    }

    pub fn family_of(&self, path: &Path) -> Option<Family> {
        family_in(&self.table, path)
    }

    pub fn running(&self, family: Family) -> bool {
        self.servers.contains_key(&family)
    }

    pub fn start(&mut self, family: Family, link: Box<dyn LanguageServer>) {
        self.servers.insert(family, Server { link, files: BTreeMap::new() });
    }

    /// Dừng server và bỏ mọi thứ nó đã gửi.
    pub fn stop(&mut self, family: Family) {
        self.tasks.retain(|(owner, _), _| *owner != family);
        if self.servers.remove(&family).is_some() {
            let table = Rc::clone(&self.table);
            self.diagnostics.retain(|path, _| family_in(&table, path) != Some(family));
        }
        if self.asked.as_ref().is_some_and(|asked| asked.family == family) {
            self.asked = None;
            self.actions = None;
        }
    }

    pub fn stop_all(&mut self) {
        Family::ALL.into_iter().for_each(|family| self.stop(family));
    }

    /// Việc nền đang chạy của mọi server.
    pub fn tasks(&self) -> Vec<&Task> {
        self.tasks.values().collect()
    }

    pub fn diagnostics(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// Số lỗi và số cảnh báo của mọi file có chẩn đoán, dùng cho explorer.
    pub fn problem_counts(&self) -> Vec<(PathBuf, usize, usize)> {
        self.diagnostics
            .iter()
            .map(|(path, items)| {
                let errors = items.iter().filter(|item| item.error).count();
                (path.clone(), errors, items.len() - errors)
            })
            .filter(|(_, errors, warnings)| *errors > 0 || *warnings > 0)
            .collect()
    }

    /// Gợi ý đã về chưa. `None` là còn chờ.
    pub fn actions(&self) -> Option<&[Action]> {
        self.actions.as_deref()
    }

    /// Đưa server về đúng các tab đang mở. Trả thời gian còn phải chờ trước lần gửi kế.
    pub fn sync(&mut self, documents: &[(&Path, &Document)], now: Instant) -> Option<Duration> {
        let mut wait = None;
        let table = Rc::clone(&self.table);
        for (family, server) in &mut self.servers {
            let open = || documents.iter().filter(|(path, _)| family_in(&table, path) == Some(*family));
            let gone: Vec<PathBuf> =
                server.files.keys().filter(|file| !open().any(|(path, _)| path == file)).cloned().collect();
            for path in gone {
                server.files.remove(&path);
                // Đóng tab không xóa lỗi: server vẫn báo lỗi của file ngoài tab (ADR 0021). Lỗi chỉ bỏ khi server dừng,
                // hoặc khi server gửi lại danh sách rỗng cho file đó.
                server.link.close(&path);
            }
            for &(path, document) in open() {
                let revision = document.revision();
                let modified = document.is_modified();
                let Some(sent) = server.files.get_mut(path) else {
                    server.link.open(path, &document.to_text());
                    server.files.insert(path.to_path_buf(), Sent { revision, modified, seen: revision, since: now });
                    continue;
                };
                if sent.seen != revision {
                    (sent.seen, sent.since) = (revision, now);
                }
                // Vừa lưu: gửi ngay văn bản rồi báo đã lưu.
                let saved = sent.modified && !modified;
                sent.modified = modified;
                if sent.revision != revision {
                    let waited = now.saturating_duration_since(sent.since);
                    if waited >= DELAY || saved {
                        server.link.change(path, &document.to_text());
                        sent.revision = revision;
                    } else {
                        wait = Some(wait.map_or(DELAY - waited, |old: Duration| old.min(DELAY - waited)));
                    }
                }
                if saved {
                    server.link.save(path);
                }
            }
        }
        wait
    }

    /// Hỏi gợi ý tại `at`. Gửi văn bản mới nhất trước. `false` nếu chưa có server cho file này.
    /// Hỏi khai báo của ký hiệu tại `at`. `false` khi file không có server đang chạy.
    pub fn define(&mut self, documents: &[(&Path, &Document)], path: &Path, at: Pos) -> bool {
        let Some(family) = family_in(&self.table, path) else {
            return false;
        };
        let Some(server) = self.servers.get_mut(&family) else {
            return false;
        };
        sync(server, documents);
        server.link.define(path, at);
        true
    }

    pub fn ask(&mut self, documents: &[(&Path, &Document)], path: &Path, at: Pos) -> bool {
        let Some(family) = family_in(&self.table, path) else {
            return false;
        };
        let Some(server) = self.servers.get_mut(&family) else {
            return false;
        };
        sync(server, documents);
        let here: Vec<Diagnostic> = self
            .diagnostics
            .get(path)
            .into_iter()
            .flatten()
            .filter(|found| found.start.line <= at.line && at.line <= found.end.line)
            .cloned()
            .collect();
        self.actions = None;
        let revisions = documents.iter().map(|(file, document)| (file.to_path_buf(), document.revision())).collect();
        self.asked = Some(Asked { family, revisions });
        server.link.actions(path, at, &here);
        true
    }

    /// Hỏi các tên có thể gõ tại `at`. Gửi văn bản mới nhất trước. `false` khi file không có server đang chạy.
    pub fn complete(&mut self, documents: &[(&Path, &Document)], path: &Path, at: Pos, sign: Option<char>) -> bool {
        self.completions = None;
        let Some(server) = family_in(&self.table, path).and_then(|family| self.servers.get_mut(&family)) else {
            return false;
        };
        sync(server, documents);
        server.link.complete(path, at, sign);
        true
    }

    /// Hỏi dòng import của mục `id`. Hỏi trước khi gửi văn bản mới, vì server tính theo văn bản lúc nó đưa ra mục đó.
    pub fn resolve_completion(&mut self, path: &Path, id: u64) {
        self.import = None;
        if let Some(server) = family_in(&self.table, path).and_then(|family| self.servers.get_mut(&family)) {
            server.link.resolve_completion(path, id);
        }
    }

    pub fn triggers(&self, path: &Path) -> &[char] {
        family_in(&self.table, path).and_then(|family| self.servers.get(&family)).map_or(&[], |server| server.link.triggers())
    }

    /// Gợi ý app tự biết cho file này. Không có server thì gồm cả tên trong file.
    pub fn local_completions(&self, document: &Document, path: &Path, at: Pos) -> Vec<Completion> {
        family_in(&self.table, path)
            .map_or_else(Vec::new, |family| local(family, &self.names, document, at, !self.servers.contains_key(&family)))
    }

    pub fn take_completions(&mut self) -> Option<(Vec<Completion>, bool)> {
        self.completions.take()
    }

    pub fn take_import(&mut self) -> Option<Vec<TextEdit>> {
        self.import.take()
    }

    /// Người dùng chọn một gợi ý.
    pub fn choose(&mut self, id: u64) {
        if let Some(asked) = &self.asked
            && let Some(server) = self.servers.get_mut(&asked.family)
        {
            server.link.run(id);
        }
    }

    /// Ghi việc nền. Báo cáo không có mục nào thì giữ mục cũ. Báo cáo của việc chưa bắt đầu thì bỏ.
    fn progress(&mut self, family: Family, progress: Progress) {
        match progress {
            Progress::Begin { token, title, percent } => {
                self.tasks.insert((family, token), Task { family, title, message: None, percent });
            }
            Progress::Report { token, message, percent } => {
                if let Some(task) = self.tasks.get_mut(&(family, token)) {
                    if message.is_some() {
                        task.message = message;
                    }
                    if percent.is_some() {
                        task.percent = percent;
                    }
                }
            }
            Progress::End { token } => {
                self.tasks.remove(&(family, token));
            }
        }
    }

    /// Nhận tin từ các server. Bản sửa chỉ được giữ khi mọi file nằm trong `root` và chưa đổi từ lúc hỏi.
    pub fn poll(&mut self, root: &Path, documents: &[(&Path, &Document)]) -> Vec<Outcome> {
        let events: Vec<(Family, Event)> = self
            .servers
            .iter_mut()
            .flat_map(|(family, server)| server.link.poll().into_iter().map(move |event| (*family, event)))
            .collect();
        let mut outcomes = Vec::new();
        for (family, event) in events {
            let asked = self.asked.as_ref().filter(|asked| asked.family == family);
            match event {
                Event::Diagnostics { path, items } => {
                    self.diagnostics.insert(path, items);
                }
                Event::Progress(progress) => self.progress(family, progress),
                Event::Definition(targets) => outcomes.push(Outcome::Jump(targets)),
                Event::Library => outcomes.push(Outcome::Library),
                Event::Actions(actions) if asked.is_some() => self.actions = Some(actions),
                Event::Actions(_) => {}
                Event::Completions { items, incomplete } => self.completions = Some((items, incomplete)),
                Event::Import(edits) => self.import = Some(edits),
                Event::Edit(files) => {
                    let Some(asked) = asked else {
                        outcomes.push(Outcome::Refused);
                        continue;
                    };
                    let fresh = files.iter().all(|file| {
                        let now = documents.iter().find(|(path, _)| *path == file.path);
                        inside(root, &file.path)
                            && now.is_none_or(|(_, document)| asked.revisions.get(&file.path) == Some(&document.revision()))
                    });
                    self.asked = None;
                    outcomes.push(if fresh { Outcome::Apply(files) } else { Outcome::Refused });
                }
                Event::Refused => outcomes.push(Outcome::Refused),
                Event::Stopped(reason) => {
                    self.stop(family);
                    outcomes.push(Outcome::Stopped(family, reason));
                }
            }
        }
        outcomes
    }
}

/// Gửi cho server những văn bản đã đổi từ lần gửi trước.
fn sync(server: &mut Server, documents: &[(&Path, &Document)]) {
    for &(file, document) in documents {
        if let Some(sent) = server.files.get_mut(file)
            && sent.revision != document.revision()
        {
            server.link.change(file, &document.to_text());
            sent.revision = document.revision();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[derive(Default)]
    struct Log {
        calls: Vec<String>,
        events: Vec<Event>,
    }

    struct Fake(Rc<RefCell<Log>>);

    impl LanguageServer for Fake {
        fn define(&mut self, _: &Path, _: Pos) {
            self.0.borrow_mut().calls.push("define".into());
        }
        fn open(&mut self, path: &Path, _: &str) {
            self.0.borrow_mut().calls.push(format!("open {}", path.display()));
        }
        fn change(&mut self, _: &Path, text: &str) {
            self.0.borrow_mut().calls.push(format!("change {text}"));
        }
        fn save(&mut self, _: &Path) {
            self.0.borrow_mut().calls.push("save".into());
        }
        fn close(&mut self, _: &Path) {
            self.0.borrow_mut().calls.push("close".into());
        }
        fn actions(&mut self, _: &Path, _: Pos, diagnostics: &[Diagnostic]) {
            self.0.borrow_mut().calls.push(format!("actions {}", diagnostics.len()));
        }
        fn complete(&mut self, _: &Path, at: Pos, _: Option<char>) {
            self.0.borrow_mut().calls.push(format!("complete {}", at.col));
        }
        fn resolve_completion(&mut self, _: &Path, id: u64) {
            self.0.borrow_mut().calls.push(format!("resolve {id}"));
        }
        fn triggers(&self) -> &[char] {
            &['.']
        }
        fn run(&mut self, id: u64) {
            self.0.borrow_mut().calls.push(format!("run {id}"));
        }
        fn poll(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }
    }

    fn started() -> (Languages, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        let mut languages = Languages::default();
        languages.set_table(LanguageTable::new(vec![crate::file_view::domain::Language {
            id: "rust".into(),
            extensions: vec!["rs".into()],
            family: "rust".into(),
            ..Default::default()
        }]));
        languages.start(Family::Rust, Box::new(Fake(Rc::clone(&log))));
        (languages, log)
    }

    fn calls(log: &Rc<RefCell<Log>>) -> Vec<String> {
        std::mem::take(&mut log.borrow_mut().calls)
    }

    #[test]
    fn text_is_sent_on_open_then_after_a_pause_and_closed_with_the_tab() {
        let (mut languages, log) = started();
        let path = Path::new("/w/a.rs");
        let mut document = Document::parse("x");
        let start = Instant::now();
        languages.sync(&[(path, &document), (Path::new("/w/n.md"), &document)], start);
        assert_eq!(calls(&log), ["open /w/a.rs"]);
        document.insert_char('y');
        assert!(languages.sync(&[(path, &document)], start).is_some());
        assert!(calls(&log).is_empty());
        languages.sync(&[(path, &document)], start + DELAY);
        assert_eq!(calls(&log), ["change yx"]);
        document.mark_saved();
        languages.sync(&[(path, &document)], start + DELAY);
        assert_eq!(calls(&log), ["save"]);
        languages.sync(&[], start + DELAY);
        assert_eq!(calls(&log), ["close"]);
    }

    #[test]
    fn a_fix_is_refused_when_the_text_changed_or_the_file_is_outside() {
        let (mut languages, log) = started();
        let path = Path::new("/w/a.rs");
        let mut document = Document::parse("x");
        languages.sync(&[(path, &document)], Instant::now());
        let edit = |file: &str| {
            let at = Pos::default();
            Event::Edit(vec![FileEdit { path: file.into(), edits: vec![TextEdit { start: at, end: at, text: "u".into() }] }])
        };
        assert!(languages.ask(&[(path, &document)], path, Pos::default()));
        log.borrow_mut().events = vec![edit("/w/a.rs")];
        assert!(matches!(languages.poll(Path::new("/w"), &[(path, &document)]).as_slice(), [Outcome::Apply(_)]));
        // Không hỏi mà server tự gửi bản sửa thì từ chối.
        log.borrow_mut().events = vec![edit("/w/a.rs")];
        assert_eq!(languages.poll(Path::new("/w"), &[(path, &document)]), [Outcome::Refused]);
        languages.ask(&[(path, &document)], path, Pos::default());
        log.borrow_mut().events = vec![edit("/etc/passwd")];
        assert_eq!(languages.poll(Path::new("/w"), &[(path, &document)]), [Outcome::Refused]);
        languages.ask(&[(path, &document)], path, Pos::default());
        document.insert_char('z');
        log.borrow_mut().events = vec![edit("/w/a.rs")];
        assert_eq!(languages.poll(Path::new("/w"), &[(path, &document)]), [Outcome::Refused]);
    }

    #[test]
    fn a_definition_answer_becomes_a_jump_and_a_file_without_a_server_is_not_asked() {
        let (mut languages, log) = started();
        let path = Path::new("/w/a.rs");
        assert!(languages.define(&[], path, Pos { line: 0, col: 3 }));
        assert_eq!(calls(&log), ["define"]);
        assert!(!languages.define(&[], Path::new("/w/notes.md"), Pos::default()), "không có server thì không hỏi");
        let target = crate::language::domain::Target { path: "/w/b.rs".into(), pos: Pos { line: 2, col: 4 } };
        log.borrow_mut().events = vec![Event::Definition(vec![target.clone()])];
        assert_eq!(languages.poll(Path::new("/w"), &[]), vec![Outcome::Jump(vec![target])]);
        log.borrow_mut().events = vec![Event::Definition(vec![])];
        assert_eq!(languages.poll(Path::new("/w"), &[]), vec![Outcome::Jump(vec![])], "không có khai báo cũng phải báo về");
    }

    #[test]
    fn indexing_progress_is_kept_until_its_end_and_a_report_without_fields_keeps_the_old_ones() {
        let (mut languages, log) = started();
        let root = Path::new("/w");
        log.borrow_mut().events = vec![
            Event::Progress(Progress::Begin { token: "idx".into(), title: "Indexing".into(), percent: None }),
            Event::Progress(Progress::Report { token: "idx".into(), message: Some("crate graph".into()), percent: Some(40) }),
            Event::Progress(Progress::Begin { token: "check".into(), title: "Check".into(), percent: None }),
        ];
        languages.poll(root, &[]);
        assert_eq!(languages.tasks().len(), 2);
        let index = languages.tasks().into_iter().find(|task| task.title == "Indexing").unwrap().clone();
        assert_eq!((index.title.as_str(), index.message.as_deref(), index.percent), ("Indexing", Some("crate graph"), Some(40)));
        log.borrow_mut().events = vec![Event::Progress(Progress::Report { token: "idx".into(), message: None, percent: None })];
        languages.poll(root, &[]);
        let index = languages.tasks().into_iter().find(|task| task.title == "Indexing").unwrap().clone();
        assert_eq!((index.message.as_deref(), index.percent), (Some("crate graph"), Some(40)));
        log.borrow_mut().events = vec![Event::Progress(Progress::End { token: "idx".into() })];
        languages.poll(root, &[]);
        assert_eq!(languages.tasks().len(), 1);
        assert_eq!(languages.tasks()[0].title, "Check");
    }

    #[test]
    fn a_report_for_an_unknown_task_is_ignored_and_a_dead_server_takes_its_tasks_away() {
        let (mut languages, log) = started();
        let root = Path::new("/w");
        log.borrow_mut().events = vec![Event::Progress(Progress::Report { token: "ghost".into(), message: None, percent: Some(5) })];
        languages.poll(root, &[]);
        assert!(languages.tasks().is_empty());
        log.borrow_mut().events = vec![Event::Progress(Progress::Begin { token: "idx".into(), title: "Indexing".into(), percent: None })];
        languages.poll(root, &[]);
        assert_eq!(languages.tasks().len(), 1);
        log.borrow_mut().events = vec![Event::Stopped("hết".into())];
        languages.poll(root, &[]);
        assert!(languages.tasks().is_empty(), "server chết thì việc nền của nó mất");
    }

    #[test]
    fn errors_of_a_closed_file_stay_until_the_server_says_otherwise() {
        let (mut languages, log) = started();
        let path = Path::new("/w/a.rs");
        let document = Document::parse("x");
        let start = Instant::now();
        languages.sync(&[(path, &document)], start);
        calls(&log);
        let found = Diagnostic { start: Pos::default(), end: Pos::default(), error: true, message: "m".into(), raw: String::new() };
        log.borrow_mut().events = vec![Event::Diagnostics { path: path.into(), items: vec![found] }];
        languages.poll(Path::new("/w"), &[(path, &document)]);
        languages.sync(&[], start);
        assert_eq!(calls(&log), ["close"]);
        assert_eq!(languages.diagnostics(path).len(), 1, "đóng tab không xóa lỗi");
        assert_eq!(languages.problem_counts(), vec![(path.to_path_buf(), 1, 0)]);
        // Server gửi danh sách rỗng thì lỗi hết.
        log.borrow_mut().events = vec![Event::Diagnostics { path: path.into(), items: vec![] }];
        languages.poll(Path::new("/w"), &[]);
        assert!(languages.diagnostics(path).is_empty());
        assert!(languages.problem_counts().is_empty());
    }

    #[test]
    fn a_dead_server_drops_its_errors() {
        let (mut languages, log) = started();
        let path = Path::new("/w/a.rs");
        let found = Diagnostic { start: Pos::default(), end: Pos::default(), error: true, message: "m".into(), raw: String::new() };
        log.borrow_mut().events = vec![Event::Diagnostics { path: path.into(), items: vec![found] }];
        languages.poll(Path::new("/w"), &[]);
        assert_eq!(languages.diagnostics(path).len(), 1);
        log.borrow_mut().events = vec![Event::Stopped("hết".into())];
        languages.poll(Path::new("/w"), &[]);
        assert!(languages.diagnostics(path).is_empty() && !languages.running(Family::Rust));
    }
}
