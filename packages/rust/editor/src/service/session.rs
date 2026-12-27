//! Một phiên làm việc: các tab, thư mục đang mở và luật mở, sửa, lưu, đóng, thoát.
//! Không biết phím, cài đặt hay giao diện. Việc cần giao diện làm thì để lại cờ `take_*`.

use crate::file_view::domain::Comment;
use crate::language::domain::FileEdit;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::document::service::auto_save::AutoSave;
use crate::document::service::histories::Histories;
use crate::document::domain::text::{Document, MAX_CARETS, Motion, NextSame, Pos};
use crate::document::service::editor::{Editor, EditorError};
use crate::document::service::tabs::{TabDrop, TabId, Tabs};
use crate::document::{Documents, service::Next};
use crate::engine::{HistoryStore, DirectoryReader, DocumentStore};
use crate::file_view::domain::{Lang, indent_for};
use crate::folder::service::Folder;
use crate::folder_search::service::ProjectMatch;
use crate::notice::domain::Notice;
use crate::pane::domain::PaneId;

/// Việc còn chờ sau khi người dùng quyết định về thay đổi chưa lưu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    /// Đóng tab đang chọn.
    CloseTab,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Discard,
    Cancel,
}

/// Câu hỏi đang chờ người dùng trả lời.
#[derive(Debug)]
pub enum Overlay {
    None,
    Unsaved(Pending),
}

/// Đầu vào không phải lệnh: chữ và phím soạn thảo cố định.
#[derive(Clone, Debug)]
pub enum Input {
    Text(String),
    Paste(String),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Move { motion: Motion, extend: bool },
}

pub struct Session<S: DocumentStore + DirectoryReader> {
    store: S,
    docs: Documents,
    folder: Folder,
    overlay: Overlay,
    /// `Some`: đang hỏi tên file để lưu; bên trong là việc còn chờ sau khi lưu.
    naming: Option<Option<Pending>>,
    /// Vừa cần hỏi tên, vừa cần hỏi về thay đổi, vừa đổi tab, vừa mở file: app đọc rồi xóa.
    ask_name: bool,
    ask_confirm: bool,
    switched: bool,
    opened: bool,
    /// Chữ đang tìm trong file, để vùng văn bản tô các chỗ khớp, và công tắc của lần tìm đó.
    highlight: String,
    highlight_options: crate::folder_search::domain::SearchOptions,
    /// Một thao tác vừa muốn phím trở về văn bản. App đọc rồi xóa.
    focus_editor: bool,
    /// Vừa mở thư mục: app hiện cây thư mục. App đọc rồi xóa.
    show_explorer: bool,
    notice: Option<Notice>,
    overwrite_armed: bool,
    quit: bool,
    /// Dòng vừa chép hoặc cắt khi không chọn gì, để nhận ra nó lúc dán.
    copied_line: Option<String>,
    /// Chỗ trống: buffer chưa có tên mà người dùng chưa tạo. Không hiện thành tab, không nhận chữ,
    /// không ghi phiên. Mở file hoặc Ctrl+N thì thay nó.
    blank: bool,
    /// Bảng ngôn ngữ do app nạp từ registry. Rỗng thì không có ngôn ngữ nào được bình luận.
    languages: crate::file_view::domain::LanguageTable,
    /// Các chỗ đã rời đi khi nhảy tới khai báo; quay lại và đi tới lấy từ hai ngăn này (ADR 0022).
    back: Vec<Place>,
    forward: Vec<Place>,
    auto_save: AutoSave,
    histories: Histories,
}

/// Một chỗ trong file: đường dẫn và con trỏ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub pos: crate::document::domain::text::Pos,
}

impl<S: DocumentStore + DirectoryReader> Session<S> {
    /// Mở một thư mục: buffer trống, cây thư mục hiện sẵn.
    pub fn folder(store: S, root: PathBuf) -> Self {
        let mut session = Self::new(store, root, Editor::untitled());
        session.show_explorer = true;
        session.blank = true;
        session
    }

    /// Đang ở chỗ trống: thanh tab không hiện gì và văn bản không nhận chữ.
    pub fn is_blank(&self) -> bool {
        self.blank
    }

    /// Ctrl+N: tạo tab `Untitled`. Đang ở chỗ trống thì thay nó.
    pub fn new_untitled(&mut self) {
        if self.ready() {
            self.docs.new_untitled(self.blank);
            self.blank = false;
            self.switched = true;
            self.focus_editor = true;
        }
    }

    /// Chỉ còn một tab, chưa có tên, không có chữ: đó là chỗ trống. Gọi sau mỗi lần đóng tab.
    fn settle_blank(&mut self) {
        let tabs = self.docs.tabs();
        self.blank = tabs.len() == 1
            && tabs.active().editor().path().is_none()
            && !tabs.active().editor().document().is_modified();
    }

    /// Mở một file, chưa tồn tại thì là buffer mới gắn sẵn tên. `root` là gốc của explorer.
    /// Không mở được thì mở `root` như một thư mục và báo lỗi.
    pub fn file(store: S, root: PathBuf, path: &Path) -> Self {
        match Editor::open(&store, path) {
            Ok(editor) => Self::new(store, root, editor),
            Err(error) => {
                let mut session = Self::folder(store, root);
                session.notice = Some(Notice::OpenFailed { name: name_of(path), error });
                session
            }
        }
    }

    fn new(store: S, root: PathBuf, editor: Editor) -> Self {
        Self {
            store,
            docs: Documents::new(editor),
            folder: Folder::new(root),
            overlay: Overlay::None,
            naming: None,
            ask_name: false,
            ask_confirm: false,
            switched: false,
            opened: false,
            highlight: String::new(),
            highlight_options: crate::folder_search::domain::SearchOptions::default(),
            focus_editor: false,
            show_explorer: false,
            notice: None,
            overwrite_armed: false,
            quit: false,
            copied_line: None,
            languages: Default::default(),
            blank: false,
            back: Vec::new(),
            forward: Vec::new(),
            auto_save: AutoSave::default(),
            histories: Histories::default(),
        }
    }

    pub fn set_languages(&mut self, languages: crate::file_view::domain::LanguageTable) {
        self.languages = languages;
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    pub fn root(&self) -> &Path {
        self.folder.root()
    }

    /// Tăng khi đổi thư mục hoặc khi app vừa tạo file mới.
    pub fn folder_version(&self) -> u64 {
        self.folder.version()
    }

    pub fn take_focus_editor(&mut self) -> bool {
        std::mem::take(&mut self.focus_editor)
    }

    pub fn take_show_explorer(&mut self) -> bool {
        std::mem::take(&mut self.show_explorer)
    }

    pub fn take_ask_name(&mut self) -> bool {
        std::mem::take(&mut self.ask_name)
    }

    pub fn take_ask_confirm(&mut self) -> bool {
        std::mem::take(&mut self.ask_confirm)
    }

    pub fn take_switched(&mut self) -> bool {
        std::mem::take(&mut self.switched)
    }

    /// Vừa mở một file hoặc thư mục theo yêu cầu, nên văn bản phải được hiện ra.
    pub fn take_opened(&mut self) -> bool {
        std::mem::take(&mut self.opened)
    }

    /// Đang đặt tên hoặc đang hỏi: phải trả lời hộp đó trước.
    pub fn modal(&self) -> bool {
        self.naming.is_some() || matches!(self.overlay, Overlay::Unsaved(_))
    }

    /// Một phím vừa được phần khác nhận: thông báo cũ hết hạn, và lần ghi đè phải xác nhận lại.
    pub fn other_key(&mut self) {
        self.notice = None;
        self.overwrite_armed = false;
    }

    pub fn notify(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }

    /// Báo một lỗi từ bên ngoài, ví dụ file cấu hình hỏng hoặc không ghi được.
    pub fn report(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice::Failed(text.into()));
    }

    pub fn editor(&self) -> &Editor {
        self.docs.active()
    }

    pub fn tabs(&self) -> &Tabs {
        self.docs.tabs()
    }

    fn editor_mut(&mut self) -> &mut Editor {
        self.docs.active_mut()
    }

    pub fn text_mut(&mut self) -> &mut Document {
        self.editor_mut().document_mut()
    }

    /// File của mọi tab đã có tên.
    pub fn open_files(&self) -> Vec<PathBuf> {
        self.docs.tabs().iter().filter_map(|tab| tab.editor().path().map(Path::to_path_buf)).collect()
    }

    /// Các tab đang mở file vừa chuyển từ `from` sang `to` thì đi theo.
    pub fn follow_move(&mut self, from: &Path, to: &Path) {
        self.docs.follow_move(from, to);
    }

    pub fn reload_changed(&mut self, paths: &[PathBuf]) -> bool {
        self.docs.reload_changed(&self.store, paths)
    }

    /// File và văn bản của mọi tab đã có tên.
    pub fn documents(&self) -> Vec<(&Path, &Document)> {
        self.docs.tabs().iter().filter_map(|tab| Some((tab.editor().path()?, tab.editor().document()))).collect()
    }

    /// Áp bản sửa của gợi ý vào các tab, mở thêm tab cho file đang đóng, không ghi đĩa.
    /// Một chỗ không hợp lệ thì không sửa file nào. Trả `false` khi không áp được.
    pub fn apply_file_edits(&mut self, files: &[FileEdit]) -> bool {
        let back = self.editor().path().map(Path::to_path_buf);
        let plain = |file: &FileEdit| {
            let mut edits: Vec<(Pos, Pos, String)> =
                file.edits.iter().map(|edit| (edit.start, edit.end, edit.text.clone())).collect();
            edits.sort_by_key(|(start, _, _)| *start);
            edits
        };
        let mut valid = true;
        for file in files {
            self.open_path(file.path.clone());
            valid &= self.editor().path() == Some(file.path.as_path()) && self.editor().document().can_apply(&plain(file));
        }
        if valid {
            for file in files {
                self.open_path(file.path.clone());
                self.editor_mut().document_mut().apply_edits(&plain(file));
            }
        }
        if let Some(path) = back {
            self.open_path(path);
        }
        valid
    }

    pub fn overlay(&self) -> &Overlay {
        &self.overlay
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    pub fn lang(&self) -> Lang {
        self.docs.lang()
    }

    /// Ctrl+/: bình luận theo loại file của tab. Loại không có cách bình luận thì không làm gì.
    pub fn toggle_comment(&mut self) {
        if self.refuse_read_only() {
            return;
        }
        let comment = crate::file_view::domain::comment_for(&self.languages, self.editor().path());
        let document = self.editor_mut().document_mut();
        match comment {
            Comment::Line(prefix) => {
                document.toggle_comment(&prefix);
            }
            Comment::Block(open, close) => {
                document.toggle_block(&open, &close);
            }
            Comment::None => {}
        }
    }

    /// Tên file đang mở. `None` nếu chưa đặt tên.
    pub fn file_name(&self) -> Option<String> {
        self.editor().path().map(name_of)
    }

    pub fn highlight(&self) -> (&str, crate::folder_search::domain::SearchOptions) {
        (&self.highlight, self.highlight_options)
    }

    pub fn set_highlight(&mut self, query: &str, options: crate::folder_search::domain::SearchOptions) {
        self.highlight = query.into();
        self.highlight_options = options;
    }

    /// Chuẩn bị chạy một lệnh sửa hoặc đổi tab. `false` khi đang có hộp chờ trả lời.
    fn ready(&mut self) -> bool {
        self.overwrite_armed = false;
        if self.modal() {
            return false;
        }
        self.notice = None;
        true
    }

    /// Nhân đôi dòng con trỏ hoặc đoạn đang chọn.
    pub fn duplicate(&mut self) {
        if self.ready() && !self.blank && !self.refuse_read_only() {
            self.text_mut().duplicate();
        }
    }

    /// Chọn thêm chỗ giống tiếp theo. File chỉ đọc vẫn chọn được; đang xem trước thì không.
    pub fn select_next_same(&mut self) {
        if !self.ready() || self.blank {
            return;
        }
        if self.docs.view() == crate::file_view::domain::ViewKind::Preview {
            self.refuse_read_only();
            return;
        }
        self.notice = match self.text_mut().select_next_same() {
            NextSame::Selected => None,
            NextSame::None => Some(Notice::NoMoreSame),
            NextSame::Full => Some(Notice::CaretsFull(MAX_CARETS)),
        };
    }

    pub fn undo(&mut self) {
        if self.ready() && !self.refuse_read_only() {
            self.text_mut().undo();
        }
    }

    pub fn redo(&mut self) {
        if self.ready() && !self.refuse_read_only() {
            self.text_mut().redo();
        }
    }

    /// Nhảy tới `pos` trong `path` và nhớ chỗ cũ để quay lại. Đi tới mới thì bỏ các chỗ đã đi tới trước đó.
    pub fn jump(&mut self, path: PathBuf, pos: crate::document::domain::text::Pos) {
        if let Some(here) = self.place() {
            self.back.push(here);
            self.forward.clear();
        }
        self.go(path, pos);
    }

    /// Quay lại chỗ đã nhảy từ đó. Không còn thì không làm gì.
    pub fn go_back(&mut self) {
        if let Some(target) = self.back.pop() {
            if let Some(here) = self.place() {
                self.forward.push(here);
            }
            self.go(target.path, target.pos);
        }
    }

    /// Đi tới lại chỗ vừa quay lại. Không còn thì không làm gì.
    pub fn go_forward(&mut self) {
        if let Some(target) = self.forward.pop() {
            if let Some(here) = self.place() {
                self.back.push(here);
            }
            self.go(target.path, target.pos);
        }
    }

    /// Chỗ đang đứng: file và con trỏ. Buffer chưa có tên thì không có chỗ.
    fn place(&self) -> Option<Place> {
        let path = self.editor().path()?.to_path_buf();
        Some(Place { path, pos: self.editor().document().cursor() })
    }

    /// Mở `path` và đặt con trỏ, không ghi lịch sử. File nằm ngoài thư mục đang mở thì chỉ đọc (ADR 0022).
    /// Mở không được thì không đổi con trỏ hay cờ chỉ đọc của tab hiện tại.
    fn go(&mut self, path: PathBuf, pos: crate::document::domain::text::Pos) {
        let outside = !crate::language::domain::inside(self.root(), &path);
        self.open_path(path.clone());
        if self.editor().path() == Some(path.as_path()) {
            self.set_read_only(outside);
            self.text_mut().goto(pos);
        }
    }

    /// Chế độ chỉ đọc của tab đang chọn.
    pub fn set_read_only(&mut self, on: bool) {
        self.editor_mut().document_mut().set_read_only(on);
    }

    /// Báo và trả `true` khi tab đang chọn là file chỉ đọc. Lệnh sửa phải dừng.
    fn refuse_read_only(&mut self) -> bool {
        // Đang xem preview thì không sửa, như file chỉ đọc. Lưu vẫn được.
        if self.docs.view() == crate::file_view::domain::ViewKind::Preview {
            self.notice = Some(if self.editor().is_picture() { Notice::PictureOnly } else { Notice::Previewing });
            return true;
        }
        let read_only = self.editor().document().is_read_only();
        if read_only {
            self.notice = Some(Notice::ReadOnly);
        }
        read_only
    }

    /// Cách xem của tab đang chọn.
    pub fn view(&self) -> crate::file_view::domain::ViewKind {
        self.docs.view()
    }

    /// Đổi giữa văn bản và preview của tab đang chọn. Trả `false` nếu file không có preview.
    pub fn toggle_preview(&mut self) -> bool {
        use crate::file_view::domain::ViewKind;
        let next = match self.docs.view() {
            ViewKind::Text => ViewKind::Preview,
            ViewKind::Preview => ViewKind::Text,
        };
        self.docs.active_tab_mut().set_view(next)
    }

    /// Trả chữ cần đưa vào clipboard. Không chọn gì thì lấy cả dòng.
    pub fn copy(&mut self) -> Option<String> {
        if !self.ready() {
            return None;
        }
        let document = self.editor().document();
        let selected = document.selected_text();
        self.copied_line = selected.is_none().then(|| document.line_text());
        selected.or_else(|| self.copied_line.clone())
    }

    /// Trả chữ cần đưa vào clipboard. Không chọn gì thì lấy cả dòng.
    pub fn cut(&mut self) -> Option<String> {
        if !self.ready() || self.refuse_read_only() {
            return None;
        }
        let document = self.text_mut();
        if let Some(selected) = document.cut() {
            self.copied_line = None;
            return Some(selected);
        }
        // Văn bản trống thì không đổi clipboard, nên dòng đã chép trước đó vẫn đúng.
        let line = document.cut_line()?;
        self.copied_line = Some(line.clone());
        Some(line)
    }

    pub fn select_all(&mut self) {
        if self.ready() {
            self.text_mut().select_all();
        }
    }

    /// Bật hoặc tắt tự động lưu.
    pub fn set_auto_save(&mut self, on: bool) {
        self.auto_save.on = on;
    }

    /// Tự động lưu các tab đã ngừng sửa 1 giây, hoặc lưu ngay nếu `all`. Trả thời gian cần gọi lại.
    /// Lưu được thì im lặng; không được thì báo một lần.
    pub fn step_auto_save(&mut self, now: Instant, all: bool) -> Option<Duration> {
        let (wait, failed) = self.docs.auto_save(&mut self.auto_save, &self.store, now, all);
        if let Some((id, error)) = failed {
            let tab = self.docs.tabs().iter().find(|tab| tab.id() == id);
            let name = tab.and_then(|tab| tab.editor().path()).map(name_of).unwrap_or_default();
            self.notice = Some(Notice::AutoSaveStopped { name, error });
        }
        self.keep_histories();
        wait
    }

    /// Nơi cất lịch sử hoàn tác. Các file đang mở lấy lại lịch sử của mình khi `on`.
    pub fn set_histories(&mut self, store: Box<dyn HistoryStore>, on: bool) {
        self.histories.store = Some(store);
        self.set_keep_history(on);
    }

    pub fn set_keep_history(&mut self, on: bool) {
        if std::mem::replace(&mut self.histories.on, on) != on {
            self.docs.restore_histories(&self.histories);
        }
    }

    /// Xóa mọi lịch sử trên đĩa. Tab đang mở vẫn hoàn tác được, và được cất lại ở lần lưu sau nếu còn bật.
    pub fn clear_histories(&mut self) {
        self.notice = self.histories.store.as_ref().map(|store| match store.clear() {
            Ok(count) => Notice::HistoryCleared { count },
            Err(error) => Notice::HistoryFailed(error),
        });
    }

    fn keep_histories(&mut self) {
        if let Some(error) = self.docs.keep_histories(&mut self.histories) {
            self.notice = Some(Notice::HistoryFailed(error));
        }
    }

    /// Lưu tab đang chọn. File bị đổi từ ngoài thì lần gọi ngay sau đó mới ghi đè.
    pub fn save(&mut self) {
        let armed = std::mem::take(&mut self.overwrite_armed);
        if self.modal() || self.blank {
            return;
        }
        self.notice = None;
        self.save_then(armed, None);
    }

    pub fn next_tab(&mut self) {
        if self.ready() {
            let next = self.docs.next_index();
            self.switch_tab(next);
        }
    }

    pub fn prev_tab(&mut self) {
        if self.ready() {
            let prev = self.docs.prev_index();
            self.switch_tab(prev);
        }
    }

    pub fn close_current_tab(&mut self) {
        if self.ready() {
            self.close_active();
        }
    }

    /// Thoát qua phím tắt hoặc nút đóng cửa sổ. Còn thay đổi thì hỏi trước.
    pub fn request_quit(&mut self) {
        self.other_key();
        self.continue_quit();
    }

    /// Trả lời hộp hỏi về thay đổi chưa lưu.
    pub fn choose(&mut self, choice: Choice) {
        let Overlay::Unsaved(pending) = std::mem::replace(&mut self.overlay, Overlay::None) else {
            return;
        };
        self.notice = None;
        match choice {
            Choice::Save => {
                let armed = std::mem::take(&mut self.overwrite_armed);
                self.save_then(armed, Some(pending));
            }
            Choice::Discard => {
                // Bỏ tab đang sửa dở. Thoát thì còn kiểm tra các tab khác.
                self.docs.remove_active();
                self.settle_blank();
                self.focus_editor = true;
                if pending == Pending::Quit {
                    self.continue_quit();
                }
            }
            Choice::Cancel => self.docs.cancel_select(),
        }
    }

    /// Escape ở hộp hỏi: đóng hộp, không làm gì thêm.
    pub fn dismiss_question(&mut self) {
        self.other_key();
        self.overlay = Overlay::None;
    }

    /// Bấm vào tên tab để chọn. Đang có hộp hỏi thì bỏ qua.
    pub fn click_tab(&mut self, index: usize) {
        if !self.modal() {
            self.switch_tab(index);
        }
    }

    /// Bấm vào một ô: ô đó và tab nó đang hiện nhận phím. Ô đang chọn thì không đổi gì.
    pub fn focus_pane(&mut self, pane: PaneId) {
        if self.docs.tabs().active_pane() != pane
            && let Some(index) = self.docs.tabs().shown_in(pane)
        {
            self.click_tab(index);
        }
    }

    /// Thả một tab vào ô khác, hoặc vào ô mới ở cạnh một ô (ADR 0025).
    pub fn move_tab(&mut self, id: TabId, to: TabDrop) {
        if !self.modal() && self.docs.move_tab(id, to) {
            self.switched = true;
            self.focus_editor = true;
        }
    }

    /// Kéo đường chia giữa các ô.
    pub fn resize_split(&mut self, split: usize, ratio: f32) {
        self.docs.resize(split, ratio);
    }

    /// Bấm nút đóng của một tab. Tab đó được chọn trước rồi mới đóng, để hộp hỏi nói đúng file.
    pub fn close_tab(&mut self, index: usize) {
        if !self.modal() && self.docs.activate(index) {
            self.close_active();
        }
    }

    /// Bấm vào văn bản. `extend` khi giữ Shift hoặc đang kéo chuột.
    pub fn click_text(&mut self, pos: Pos, extend: bool) {
        if self.modal() {
            return;
        }
        self.focus_editor = true;
        let document = self.text_mut();
        if extend {
            document.extend_to(pos);
        } else {
            document.goto(pos);
        }
    }

    /// Bôi khối bằng chuột: mỗi dòng một con trỏ với vùng chọn `(neo, con trỏ)`. Phần tử đầu là con trỏ chính.
    pub fn select_block(&mut self, carets: &[(Pos, Pos)]) {
        if self.modal() {
            return;
        }
        self.focus_editor = true;
        self.text_mut().set_carets(carets);
    }

    /// Bấm đúp: chọn cả từ dưới con trỏ.
    pub fn select_word_at(&mut self, pos: Pos) {
        if self.modal() {
            return;
        }
        self.focus_editor = true;
        self.text_mut().select_word(pos);
    }

    /// Mở kết quả tìm và chọn đúng chữ tìm được.
    pub fn open_match(&mut self, found: ProjectMatch) {
        let start = Pos { line: found.line, col: found.start };
        let end = Pos { line: found.line, col: found.end };
        self.docs.select_later(start, end);
        self.open_path(found.path);
    }

    /// File đã mở ở tab nào thì chuyển sang tab đó. Chưa mở thì thêm tab mới, không hỏi về tab cũ.
    pub fn open_path(&mut self, path: PathBuf) {
        self.step_auto_save(Instant::now(), true);
        self.opened = true;
        match self.docs.find(&path) {
            Some(index) => {
                self.switch_tab(index);
                self.docs.apply_select();
            }
            None => self.load(&path),
        }
    }

    fn load(&mut self, path: &Path) {
        let replace = self.blank;
        match self.docs.open(&self.store, path, replace) {
            Ok(()) => {
                self.docs.restore_histories(&self.histories);
                self.blank = false;
                self.switched = true;
                self.focus_editor = true;
            }
            Err(error) => {
                self.notice = Some(Notice::OpenFailed { name: name_of(path), error });
            }
        }
    }

    /// Chọn tab khác. Ô tìm của tab cũ không còn đúng nên bỏ.
    fn switch_tab(&mut self, index: usize) {
        self.step_auto_save(Instant::now(), true);
        if self.docs.activate(index) {
            self.switched = true;
            self.focus_editor = true;
        }
    }

    /// Đóng tab đang chọn. Còn thay đổi thì hỏi trước.
    fn close_active(&mut self) {
        self.step_auto_save(Instant::now(), true);
        match self.docs.close_active() {
            Next::Ask => self.ask(Pending::CloseTab),
            _ => {
                self.settle_blank();
                self.focus_editor = true;
            }
        }
    }

    /// Làm tiếp việc đang chờ sau khi tab hiện tại đã lưu hoặc bỏ thay đổi.
    fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::CloseTab => {
                self.docs.remove_active();
                self.settle_blank();
            }
            Pending::Quit => self.continue_quit(),
        }
        self.focus_editor = true;
    }

    /// Thoát khi không tab nào còn thay đổi. Nếu còn thì chọn tab đó và hỏi.
    fn continue_quit(&mut self) {
        self.step_auto_save(Instant::now(), true);
        match self.docs.quit() {
            Next::Ask => self.ask(Pending::Quit),
            _ => self.quit = true,
        }
    }

    /// Chữ và phím soạn thảo vào văn bản. Thụt lề theo hai giá trị được đưa vào.
    pub fn edit(&mut self, input: Input, indent_width: u8, indent_with_tabs: bool) {
        self.other_key();
        // Chỗ trống không nhận chữ: phải Ctrl+N hoặc mở file trước.
        if self.blank {
            return;
        }
        match self.overlay {
            Overlay::Unsaved(_) => {
                if matches!(input, Input::Escape) {
                    self.overlay = Overlay::None;
                }
                return;
            }
            Overlay::None => {}
        }
        let changes_text = matches!(input, Input::Text(_) | Input::Paste(_) | Input::Enter | Input::Tab | Input::Backspace | Input::Delete);
        if changes_text && self.refuse_read_only() {
            return;
        }
        let indent = indent_for(self.editor().path(), indent_width, indent_with_tabs);
        // Dòng chép khi không chọn gì thì dán thành dòng riêng.
        let whole_line = matches!(&input, Input::Paste(text) if self.copied_line.as_ref() == Some(text))
            && self.editor().document().selection().is_none();
        let document = self.text_mut();
        match input {
            // Từng ký tự một để dấu cách vẫn ngắt nhóm undo khi bộ gõ gửi cả cụm.
            Input::Text(text) => {
                for c in text.chars().filter(|c| !c.is_control()) {
                    document.insert_char(c);
                }
            }
            Input::Paste(text) if whole_line => document.paste_line(&text),
            Input::Paste(text) => document.insert_paste(&text),
            Input::Enter => document.insert_newline(),
            Input::Tab => document.insert_indent(&indent),
            Input::Backspace => document.backspace(),
            Input::Delete => document.delete_forward(),
            Input::Escape => document.goto(document.cursor()),
            Input::Move { motion, extend } => document.move_by(motion, extend),
        }
    }

    fn save_then(&mut self, force: bool, then: Option<Pending>) {
        if self.editor().path().is_none() {
            self.naming = Some(then);
            self.ask_name = true;
            return;
        }
        match self.docs.save(&self.store, force) {
            Ok(()) => {
                self.saved();
                if let Some(pending) = then {
                    self.proceed(pending);
                }
            }
            Err(EditorError::Conflict) => {
                self.overwrite_armed = true;
                self.notice = Some(Notice::Conflict);
            }
            Err(error) => self.notice = Some(Notice::SaveFailed(error)),
        }
    }

    fn saved(&mut self) {
        self.notice = self.file_name().map(|name| Notice::Saved { name });
        self.keep_histories();
    }

    /// Mở hộp hỏi về thay đổi chưa lưu. Hộp đặt tên nếu đang mở thì bị bỏ.
    fn ask(&mut self, pending: Pending) {
        self.naming = None;
        self.ask_name = false;
        self.ask_confirm = true;
        self.overlay = Overlay::Unsaved(pending);
    }

    /// Lưu buffer chưa có tên thành `name`, tính từ thư mục gốc. Trả `true` khi xong.
    /// Tên trùng file có sẵn thì lần gọi ngay sau đó mới ghi đè.
    pub fn save_as(&mut self, name: &str) -> bool {
        let armed = std::mem::take(&mut self.overwrite_armed);
        self.notice = None;
        let Some(then) = self.naming.clone() else {
            return true;
        };
        let typed = name.trim();
        if typed.is_empty() {
            self.notice = Some(Notice::NameMissing);
            return false;
        }
        let path = self.folder.root().join(typed);
        match self.docs.save_as(&self.store, path, armed) {
            Ok(()) => {
                self.naming = None;
                self.folder.touch();
                self.saved();
                if let Some(pending) = then {
                    self.proceed(pending);
                }
                true
            }
            Err(EditorError::Conflict) => {
                self.overwrite_armed = true;
                self.notice = Some(Notice::NameTaken);
                false
            }
            Err(error) => {
                self.notice = Some(Notice::SaveFailed(error));
                false
            }
        }
    }

    /// Bỏ việc đặt tên, cùng việc đóng hoặc thoát đang chờ nó.
    pub fn forget_save_as(&mut self) {
        self.naming = None;
    }

    /// Đổi sang thư mục khác trong cùng cửa sổ. Còn tab có thay đổi thì không đổi, để không mất chữ.
    pub fn open_folder(&mut self, root: PathBuf) {
        self.step_auto_save(Instant::now(), true);
        if self.docs.has_unsaved() {
            self.notice = Some(Notice::FolderBlocked);
            return;
        }
        self.docs.reset(Editor::untitled());
        self.blank = true;
        self.folder.change(root);
        self.opened = true;
        self.show_explorer = true;
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod blank_tests {
    use super::*;
    use crate::engine::{DirectoryReader, DocumentStore, Stamp, StoreError};
    use crate::explorer::domain::Entry;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// Đĩa trong bộ nhớ: có file thì đọc được, không có thì chưa tồn tại.
    #[derive(Default)]
    struct Memory(RefCell<BTreeMap<PathBuf, Vec<u8>>>);

    impl Memory {
        fn with(files: &[(&str, &str)]) -> Self {
            let memory = Self::default();
            for (path, text) in files {
                memory.0.borrow_mut().insert(PathBuf::from(path), text.as_bytes().to_vec());
            }
            memory
        }
    }

    impl DocumentStore for Memory {
        fn stamp(&self, path: &Path) -> Result<Option<Stamp>, StoreError> {
            Ok(self.0.borrow().get(path).map(|bytes| Stamp { device: 0, inode: 0, len: bytes.len() as u64, modified: (0, 0) }))
        }
        fn read(&self, path: &Path) -> Result<Vec<u8>, StoreError> {
            Ok(self.0.borrow().get(path).cloned().unwrap_or_default())
        }
        fn write(&self, path: &Path, bytes: &[u8]) -> Result<Stamp, StoreError> {
            self.0.borrow_mut().insert(path.to_path_buf(), bytes.to_vec());
            Ok(Stamp { device: 0, inode: 0, len: bytes.len() as u64, modified: (0, 0) })
        }
    }

    impl DirectoryReader for Memory {
        fn read_dir(&self, _: &Path) -> Result<Vec<Entry>, StoreError> {
            Ok(Vec::new())
        }
    }

    fn folder() -> Session<Memory> {
        Session::folder(Memory::with(&[("/w/a.md", "alpha\n")]), PathBuf::from("/w"))
    }

    #[test]
    fn a_new_folder_starts_blank_and_refuses_typing() {
        let mut session = folder();
        assert!(session.is_blank());
        session.edit(Input::Text("x".into()), 4, false);
        assert_eq!(session.editor().document().to_text(), "");
        assert!(!session.editor().document().is_modified());
    }

    #[test]
    fn opening_a_file_takes_the_blank_place_instead_of_adding_a_tab() {
        let mut session = folder();
        session.open_path(PathBuf::from("/w/a.md"));
        assert!(!session.is_blank());
        assert_eq!(session.tabs().len(), 1);
        session.open_path(PathBuf::from("/w/b.md"));
        assert_eq!(session.tabs().len(), 2, "sau đó mở file thì thêm tab");
    }

    #[test]
    fn ctrl_n_makes_a_real_untitled_tab_and_typing_works_again() {
        let mut session = folder();
        session.new_untitled();
        assert!(!session.is_blank());
        assert_eq!(session.tabs().len(), 1, "chỗ trống được thay, không thêm tab");
        session.edit(Input::Text("x".into()), 4, false);
        assert_eq!(session.editor().document().to_text(), "x");
        session.new_untitled();
        assert_eq!(session.tabs().len(), 2);
    }

    #[test]
    fn closing_the_last_clean_tab_returns_to_blank() {
        let mut session = folder();
        session.new_untitled();
        session.close_current_tab();
        assert!(session.is_blank());
        assert_eq!(session.tabs().len(), 1);
    }

    #[test]
    fn closing_a_changed_untitled_asks_first_and_then_goes_blank() {
        let mut session = folder();
        session.new_untitled();
        session.edit(Input::Text("x".into()), 4, false);
        session.close_current_tab();
        assert!(matches!(session.overlay(), Overlay::Unsaved(_)));
        assert!(!session.is_blank(), "còn chữ thì chưa về chỗ trống");
        session.choose(Choice::Discard);
        assert!(session.is_blank());
    }

    #[test]
    fn a_blank_place_is_not_saved_and_does_not_block_quitting() {
        let mut session = folder();
        session.save();
        assert!(session.notice().is_none());
        session.request_quit();
        assert!(session.should_quit());
    }

    /// Mọi lệnh sửa và lưu trên file chỉ đọc bị từ chối, kèm lý do; văn bản và đĩa không đổi.
    #[test]
    fn every_change_on_a_read_only_file_is_refused_with_a_reason() {
        let mut session = Session::folder(Memory::with(&[("/w/a.md", "alpha\n")]), PathBuf::from("/w"));
        session.open_path(PathBuf::from("/w/a.md"));
        session.edit(Input::Text("k".into()), 4, false);
        session.set_read_only(true);
        let before = session.editor().document().to_text();
        type Command = Box<dyn Fn(&mut Session<Memory>)>;
        let cases: Vec<(&str, Command)> = vec![
            ("chữ", Box::new(|s: &mut Session<Memory>| s.edit(Input::Text("x".into()), 4, false))),
            ("dán", Box::new(|s: &mut Session<Memory>| s.edit(Input::Paste("x".into()), 4, false))),
            ("xuống dòng", Box::new(|s: &mut Session<Memory>| s.edit(Input::Enter, 4, false))),
            ("xóa lùi", Box::new(|s: &mut Session<Memory>| s.edit(Input::Backspace, 4, false))),
            ("xóa tới", Box::new(|s: &mut Session<Memory>| s.edit(Input::Delete, 4, false))),
            ("cắt", Box::new(|s: &mut Session<Memory>| {
                s.select_all();
                s.cut();
            })),
            ("comment", Box::new(|s: &mut Session<Memory>| s.toggle_comment())),
            ("hoàn tác", Box::new(|s: &mut Session<Memory>| s.undo())),
            ("làm lại", Box::new(|s: &mut Session<Memory>| s.redo())),
        ];
        for (name, command) in cases {
            session.notice = None;
            command(&mut session);
            assert!(matches!(session.notice(), Some(Notice::ReadOnly)), "{name}: phải báo chỉ đọc");
            assert_eq!(session.editor().document().to_text(), before, "{name}: văn bản không đổi");
        }
        session.notice = None;
        session.save();
        assert!(matches!(session.notice(), Some(Notice::SaveFailed(EditorError::ReadOnly))), "lưu bị từ chối");
        assert_eq!(session.store().0.borrow().get(Path::new("/w/a.md")).map(|b| b.to_vec()), Some(b"alpha\n".to_vec()), "đĩa không đổi");
    }

    #[test]
    fn a_jump_opens_the_file_places_the_cursor_and_is_read_only_outside_the_folder() {
        let mut session = Session::folder(Memory::with(&[("/w/a.rs", "fn a() {}\n"), ("/lib/x.rs", "fn x() {}\n")]), PathBuf::from("/w"));
        session.jump(PathBuf::from("/w/a.rs"), crate::document::domain::text::Pos { line: 0, col: 3 });
        assert_eq!(session.editor().path(), Some(Path::new("/w/a.rs")));
        assert!(!session.editor().document().is_read_only(), "trong thư mục thì sửa được");
        assert_eq!(session.editor().document().cursor(), crate::document::domain::text::Pos { line: 0, col: 3 });
        session.jump(PathBuf::from("/lib/x.rs"), crate::document::domain::text::Pos::default());
        assert_eq!(session.editor().path(), Some(Path::new("/lib/x.rs")));
        assert!(session.editor().document().is_read_only(), "ngoài thư mục thì chỉ đọc");
        assert_eq!(session.editor().document().to_text(), "fn x() {}\n");
    }

    /// Quay lại và đi tới theo thứ tự nhảy; nhảy mới thì không đi tới được chỗ cũ nữa.
    #[test]
    fn back_and_forward_follow_the_jumps_and_a_new_jump_drops_forward() {
        let mut session = Session::folder(Memory::with(&[("/w/a.rs", "one\ntwo\n"), ("/w/b.rs", "x\n"), ("/w/c.rs", "y\n")]), PathBuf::from("/w"));
        session.open_path(PathBuf::from("/w/a.rs"));
        let at = |line| crate::document::domain::text::Pos { line, col: 0 };
        session.text_mut().goto(at(1));
        session.jump(PathBuf::from("/w/b.rs"), at(0));
        session.jump(PathBuf::from("/w/c.rs"), at(0));
        session.go_back();
        assert_eq!(session.editor().path(), Some(Path::new("/w/b.rs")));
        session.go_back();
        assert_eq!(session.editor().path(), Some(Path::new("/w/a.rs")));
        assert_eq!(session.editor().document().cursor(), at(1), "quay lại đúng con trỏ cũ");
        session.go_forward();
        assert_eq!(session.editor().path(), Some(Path::new("/w/b.rs")));
        session.go_forward();
        assert_eq!(session.editor().path(), Some(Path::new("/w/c.rs")));
        session.go_back();
        session.jump(PathBuf::from("/w/a.rs"), at(0));
        session.go_forward();
        assert_eq!(session.editor().path(), Some(Path::new("/w/a.rs")), "nhảy mới bỏ đường đi tới cũ");
        session.go_back();
        session.go_back();
        session.go_back();
        assert_eq!(session.editor().path(), Some(Path::new("/w/a.rs")), "hết lịch sử thì đứng yên");
    }
}
