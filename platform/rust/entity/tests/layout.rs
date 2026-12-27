//! Mục 5.3 của plan: cách áp layout, lỗi từng mục và quy tắc bắt buộc.

mod fixture;
use fixture::*;
use yisus_core_entity::*;

fn width_of(registry: &Registry, module: &str) -> Value {
    registry.value(&EntityId::main(module), "width").unwrap().clone()
}

#[test]
fn bundled_layout_applies_cleanly() {
    let mut registry = bare();
    let errors = registry.apply_layout(&bundled(), &REQUIRED);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(relations_of(&registry, "window", "left"), ["sidebar"]);
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["explorer", "folder_search"]);
}

#[test]
fn user_layer_moves_switcher_and_reorders_without_repeating_the_place() {
    let mut registry = editor();
    let user = [
        LayoutEntry::new("switcher").place("sidebar", "bottom").relation("order", 1),
        // Không ghi `place`: giữ chỗ cũ, chỉ đổi thứ tự.
        LayoutEntry::new("folder_search").relation("order", 0),
    ];
    assert!(registry.apply_layout(&user, &REQUIRED).is_empty());
    assert_eq!(relations_of(&registry, "sidebar", "bottom"), ["switcher"]);
    assert_eq!(relations_of(&registry, "sidebar", "top"), ["settings_button"]);
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["folder_search", "explorer"]);
    assert_eq!(registry.place_of(&EntityId::main("folder_search")).unwrap().target, EntityId::main("sidebar"));
}

#[test]
fn unknown_module_is_skipped_and_other_entries_still_apply() {
    let mut registry = editor();
    let user = [
        LayoutEntry::new("ghost").set("x", 1),
        LayoutEntry::new("explorer").relation("order", 9),
    ];
    let errors = registry.apply_layout(&user, &REQUIRED);
    assert_eq!(errors, vec![("ghost".to_string(), EntityError::UnknownModule { name: "ghost".into() })]);
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["folder_search", "explorer"]);
}

#[test]
fn unknown_slot_keeps_the_module_where_it_was() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("sidebar").place("window", "nowhere")], &REQUIRED);
    assert!(matches!(errors.as_slice(), [(name, EntityError::UnknownSlot { .. })] if name == "sidebar"), "{errors:?}");
    assert_eq!(relations_of(&registry, "window", "left"), ["sidebar"]);
}

#[test]
fn wrong_standard_is_refused_and_keeps_the_old_place() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("explorer").place("sidebar", "top")], &REQUIRED);
    assert!(matches!(errors.as_slice(), [(_, EntityError::NotFit { .. })]), "{errors:?}");
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["explorer", "folder_search"]);
}

#[test]
fn a_module_cannot_be_placed_inside_itself() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("sidebar").place("sidebar", "body")], &REQUIRED);
    assert!(matches!(errors.as_slice(), [(_, EntityError::Cycle { .. })]), "{errors:?}");
}

#[test]
fn disabling_a_required_module_is_refused() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("file_view").enabled(false)], &REQUIRED);
    assert_eq!(errors, vec![("file_view".to_string(), EntityError::Required { name: "file_view".into() })]);
    assert_eq!(relations_of(&registry, "window", "center"), ["file_view", "settings"]);
}

#[test]
fn disabling_a_container_of_a_required_module_is_refused() {
    let mut registry = editor();
    // Đưa file_view vào trong sidebar (không bắt buộc), rồi thử tắt sidebar.
    let moved = registry.apply_layout(&[LayoutEntry::new("file_view").place("sidebar", "body")], &REQUIRED);
    assert!(moved.is_empty(), "{moved:?}");
    let errors = registry.apply_layout(&[LayoutEntry::new("sidebar").enabled(false)], &REQUIRED);
    assert_eq!(
        errors,
        vec![("sidebar".to_string(), EntityError::HasRequired { name: "sidebar".into(), inner: "file_view".into() })]
    );
    assert_eq!(relations_of(&registry, "window", "left"), ["sidebar"]);
}

#[test]
fn disabling_command_box_is_refused_as_required() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("command_box").enabled(false)], &REQUIRED);
    assert_eq!(errors, vec![("command_box".to_string(), EntityError::Required { name: "command_box".into() })]);
    assert_eq!(relations_of(&registry, "window", "bottom"), ["status_bar", "command_box"]);
}

#[test]
fn disabling_an_optional_module_hides_it_from_its_slot() {
    let mut registry = editor();
    assert!(registry.apply_layout(&[LayoutEntry::new("explorer").enabled(false)], &REQUIRED).is_empty());
    assert_eq!(relations_of(&registry, "sidebar", "body"), ["folder_search"]);
}

#[test]
fn enabling_a_module_with_no_place_is_refused() {
    let mut registry = editor();
    registry.apply_layout(&[LayoutEntry::new("explorer").enabled(false)], &REQUIRED);
    let errors = registry.apply_layout(&[LayoutEntry::new("explorer").enabled(true)], &REQUIRED);
    assert!(matches!(errors.as_slice(), [(_, EntityError::NotPlaced { .. })]), "{errors:?}");
}

#[test]
fn a_setting_cannot_be_set_in_the_layout() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("file_view").set("indent_width", 4)], &REQUIRED);
    assert_eq!(errors, vec![("file_view".to_string(), EntityError::NotInLayout { key: "indent_width".into() })]);
}

#[test]
fn a_bad_value_keeps_the_old_value() {
    let mut registry = editor();
    let errors = registry.apply_layout(&[LayoutEntry::new("sidebar").set("width", 9999)], &REQUIRED);
    assert!(matches!(errors.as_slice(), [(_, EntityError::BadValue { .. })]), "{errors:?}");
    assert_eq!(width_of(&registry, "sidebar"), Value::Number(230));
}

#[test]
fn a_required_module_without_a_place_is_reported() {
    let mut registry = bare();
    let errors = registry.apply_layout(&[], &["file_view"]);
    assert_eq!(errors, vec![("file_view".to_string(), EntityError::Required { name: "file_view".into() })]);
}

#[test]
fn parse_plug_needs_both_parts() {
    assert_eq!(LayoutEntry::parse_plug("sidebar.body"), Some(("sidebar".into(), "body".into())));
    assert_eq!(LayoutEntry::parse_plug("sidebar"), None);
    assert_eq!(LayoutEntry::parse_plug(".body"), None);
    assert_eq!(LayoutEntry::parse_plug("sidebar."), None);
}
