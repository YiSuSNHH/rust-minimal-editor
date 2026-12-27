//! Language server trong app: giao thức LSP (`domain`), tiến trình con và thư mục đã tin (`engine`),
//! mục trạng thái (`view`). Module `file_view` và `code_action` dùng chung `Hub` (ADR 0018).

pub mod builtins;
mod domain;
pub mod engine;
pub mod library;
mod view;

pub use engine::{Hub, Shared};
pub use view::{LanguageStatus, NAME, status_text};
