//! Bộ khai báo mẫu dùng cho test: cửa sổ, sidebar, explorer và một vài module của editor.
//! Chỉ dùng trong test. Tên module ở đây không có ý nghĩa với crate.

#![allow(dead_code)]

use yisus_core_entity::*;

pub const REQUIRED: [&str; 4] = ["file_view", "command_box", "save_as", "unsaved_dialog"];

pub fn order() -> Attribute {
    Attribute::new("order", "Thứ tự", ValueType::Number { min: 0, max: 1000 }, 100).metric()
}

pub fn center() -> Attribute {
    Attribute::new("center", "Khi area giữa là", ValueType::Text, "").dimension()
}

pub fn slot(key: &str, accepts: &str, mode: SlotMode, extra: Vec<Attribute>) -> Slot {
    let mut attributes = vec![order()];
    attributes.extend(extra);
    Slot::new(key, accepts, mode, AttributeSet::new("place", "Chỗ cắm", attributes))
}

pub fn module(key: &str, title: &str, fits: &[&str], slots: Vec<Slot>, attributes: Vec<Attribute>) -> Extension {
    let mut extended_type = ExtendedType::new(key, title, fits, AttributeSet::new(key, title, attributes));
    extended_type.slots = slots;
    let mut extension = Extension::new(key);
    extension.types = vec![extended_type];
    extension.entities = vec![Entity::new(EntityId::main(key))];
    extension
}

/// Mọi extension của bộ mẫu, chưa có layout.
pub fn extensions() -> Vec<Extension> {
    use SlotMode::*;
    let open = || Attribute::new("open", "Mở khi khởi động", ValueType::Flag, true);
    let width = || Attribute::new("width", "Độ rộng", ValueType::Number { min: 120, max: 800 }, 230);
    let indent = Attribute::new("indent_width", "Độ rộng thụt lề", ValueType::Number { min: 2, max: 8 }, 4).setting();
    let theme = {
        let syntax = AttributeSet::new("syntax", "Cú pháp", vec![Attribute::new("keyword", "Từ khóa", ValueType::Color, "#cf222e")]);
        let colors = AttributeSet::new("colors", "Màu", vec![Attribute::new("background", "Nền", ValueType::Color, "#ffffff")])
            .with_child(syntax);
        let mut extension = Extension::new("theme");
        extension.types = vec![ExtendedType::new("color-theme", "Theme màu", &[], colors)];
        extension.entities = vec![Entity::new(EntityId::new("color-theme", "github-light")).with("keyword", "#cf222e")];
        extension
    };
    vec![
        module(
            "window",
            "Cửa sổ",
            &[],
            vec![
                slot("top", "view", All, vec![center()]),
                slot("bottom", "view", All, vec![center()]),
                slot("left", "view", All, vec![open(), center()]),
                slot("right", "view", All, vec![open(), center()]),
                slot("center", "view", One, vec![center()]),
                slot("float", "view", AtMostOne, vec![]),
            ],
            vec![],
        ),
        module("sidebar", "Sidebar", &["view"], vec![
            slot("top", "item", All, vec![]),
            slot("body", "view", One, vec![Attribute::new("language", "Ngôn ngữ", ValueType::Text, "").dimension()]),
            slot("bottom", "item", All, vec![]),
        ], vec![width()]),
        module("explorer", "Explorer", &["view"], vec![], vec![]),
        module("folder_search", "Tìm trong thư mục", &["view"], vec![], vec![]),
        module("switcher", "Chuyển", &["item"], vec![], vec![]),
        module("settings_button", "Cài đặt", &["item"], vec![], vec![]),
        module("status_bar", "Thanh trạng thái", &["view"], vec![
            slot("left", "item", All, vec![]),
            slot("right", "item", All, vec![]),
        ], vec![]),
        module("breadcrumb", "Breadcrumb", &["item"], vec![], vec![]),
        module("notice", "Thông báo", &["item"], vec![], vec![]),
        module("cursor_info", "Vị trí con trỏ", &["item"], vec![], vec![]),
        module("command_box", "Ô lệnh", &["view"], vec![slot("prompt", "prompt", AtMostOne, vec![])], vec![]),
        module("quick_open", "Mở nhanh file", &["prompt"], vec![], vec![]),
        module("recent_folders", "Thư mục gần đây", &["prompt"], vec![], vec![]),
        module("find", "Tìm", &["prompt"], vec![], vec![]),
        module("replace", "Thay", &["prompt"], vec![], vec![]),
        module("save_as", "Lưu thành", &["prompt"], vec![], vec![]),
        module("file_view", "Văn bản", &["view"], vec![], vec![indent]),
        module("settings", "Cài đặt", &["view"], vec![], vec![]),
        module("tab_bar", "Dải tab", &["view"], vec![], vec![]),
        module("unsaved_dialog", "Hộp hỏi chưa lưu", &["view"], vec![], vec![]),
        theme,
    ]
}

/// Layout đi kèm bộ mẫu. Khớp với mục 5.2 của plan, bỏ phần không dùng trong test.
pub fn bundled() -> Vec<LayoutEntry> {
    vec![
        LayoutEntry::new("tab_bar").place("window", "top").relation("center", "file_view"),
        LayoutEntry::new("sidebar").place("window", "left").relation("open", false).set("width", 230),
        LayoutEntry::new("file_view").place("window", "center").relation("order", 1),
        LayoutEntry::new("settings").place("window", "center").relation("order", 2),
        LayoutEntry::new("status_bar").place("window", "bottom").relation("order", 1),
        LayoutEntry::new("command_box").place("window", "bottom").relation("order", 2),
        LayoutEntry::new("unsaved_dialog").place("window", "float"),
        LayoutEntry::new("switcher").place("sidebar", "top").relation("order", 1),
        LayoutEntry::new("settings_button").place("sidebar", "top").relation("order", 2),
        LayoutEntry::new("explorer").place("sidebar", "body").relation("order", 1),
        LayoutEntry::new("folder_search").place("sidebar", "body").relation("order", 2),
        LayoutEntry::new("breadcrumb").place("status_bar", "left").relation("order", 1),
        LayoutEntry::new("notice").place("status_bar", "left").relation("order", 2),
        LayoutEntry::new("cursor_info").place("status_bar", "right").relation("order", 1),
        LayoutEntry::new("quick_open").place("command_box", "prompt").relation("order", 1),
        LayoutEntry::new("recent_folders").place("command_box", "prompt").relation("order", 2),
        LayoutEntry::new("find").place("command_box", "prompt").relation("order", 3),
        LayoutEntry::new("replace").place("command_box", "prompt").relation("order", 4),
        LayoutEntry::new("save_as").place("command_box", "prompt").relation("order", 5),
    ]
}

/// Registry có đủ extension nhưng chưa có layout.
pub fn bare() -> Registry {
    let mut registry = Registry::default();
    for extension in extensions() {
        registry.install(extension).expect("bộ mẫu phải cài được");
    }
    registry
}

/// Registry đã áp layout đi kèm và không có lỗi.
pub fn editor() -> Registry {
    let mut registry = bare();
    let errors = registry.apply_layout(&bundled(), &REQUIRED);
    assert!(errors.is_empty(), "layout đi kèm không được có lỗi: {errors:?}");
    registry
}

/// Tên các thực thể đang cắm vào ổ, theo thứ tự hiện.
pub fn relations_of(registry: &Registry, target: &str, slot: &str) -> Vec<String> {
    registry
        .related(&EntityId::main(target), slot, &Values::new())
        .expect("ổ phải tồn tại")
        .iter()
        .map(|relation| relation.entity.extended_type.clone())
        .collect()
}
