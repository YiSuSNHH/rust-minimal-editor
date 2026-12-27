//! Danh mục module tích hợp của editor: mỗi module là một extension (mục 5.4 của plan).
//! Khai báo ở đây khớp với `layout/editor.jsonc`. Đổi ổ hay tên ở một nơi thì phải đổi cả hai.

use crate::i18n::{text_id, tf};
use editor::Family;
use yisus_core_entity::*;

use crate::notice::entity_error;


/// Module bắt buộc: không được tắt, và phải có chỗ cắm sau khi áp layout.
pub const REQUIRED: [&str; 4] = ["file_view", "command_box", "save_as", "unsaved_dialog"];

/// Layout đi kèm app, đọc từ file cạnh mã nguồn để chỉ có một nguồn sự thật.
pub const BUNDLED: &str = include_str!("../../layout/editor.jsonc");

fn order() -> Attribute {
    Attribute::new("order", text_id("window.attribute.order"), ValueType::Number { min: 0, max: 1000 }, 100).metric()
}

fn center() -> Attribute {
    Attribute::new("center", text_id("window.attribute.center"), ValueType::Text, "").dimension()
}

fn language() -> Attribute {
    Attribute::new("language", text_id("window.attribute.language"), ValueType::Text, "").dimension()
}

/// Server đi kèm app và họ ngôn ngữ của nó.
pub const SERVERS: [(&str, Family); 3] =
    [("rust-analyzer", Family::Rust), ("vtsls", Family::TypeScript), ("phpactor", Family::Php)];

fn slot(key: &str, accepts: &str, mode: SlotMode, extra: Vec<Attribute>) -> Slot {
    let mut attributes = vec![order()];
    attributes.extend(extra);
    Slot::new(key, accepts, mode, AttributeSet::new("place", text_id("window.set.place"), attributes))
}

fn module(key: &str, title: &str, fits: &[&str], slots: Vec<Slot>, attributes: Vec<Attribute>) -> Extension {
    let mut extended_type = ExtendedType::new(key, title, fits, AttributeSet::new(key, title, attributes));
    extended_type.slots = slots;
    let mut extension = Extension::new(key);
    extension.types = vec![extended_type];
    extension.entities = vec![Entity::new(EntityId::main(key))];
    extension
}

/// Ngôn ngữ đi kèm app (ADR 0019). Mỗi entity là một ngôn ngữ: đuôi, tên file, cách bình luận và họ server.
/// Chuỗi rỗng nghĩa là không có. Gói ngoài có thể thêm entity cùng loại.
pub const LANGUAGES: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    // id, đuôi, tên file, bình luận dòng, mở khối, đóng khối, họ server
    ("rust", "rs", "", "//", "", "", "rust"),
    ("typescript", "ts,tsx,js,jsx,mjs,cjs,mts,cts", "", "//", "", "", "typescript"),
    ("php", "php", "", "//", "", "", "php"),
    ("c", "c,h,cc,cpp,hpp,cs,go,java,kt,kts,swift,scala,dart,zig", "", "//", "", "", ""),
    ("css", "css", "", "", "/*", "*/", ""),
    ("scss", "scss,less", "", "//", "", "", ""),
    ("html", "html,htm,xml,svg,vue", "", "", "<!--", "-->", ""),
    ("json", "json", "", "", "", "", ""),
    ("hash", "py,rb,pl,sh,bash,zsh,fish,r,toml,yaml,yml,conf,mk,ps1,tf,ex,exs,nix", "makefile,gnumakefile,dockerfile,cmakelists.txt", "#", "", "", ""),
    ("sql", "sql", "", "--", "", "", ""),
    ("lua", "lua", "", "--", "", "", ""),
    ("lisp", "lisp,lsp,el,clj,cljs,scm", "", ";", "", "", ""),
    ("vim", "vim", "", "\"", "", "", ""),
    ("markdown", "md,markdown", "", "", "", "", ""),
];

fn languages() -> Extension {
    let text = |key: &str| Attribute::new(key, key, ValueType::Text, "");
    let attributes = vec![text("extensions"), text("file_names"), text("line_comment"), text("block_open"), text("block_close"), text("family")];
    let mut extension = Extension::new("language");
    extension.types = vec![ExtendedType::new("language", text_id("window.module.language"), &[], AttributeSet::new("language", text_id("window.module.language"), attributes))];
    extension.entities = LANGUAGES
        .iter()
        .map(|(id, extensions, names, line, open, close, family)| {
            Entity::new(EntityId::new("language", id))
                .with("extensions", *extensions)
                .with("file_names", *names)
                .with("line_comment", *line)
                .with("block_open", *open)
                .with("block_close", *close)
                .with("family", *family)
        })
        .collect();
    extension
}

/// Bảng ngôn ngữ cho package `editor`, đọc từ entity `language` trong registry.
pub fn language_table(registry: &Registry) -> editor::LanguageTable {
    let list = registry
        .entities_of("language")
        .filter_map(|entity| {
            let values = registry.resolved(&entity.id).ok()?;
            let text = |key: &str| match values.get(key) {
                Some(Value::Text(text)) => text.clone(),
                _ => String::new(),
            };
            let split = |key: &str| text(key).split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
            Some(editor::Language {
                id: entity.id.identity_value.clone(),
                extensions: split("extensions"),
                file_names: split("file_names"),
                line_comment: text("line_comment"),
                block_open: text("block_open"),
                block_close: text("block_close"),
                family: text("family"),
            })
        })
        .collect();
    editor::LanguageTable::new(list)
}

/// Mọi extension của bộ mẫu, chưa có layout.
pub fn extensions() -> Vec<Extension> {
    use SlotMode::*;
    let open = || Attribute::new("open", text_id("window.attribute.open"), ValueType::Flag, true);
    let width = || Attribute::new("width", text_id("window.attribute.width"), ValueType::Number { min: 120, max: 800 }, 230);
    let grouped = |key: &str, group: &str, attributes: Vec<Attribute>| {
        let mut set = AttributeSet::new(key, key, vec![]);
        set = set.with_child(AttributeSet::new(group, group, attributes));
        set
    };
    let setting = |key: &str, title: &str, value_type: ValueType, default: Value| {
        Attribute::new(key, title, value_type, default).setting()
    };
    let with_settings = |key: &str, title: &str, fits: &[&str], group: &str, attributes: Vec<Attribute>| {
        let mut extension = module(key, title, fits, vec![], vec![]);
        extension.types[0].attributes = grouped(key, group, attributes);
        extension
    };
    let widths = [2i64, 4, 8].map(|width| ChoiceOption { value: width.into(), title: width.to_string() }).to_vec();
    let mut theme = with_settings("theme", text_id("window.module.theme"), &[], "appearance", vec![
        setting("font_family", text_id("window.attribute.font_family"), ValueType::Text, "".into()),
        setting("font_size", text_id("window.attribute.font_size"), ValueType::Number { min: 8, max: 32 }, 15i64.into()),
        setting("language", text_id("window.attribute.ui_language"), ValueType::Choice(vec![
            ChoiceOption { value: "vn".into(), title: text_id("window.option.vn").into() },
            ChoiceOption { value: "en".into(), title: text_id("window.option.en").into() },
        ]), crate::i18n::system().code().into()),
    ]);
    // Theme có ổ `icons`: bộ icon cắm vào đó (ADR 0015).
    theme.types[0].slots = vec![slot("icons", "icons", AtMostOne, vec![])];
    let icon_theme = {
        let attributes = vec![
            Attribute::new("path", text_id("window.attribute.icon_path"), ValueType::Text, ""),
            Attribute::new("version", text_id("window.attribute.icon_version"), ValueType::Text, ""),
        ];
        let mut extension = Extension::new(crate::icons::engine::TYPE);
        extension.types = vec![ExtendedType::new(
            crate::icons::engine::TYPE,
            text_id("window.module.icon_theme"),
            &["icons"],
            AttributeSet::new("icon-theme", text_id("window.module.icon_theme"), attributes),
        )];
        extension
    };
    let file_view = with_settings("file_view", text_id("window.module.file_view"), &["view"], "preferences", vec![
        setting("indent_width", text_id("window.attribute.indent_width"), ValueType::Choice(widths), 4i64.into()),
        setting("indent_with_tabs", text_id("window.attribute.indent_with_tabs"), ValueType::Flag, false.into()),
        setting("line_numbers", text_id("window.attribute.line_numbers"), ValueType::Flag, true.into()),
        setting("highlight_line", text_id("window.attribute.highlight_line"), ValueType::Flag, true.into()),
        setting("suggest", text_id("window.attribute.suggest"), ValueType::Flag, true.into()),
        setting("auto_save", text_id("window.attribute.auto_save"), ValueType::Flag, true.into()),
        setting("keep_history", text_id("window.attribute.keep_history"), ValueType::Flag, true.into()),
    ]);
    // Vùng soạn thảo có ổ `language`: server ngôn ngữ cắm vào đó, lọc theo dimension `language` (ADR 0018).
    let mut file_view = file_view;
    file_view.types[0].slots = vec![slot("language", "language", All, vec![language()])];
    let language_servers = {
        let attributes = vec![
            Attribute::new("command", text_id("window.attribute.server_command"), ValueType::Text, ""),
            Attribute::new("enabled", text_id("window.attribute.server_enabled"), ValueType::Flag, true),
        ];
        let mut extension = Extension::new("language-server");
        extension.types = vec![ExtendedType::new(
            "language-server",
            text_id("window.module.language_server"),
            &["language"],
            AttributeSet::new("language-server", text_id("window.module.language_server"), attributes),
        )];
        for (name, family) in SERVERS {
            let id = EntityId::new("language-server", name);
            extension.entities.push(Entity::new(id.clone()));
            extension.relations.push(Relation::new(id, EntityId::main("file_view"), "language").with("language", family.code()));
        }
        extension
    };
    let terminal = with_settings("terminal", text_id("window.module.terminal"), &[], "preferences", vec![
        setting("terminal", text_id("window.attribute.terminal"), ValueType::Text, "".into()),
    ]);
    let colors = {
        let attributes = crate::theme::COLORS
            .iter()
            .map(|(key, color)| Attribute::new(key, &format!("theme.color.{key}"), ValueType::Color, *color))
            .collect();
        let mut extension = Extension::new("color-theme");
        extension.types =
            vec![ExtendedType::new("color-theme", text_id("window.module.color_theme"), &[], AttributeSet::new("colors", text_id("window.set.colors"), attributes))];
        extension.entities = vec![Entity::new(EntityId::new("color-theme", "github-light"))];
        extension
    };
    let commands = {
        let text = |key: &str| Attribute::new(key, key, ValueType::Text, "");
        let attributes = vec![
            text("title"),
            text("keys"),
            text("owner"),
            Attribute::new("focused", "focused", ValueType::Flag, false),
            text("aliases"),
        ];
        let mut extension = Extension::new("command");
        extension.types =
            vec![ExtendedType::new("command", text_id("window.module.command"), &[], AttributeSet::new("command", text_id("window.module.command"), attributes))];
        extension.entities = crate::keymap::COMMANDS
            .iter()
            .map(|command| {
                Entity::new(EntityId::new("command", command.name))
                    .with("title", format!("keymap.command.{}", command.name).as_str())
                    .with("keys", command.keys)
                    .with("owner", command.owner)
                    .with("focused", command.focused)
                    .with("aliases", command.aliases)
            })
            .collect();
        extension
    };
    vec![
        icon_theme,
        module(
            "window",
            text_id("window.module.window"),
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
        module("sidebar", text_id("window.module.sidebar"), &["view"], vec![
            slot("top", "item", All, vec![]),
            slot("body", "view", One, vec![Attribute::new("language", text_id("window.attribute.sidebar_language"), ValueType::Text, "").dimension()]),
            slot("bottom", "item", All, vec![]),
        ], vec![width()]),
        with_settings("explorer", text_id("window.module.explorer"), &["view"], "preferences", vec![
            setting("follow_file", text_id("window.attribute.follow_file"), ValueType::Flag, true.into()),
        ]),
        module("folder_search", text_id("window.module.folder_search"), &["view"], vec![], vec![]),
        module("switcher", text_id("window.module.switcher"), &["item"], vec![], vec![Attribute::new("of", text_id("window.attribute.of"), ValueType::Text, "")]),
        module("settings_button", text_id("window.module.settings_button"), &["item"], vec![], vec![]),
        module("status_bar", text_id("window.module.status_bar"), &["view"], vec![
            slot("left", "item", All, vec![]),
            slot("right", "item", All, vec![]),
        ], vec![]),
        module("breadcrumb", text_id("window.module.breadcrumb"), &["item"], vec![], vec![]),
        module("notice", text_id("window.module.notice"), &["item"], vec![], vec![]),
        module("cursor_info", text_id("window.module.cursor_info"), &["item"], vec![], vec![]),
        module("command_box", text_id("window.module.command_box"), &["view"], vec![slot("prompt", "prompt", AtMostOne, vec![])], vec![]),
        module("quick_open", text_id("window.module.quick_open"), &["prompt"], vec![], vec![]),
        module("open_folder", text_id("window.module.open_folder"), &["prompt"], vec![], vec![]),
        module("recent_folders", text_id("window.module.recent_folders"), &["prompt"], vec![], vec![]),
        module("find", text_id("window.module.find"), &["prompt"], vec![], vec![]),
        module("replace", text_id("window.module.replace"), &["prompt"], vec![], vec![]),
        module("save_as", text_id("window.module.save_as"), &["prompt"], vec![], vec![]),
        theme,
        file_view,
        terminal,
        module("settings", text_id("window.module.settings"), &["view"], vec![], vec![]),
        module("tab_bar", text_id("window.module.tab_bar"), &["view"], vec![], vec![]),
        module("unsaved_dialog", text_id("window.module.unsaved_dialog"), &["view"], vec![], vec![]),
        colors,
        commands,
        languages(),
        module("code_action", text_id("window.module.code_action"), &["prompt"], vec![], vec![]),
        module("language_status", text_id("window.module.language_status"), &["item"], vec![], vec![]),
        language_servers,
    ]
}


/// Cài danh mục, áp layout đi kèm rồi layout của người dùng (nếu có). Trả registry và mọi lỗi để báo.
/// Mục lỗi bị bỏ, mục khác vẫn áp dụng. Không bao giờ thất bại: layout đi kèm sai là lỗi lập trình, được test chặn.
pub fn registry(user: Option<&std::path::Path>) -> (Registry, Vec<String>) {
    let mut registry = Registry::default();
    let mut errors = Vec::new();
    for extension in extensions() {
        if let Err(error) = registry.install(extension) {
            errors.push(tf("window.error.install", &[&entity_error(&error)]));
        }
    }
    match crate::window::layout::parse(BUNDLED) {
        Ok(entries) => {
            for (module, error) in registry.apply_layout(&entries, &REQUIRED) {
                errors.push(tf("window.error.bundled_module", &[module.as_str(), entity_error(&error).as_str()]));
            }
        }
        Err(error) => errors.push(tf("window.error.bundled", &[&error.to_string()])),
    }
    if let Some(path) = user {
        match crate::window::layout::read_user_file(path) {
            Ok(Some((entries, item_errors))) => {
                errors.extend(item_errors.into_iter().map(|e| format!("layout.json: {e}")));
                for (module, error) in registry.apply_layout(&entries, &REQUIRED) {
                    errors.push(format!("layout.json: {module}: {}", entity_error(&error)));
                }
            }
            Ok(None) => {}
            Err(error) => errors.push(error),
        }
    }
    (registry, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_layout_applies_without_errors() {
        let (registry, errors) = registry(None);
        assert!(errors.is_empty(), "{errors:?}");
        let sidebar = registry.place_of(&EntityId::main("sidebar"));
        assert!(sidebar.is_some(), "sidebar phải có chỗ cắm");
    }

    #[test]
    fn a_missing_user_file_changes_nothing() {
        let missing = std::path::Path::new("/nonexistent/yisus-test/layout.json");
        let (_, errors) = registry(Some(missing));
        assert!(errors.is_empty(), "{errors:?}");
    }
}
