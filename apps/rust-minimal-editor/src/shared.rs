//! Phiên làm việc mà các module dùng chung, và việc nó nhờ khung làm.

use std::cell::RefCell;
use std::rc::Rc;

use editor::Session;

use crate::document::engine::FileStore;
use crate::window::domain::Request;
use crate::{explorer, file_view, find, quick_open, save_as, unsaved_dialog};

pub type Shared = Rc<RefCell<Session<FileStore>>>;

/// Việc phiên làm việc nhờ khung sau một thao tác. Module nào đụng tới phiên làm việc để mở hay lưu file
/// đều gửi kết quả này.
pub fn follow_up(shared: &Shared) -> Vec<Request> {
    let mut bench = shared.borrow_mut();
    let mut requests = Vec::new();
    // Vừa mở file hoặc thư mục thì văn bản phải hiện ra, kể cả đang ở trang cài đặt.
    if bench.take_opened() {
        requests.push(Request::Reveal(file_view::NAME.into()));
    }
    if bench.take_focus_editor() {
        requests.push(Request::Focus(file_view::NAME.into()));
    }
    // Đổi tab hoặc mở file: ô tìm của tab cũ và ô mở nhanh không còn đúng.
    if bench.take_switched() {
        requests.extend([Request::Close(find::NAME.into()), Request::Close(quick_open::NAME.into())]);
    }
    if bench.take_show_explorer() {
        requests.push(Request::Show(explorer::NAME.into()));
    }
    // Hộp hỏi vừa hiện: ô lệnh đang mở phải đóng.
    if bench.take_ask_confirm() {
        requests.extend([Request::Focus(file_view::NAME.into()), Request::Show(unsaved_dialog::NAME.into())]);
    }
    if bench.take_ask_name() {
        requests.push(Request::Show(save_as::NAME.into()));
    }
    requests
}
