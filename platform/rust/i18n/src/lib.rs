//! Chữ hiển thị theo ngôn ngữ: chọn ngôn ngữ, nạp bảng TOML, điền tham số.
//! Crate này không đọc đĩa. App nhúng file bằng `include_str!` rồi đưa vào `Catalog`.

mod domain;
mod service;

pub use domain::{Catalog, CatalogError, Language, Source, fill};
pub use service::{current, set};
