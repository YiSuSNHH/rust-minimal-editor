//! Tên hiển thị của app. Đổi tên (ví dụ khi đưa lên public) chỉ cần sửa file này, cùng `Cargo.toml`
//! và `rust-minimal-editor.desktop` vì tên binary và tên file icon nằm ở đó.

/// Tên trên tiêu đề cửa sổ và trang mở đầu. Bản dev đặt qua `RME_APP_NAME` khi build (xem Makefile).
pub const NAME: &str = match option_env!("RME_APP_NAME") {
    Some(name) => name,
    None => "Rust Minimal Editor",
};

/// Mã app: tên thư mục cấu hình, tên lớp cửa sổ (WM_CLASS) và tên file icon.
/// Bản dev đặt qua `RME_APP_ID` khi build để có cấu hình riêng (xem Makefile).
pub const ID: &str = match option_env!("RME_APP_ID") {
    Some(id) => id,
    None => "rust-minimal-editor",
};

/// Mã của tên cũ. Chỉ dùng để chuyển thư mục cũ sang tên mới.
pub const OLD_ID: &str = "yisus-editor";
