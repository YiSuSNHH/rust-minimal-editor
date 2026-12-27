//! Logic của Rust Minimal Editor. `domain` là quy tắc, `service` điều phối, `engine` là cổng ra ngoài.
//! Không biết giao diện và không chạm đĩa trực tiếp.

#![forbid(unsafe_code)]

pub mod completion;
pub mod document;
pub mod breadcrumb;
pub mod engine;
pub mod file_status;
pub mod explorer;
pub mod find;
pub mod notice;
pub mod pane;
pub mod file_view;
pub mod folder;
pub mod folder_search;
pub mod language;
pub mod quick_open;
pub mod recent_folders;
pub mod replace;
pub mod service;

pub use completion::domain::local::Names;
pub use completion::domain::{Completion, CompletionKind};
pub use completion::service::Completing;
pub use document::service::auto_save::DELAY as AUTO_SAVE_DELAY;
pub use document::domain::text::{Document, Eol, MAX_CARETS, Motion, Pos, is_combining};
pub use explorer::domain::{Entry, Explorer, Row, arrange as arrange_entries};
pub use explorer::service::move_into as explorer_move;
pub use file_view::domain::{Lang, Language, LanguageTable, Tok, ViewKind, lang_for, tokenize, views_for};
pub use document::domain::history::{Change, History, Step, keeps_history};
pub use document::domain::search::{Match, find, line_matches};
pub use engine::{ChangeSource, DirectoryReader, DocumentStore, FolderEditor, HistoryStore, LanguageServer, Stamp, StoreError, Writing, Written};
pub use file_status::{GitChange, Mark, Status, folder_mark, merge as merge_file_status, parse_porcelain};
pub use language::domain::{Action, Diagnostic, Event, Family, FileEdit, Progress, Target, TextEdit, char_col, inside, utf16_col};
pub use language::service::{Languages, Outcome, Task};
pub use document::service::editor::{Editor, EditorError};
pub use notice::domain::Notice;
pub use quick_open::service::index::{FileIndex, MAX_INDEXED};
pub use quick_open::service::{QUICK_RESULTS, QuickEdit, next_state as quick_next_state, ranked as quick_ranked};
pub use find::domain::FindState;
pub use find::service::jump as find_jump;
pub use find::service::select_all as find_select_all;
pub use replace::domain::ReplaceState;
pub use replace::service::{replace_all, replace_one};
pub use recent_folders::service::{RECENT_LIMIT, remember as remember_folder, restore as restore_folders};
pub use folder_search::domain::{Matcher, SearchOptions};
pub use folder_search::service::{MAX_RESULTS, ProjectMatch, ProjectSearch};
pub use document::service::tabs::{Tab, TabDrop, TabId, Tabs};
pub use pane::domain::{Area, Axis, Divider, PaneId, Side};
pub use service::session::{Choice, Input, Overlay, Pending, Session};
pub use breadcrumb::service::parts as breadcrumb_parts;
pub use file_view::domain::indent_for;
pub use explorer::service::{
    activate as explorer_activate, create as explorer_create, expand as explorer_expand,
    open_selected as explorer_open_selected, refresh as explorer_refresh, reveal as explorer_reveal,
};
pub use folder_search::service::query_box::QueryBox;
