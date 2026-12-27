//! Văn bản đang mở. `domain` là quy tắc văn bản, `editor` là một buffer, `tabs` là danh sách tab, `service` điều phối.

pub mod domain;
pub mod service;

pub use service::{Documents, Next};
