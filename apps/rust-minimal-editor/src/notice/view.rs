//! Viết thông báo và lỗi có kiểu của package `editor` thành câu theo ngôn ngữ đang chọn.

use crate::i18n::{t, tf};
use editor::{EditorError, Notice, StoreError};
use yisus_core_entity::EntityError;

use crate::keymap::KeymapError;

/// Tên hiện khi buffer chưa có tên file.
pub fn untitled() -> &'static str {
    t("notice.untitled")
}

pub fn notice(notice: &Notice) -> String {
    match notice {
        Notice::Saved { name } => tf("notice.saved", &[name]),
        Notice::Conflict => t("notice.conflict").into(),
        Notice::ReadOnly => t("notice.read_only").into(),
        Notice::PictureOnly => t("notice.picture_only").into(),
        Notice::NoMoreSame => t("notice.no_more_same").into(),
        Notice::CaretsFull(limit) => tf("notice.carets_full", &[&limit.to_string()]),
        Notice::MatchesLimited { selected, total } => {
            tf("notice.matches_limited", &[&selected.to_string(), &total.to_string()])
        }
        Notice::Previewing => t("notice.previewing").into(),
        Notice::NameTaken => t("notice.name_taken").into(),
        Notice::NameMissing => t("notice.name_missing").into(),
        Notice::NameInvalid => t("notice.name_invalid").into(),
        Notice::CreateFailed { name, error: StoreError::Io(error) } if error.kind() == std::io::ErrorKind::AlreadyExists => {
            tf("notice.create_taken", &[name])
        }
        Notice::CreateFailed { name, error } => tf("notice.create_failed", &[name, &store_error(error)]),
        Notice::TrashFailed { name, error } => tf("notice.trash_failed", &[name, &store_error(error)]),
        Notice::Trashed { name } => tf("notice.trashed", &[name]),
        Notice::MoveInside => t("notice.move_inside").into(),
        Notice::MoveTaken { name } => tf("notice.move_taken", &[name]),
        Notice::MoveFailed { name, error } => tf("notice.move_failed", &[name, &store_error(error)]),
        Notice::Moved { name } => tf("notice.moved", &[name]),
        Notice::NoMatch { query } => tf("notice.no_match", &[query]),
        Notice::OpenFailed { name, error } => tf("notice.open_failed", &[name, &editor_error(error)]),
        Notice::SaveFailed(error) => tf("notice.save_failed", &[&editor_error(error)]),
        Notice::AutoSaveStopped { name, error } => tf("notice.auto_save_stopped", &[name, &editor_error(error)]),
        Notice::HistoryCleared { count } => tf("notice.history_cleared", &[&count.to_string()]),
        Notice::HistoryFailed(error) => tf("notice.history_failed", &[&store_error(error)]),
        Notice::ReadDirFailed(error) => tf("notice.read_dir_failed", &[&store_error(error)]),
        Notice::Replaced { count } => tf("notice.replaced", &[&count.to_string()]),
        Notice::FolderBlocked => t("notice.folder_blocked").into(),
        Notice::Failed(text) => text.clone(),
    }
}

fn editor_error(error: &EditorError) -> String {
    match error {
        EditorError::NoPath => t("notice.no_path").into(),
        EditorError::Conflict => t("notice.file_conflict").into(),
        EditorError::NotUtf8 => t("notice.not_utf8").into(),
        EditorError::ReadOnly => t("notice.read_only").into(),
        EditorError::Store(error) => store_error(error),
    }
}

fn store_error(error: &StoreError) -> String {
    match error {
        StoreError::Io(error) => error.to_string(),
        StoreError::HardLinked { links } => tf("notice.hard_links", &[&links.to_string()]),
    }
}

/// Lý do registry từ chối một thay đổi. Platform trả lỗi có kiểu, app viết thành câu.
pub fn entity_error(error: &EntityError) -> String {
    match error {
        EntityError::BadKey { key } => tf("notice.entity_bad_key", &[key]),
        EntityError::Duplicate { key } => tf("notice.entity_duplicate", &[key]),
        EntityError::UnknownType { key } => tf("notice.entity_unknown_type", &[key]),
        EntityError::UnknownStandard { name } => tf("notice.entity_unknown_standard", &[name]),
        EntityError::UnknownEntity { id } => tf("notice.entity_unknown_entity", &[&id.to_string()]),
        EntityError::UnknownAttribute { key } => tf("notice.entity_unknown_attribute", &[key]),
        EntityError::UnknownSlot { target, slot } => tf("notice.entity_unknown_slot", &[&target.to_string(), slot]),
        EntityError::BadValue { key } => tf("notice.entity_bad_value", &[key]),
        EntityError::NotFit { slot, accepts, id } => tf("notice.entity_not_fit", &[slot, accepts, &id.to_string()]),
        EntityError::Cycle { id } => tf("notice.entity_cycle", &[&id.to_string()]),
        EntityError::UnknownModule { name } => tf("notice.entity_unknown_module", &[name]),
        EntityError::Required { name } => tf("notice.entity_required", &[name]),
        EntityError::HasRequired { name, inner } => tf("notice.entity_has_required", &[name, inner]),
        EntityError::NotPlaced { name } => tf("notice.entity_not_placed", &[name]),
        EntityError::NotInLayout { key } => tf("notice.entity_not_in_layout", &[key]),
    }
}

pub fn keymap_error(error: &KeymapError) -> String {
    match error {
        KeymapError::UnknownModifier { keys } => tf("notice.key_unknown_modifier", &[keys]),
        KeymapError::UnsupportedKey { keys } => tf("notice.key_unsupported", &[keys]),
        KeymapError::NeedsModifier { keys } => tf("notice.key_needs_modifier", &[keys]),
        KeymapError::UnknownCommand { keys, name } => tf("notice.key_unknown_command", &[name, keys]),
    }
}
