//! Cổng ra ngoài: đọc, ghi file và liệt kê thư mục. App cung cấp phần thực hiện.

use crate::document::domain::history::History;
use crate::document::domain::text::Pos;
use crate::language::domain::{Diagnostic, Event};
use std::io;
use std::path::{Path, PathBuf};

use crate::explorer::domain::Entry;

/// Dấu vết file dùng để phát hiện file bị đổi từ chương trình khác.
/// `editor` chỉ so sánh bằng, không đọc các trường.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub device: u64,
    pub inode: u64,
    pub len: u64,
    /// Giây và nano giây của thời điểm sửa đổi.
    pub modified: (i64, i64),
}

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    /// File có nhiều hơn một hard link. Ghi bằng rename sẽ làm đứt liên kết.
    HardLinked { links: u64 },
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub trait DocumentStore {
    /// Dấu vết hiện tại của file, theo symlink. `None` nếu file chưa tồn tại.
    fn stamp(&self, path: &Path) -> Result<Option<Stamp>, StoreError>;

    /// Đọc toàn bộ byte của file.
    fn read(&self, path: &Path) -> Result<Vec<u8>, StoreError>;

    /// Ghi nguyên tử. Lỗi giữa chừng thì file cũ còn nguyên. Trả dấu vết mới.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<Stamp, StoreError>;

    /// Như `write` nhưng ở luồng khác, và chỉ ghi khi dấu vết của file vẫn là `expected`.
    /// Trả lại `text` khi nơi lưu này không ghi nền được.
    fn write_later(&self, _path: &Path, text: String, _expected: Option<Stamp>) -> Result<Box<dyn Writing>, String> {
        Err(text)
    }
}

/// Một lần ghi đang chạy ở luồng khác.
pub trait Writing: std::fmt::Debug {
    /// Kết quả khi đã xong, chỉ trả một lần. `wait`: chờ tới khi xong.
    fn finish(&mut self, wait: bool) -> Option<Written>;
}

/// Kết quả của một lần ghi nền.
#[derive(Debug)]
pub struct Written {
    /// Dấu vết mới. `None` khi file đã bị đổi từ ngoài nên không ghi.
    pub stamp: Result<Option<Stamp>, StoreError>,
    pub text: String,
}

/// Nơi cất lịch sử hoàn tác giữa các lần mở app.
pub trait HistoryStore {
    /// Lịch sử đã cất của file, chỉ khi `text` đúng là nội dung lúc cất.
    fn load(&self, path: &Path, text: &str) -> Option<History>;

    /// Cất lịch sử của file có nội dung đã lưu là `text`. Lịch sử rỗng thì bỏ bản cũ.
    /// Được làm ở luồng khác; khi đó lỗi có thể chỉ được trả ở lần gọi sau. `load` phải thấy bản mới nhất.
    fn save(&self, path: &Path, text: String, history: History) -> Result<(), StoreError>;

    /// Xóa mọi lịch sử đã cất. Trả số bản đã xóa.
    fn clear(&self) -> Result<usize, StoreError>;
}

/// Nguồn báo file đang mở vừa bị đổi. Chỉ báo "có thể đã đổi": bên nhận tự so dấu vết.
pub trait ChangeSource {
    /// Các file cần theo dõi từ lúc này. File mới theo dõi được báo một lần, để không sót
    /// thay đổi xảy ra giữa lúc mở và lúc bắt đầu theo dõi.
    fn follow(&mut self, files: &[PathBuf]) -> Result<(), StoreError>;

    /// Lấy ra các file được báo từ lần gọi trước.
    fn drain(&mut self) -> Vec<PathBuf>;
}

/// Tạo và bỏ mục trong thư mục.
pub trait FolderEditor {
    /// Tạo file rỗng, kèm thư mục cha còn thiếu. Đã có mục cùng tên thì lỗi `AlreadyExists`.
    fn create_file(&self, path: &Path) -> Result<(), StoreError>;

    /// Tạo thư mục, kèm thư mục cha còn thiếu. Đã có mục cùng tên thì lỗi `AlreadyExists`.
    fn create_dir(&self, path: &Path) -> Result<(), StoreError>;

    /// Chuyển vào thùng rác, lấy lại được. Không có thùng rác thì lỗi, không xóa hẳn.
    fn trash(&self, path: &Path) -> Result<(), StoreError>;

    /// Đổi đường dẫn file hoặc thư mục. Đích đã có mục khác thì lỗi `AlreadyExists`, không ghi đè.
    fn rename(&self, from: &Path, to: &Path) -> Result<(), StoreError>;
}

/// Một language server đang chạy. Không lời gọi nào được chặn; kết quả lấy bằng `poll`.
pub trait LanguageServer {
    fn open(&mut self, path: &Path, text: &str);
    fn change(&mut self, path: &Path, text: &str);
    fn save(&mut self, path: &Path);
    fn close(&mut self, path: &Path);
    /// Hỏi cách sửa tại `at`, kèm các lỗi ở dòng đó.
    fn actions(&mut self, path: &Path, at: Pos, diagnostics: &[Diagnostic]);
    /// Hỏi nơi ký hiệu tại `at` được khai báo; kết quả về qua `poll`.
    fn define(&mut self, path: &Path, at: Pos);
    /// Hỏi các tên có thể gõ tại `at`. `sign` là dấu vừa gõ đã mở danh sách. Hỏi mới thay cho hỏi cũ.
    fn complete(&mut self, path: &Path, at: Pos, sign: Option<char>);
    /// Hỏi dòng import của một mục đã nhận.
    fn resolve_completion(&mut self, path: &Path, id: u64);
    /// Các dấu mà server muốn được hỏi ngay sau khi gõ.
    fn triggers(&self) -> &[char];
    /// Thực hiện gợi ý đã hỏi; bản sửa về qua `poll`.
    fn run(&mut self, id: u64);
    fn poll(&mut self) -> Vec<Event>;
}

pub trait DirectoryReader {
    /// Các mục nằm trực tiếp trong thư mục, thứ tự bất kỳ.
    fn read_dir(&self, path: &Path) -> Result<Vec<Entry>, StoreError>;
}
