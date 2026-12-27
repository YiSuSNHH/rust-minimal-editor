//! Các loại thông báo cho người dùng. Giao diện tự viết thành câu.

use crate::engine::StoreError;
use crate::document::service::editor::EditorError;

#[derive(Debug)]
pub enum Notice {
    Saved { name: String },
    /// File đã đổi bên ngoài. Lưu lần nữa sẽ ghi đè.
    Conflict,
    /// Tên mới trùng file có sẵn. Xác nhận lần nữa sẽ ghi đè.
    NameTaken,
    NameMissing,
    /// Tên file hoặc folder có `..` hoặc bắt đầu bằng `/`.
    NameInvalid,
    CreateFailed { name: String, error: StoreError },
    TrashFailed { name: String, error: StoreError },
    /// Đã chuyển vào thùng rác.
    Trashed { name: String },
    /// Không kéo thư mục vào chính nó hoặc vào con cháu của nó.
    MoveInside,
    /// Thư mục đích đã có mục cùng tên.
    MoveTaken { name: String },
    MoveFailed { name: String, error: StoreError },
    Moved { name: String },
    NoMatch { query: String },
    /// Nhiều kết quả hơn số con trỏ tối đa: chỉ `selected` kết quả đầu được chọn.
    MatchesLimited { selected: usize, total: usize },
    OpenFailed { name: String, error: EditorError },
    SaveFailed(EditorError),
    /// Tự lưu không được, nên thôi tự lưu file này tới khi người dùng tự lưu.
    AutoSaveStopped { name: String, error: EditorError },
    /// Lệnh sửa bị từ chối vì file chỉ đọc.
    ReadOnly,
    /// Đang xem preview nên không sửa được.
    Previewing,
    /// Ảnh chỉ xem được, không có văn bản để sửa hay chuyển sang.
    PictureOnly,
    /// Không còn chỗ giống đoạn đang chọn.
    NoMoreSame,
    /// Đã đủ số con trỏ tối đa.
    CaretsFull(usize),
    /// Đã xóa lịch sử hoàn tác trên đĩa của `count` file.
    HistoryCleared { count: usize },
    HistoryFailed(StoreError),
    ReadDirFailed(StoreError),
    /// Đã thay `count` chỗ trong file.
    Replaced { count: usize },
    /// Không đổi thư mục vì còn tab có thay đổi chưa lưu.
    FolderBlocked,
    /// Lỗi đã có sẵn câu văn, ví dụ khi đọc hoặc ghi file cấu hình.
    Failed(String),
}

impl Notice {
    pub fn is_error(&self) -> bool {
        !matches!(self, Self::Saved { .. } | Self::Replaced { .. } | Self::Trashed { .. } | Self::Moved { .. } | Self::HistoryCleared { .. })
    }
}
