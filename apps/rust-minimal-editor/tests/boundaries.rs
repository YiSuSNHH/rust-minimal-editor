//! Kiểm ranh giới của mục 2 và 4 của plan `2026-12-26-editor-modules`: Y1, Y2, Y4.
//! Đọc mã nguồn, không chạy app.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/rust/editor/src")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("đọc thư mục") {
        let path = entry.expect("mục thư mục").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Y1: thư mục module (thư mục cấp một, không phải tầng `domain`/`service`/`engine`) chỉ có
/// `mod.rs`, và các file hoặc thư mục con có tên `handler`, `view`, `domain`, `service`, `engine`.
#[test]
fn y1_module_folders_hold_only_the_allowed_names() {
    let allowed = ["handler", "view", "domain", "service", "engine"];
    let mut bad = Vec::new();
    for entry in fs::read_dir(root()).expect("đọc thư mục") {
        let path = entry.expect("mục thư mục").path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !path.is_dir() || allowed.contains(&name.as_str()) {
            continue;
        }
        for child in fs::read_dir(&path).expect("đọc thư mục module") {
            let child = child.expect("mục con").path();
            let child_name = child.file_name().unwrap().to_string_lossy().to_string();
            let stem = child_name.trim_end_matches(".rs");
            if child_name == "mod.rs" || allowed.contains(&stem) {
                continue;
            }
            bad.push(child.display().to_string());
        }
    }
    assert!(bad.is_empty(), "file không đúng tên Y1: {bad:#?}");
}

/// Y2: package editor không dùng egui, không gọi std::fs.
#[test]
fn y2_the_editor_package_has_no_ui_or_direct_file_access() {
    let mut files = Vec::new();
    rust_files(&root(), &mut files);
    let mut bad = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("đọc file");
        let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for needle in ["egui", "eframe", "std::fs"] {
            if code.contains(needle) {
                bad.push(format!("{}: {needle}", file.display()));
            }
        }
    }
    assert!(bad.is_empty(), "package editor dùng thứ không được phép: {bad:#?}");
}

/// Y4: `window/` không chứa tên module nào (ngoài catalog và module định nghĩa).
#[test]
fn y4_the_window_frame_names_no_module() {
    let names = ["explorer", "folder_search", "switcher", "settings_button", "status_bar", "breadcrumb", "notice", "cursor_info", "command_box", "quick_open", "recent_folders", "find", "replace", "save_as", "file_view", "settings", "tab_bar", "unsaved_dialog", "sidebar"];
    let frame = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/window");
    let mut bad = Vec::new();
    for file in ["domain.rs", "engine.rs", "service.rs", "view.rs"] {
        let text = fs::read_to_string(frame.join(file)).expect("đọc file khung");
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for name in names {
            if code.contains(&format!("\"{name}\"")) {
                bad.push(format!("{file}: {name}"));
            }
        }
    }
    assert!(bad.is_empty(), "khung biết tên module: {bad:#?}");
}
