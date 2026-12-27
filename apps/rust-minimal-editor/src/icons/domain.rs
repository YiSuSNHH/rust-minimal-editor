//! Chọn icon cho một file hoặc thư mục từ manifest của bộ icon kiểu VS Code. Không đọc đĩa.
//!
//! Thứ tự tra: tên file đầy đủ, rồi đuôi dài nhất (`test.ts` trước `ts`), rồi icon mặc định.
//! Mục của bản sáng đè lên mục chung, vì app dùng theme sáng.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

#[derive(Debug, Default)]
pub struct IconSet {
    definitions: HashMap<String, PathBuf>,
    file_names: HashMap<String, String>,
    file_extensions: HashMap<String, String>,
    folder_names: HashMap<String, String>,
    folder_names_expanded: HashMap<String, String>,
    file: Option<String>,
    folder: Option<String>,
    folder_expanded: Option<String>,
}

impl IconSet {
    /// `text` là nội dung manifest, `dir` là thư mục chứa nó. `iconPath` tính từ đây.
    pub fn parse(text: &str, dir: &Path) -> Result<Self, String> {
        let json: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let definitions = json
            .get("iconDefinitions")
            .and_then(Value::as_object)
            .ok_or_else(|| "thiếu iconDefinitions".to_string())?;
        let mut set = Self::default();
        for (name, definition) in definitions {
            let path = definition
                .get("iconPath")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{name}: thiếu iconPath"))?;
            set.definitions.insert(name.clone(), normalize(dir, path));
        }
        set.absorb(&json);
        if let Some(light) = json.get("light") {
            set.absorb(light);
        }
        Ok(set)
    }

    fn absorb(&mut self, source: &Value) {
        let map = |key: &str| -> HashMap<String, String> {
            source
                .get(key)
                .and_then(Value::as_object)
                .map(|object| {
                    object
                        .iter()
                        .filter_map(|(k, v)| v.as_str().map(|v| (k.to_lowercase(), v.to_string())))
                        .collect()
                })
                .unwrap_or_default()
        };
        self.file_names.extend(map("fileNames"));
        self.file_extensions.extend(map("fileExtensions"));
        self.folder_names.extend(map("folderNames"));
        self.folder_names_expanded.extend(map("folderNamesExpanded"));
        let text = |key: &str| source.get(key).and_then(Value::as_str).map(str::to_string);
        if let Some(name) = text("file") {
            self.file = Some(name);
        }
        if let Some(name) = text("folder") {
            self.folder = Some(name);
        }
        if let Some(name) = text("folderExpanded") {
            self.folder_expanded = Some(name);
        }
    }

    /// Icon của một file theo tên.
    pub fn file(&self, name: &str) -> Option<&Path> {
        let lower = name.to_lowercase();
        let by_extension = lower
            .match_indices('.')
            .find_map(|(at, _)| self.file_extensions.get(&lower[at + 1..]));
        let key = self.file_names.get(&lower).or(by_extension).or(self.file.as_ref())?;
        self.definitions.get(key).map(PathBuf::as_path)
    }

    /// Icon của một thư mục, đang đóng hoặc đang mở.
    pub fn folder(&self, name: &str, open: bool) -> Option<&Path> {
        let lower = name.to_lowercase();
        let (names, default) = if open {
            (&self.folder_names_expanded, self.folder_expanded.as_ref())
        } else {
            (&self.folder_names, self.folder.as_ref())
        };
        let key = names.get(&lower).or(default)?;
        self.definitions.get(key).map(PathBuf::as_path)
    }
}

/// Ghép `dir` với đường dẫn tương đối và rút gọn `.` và `..` mà không đụng đĩa.
pub fn normalize(dir: &Path, relative: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in Path::new(relative).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "iconDefinitions": {
            "rust": { "iconPath": "./../icons/rust.svg" },
            "rust-light": { "iconPath": "./../icons/rust-light.svg" },
            "ts": { "iconPath": "./../icons/ts.svg" },
            "test-ts": { "iconPath": "./../icons/test-ts.svg" },
            "cargo": { "iconPath": "./../icons/cargo.svg" },
            "folder": { "iconPath": "./../icons/folder.svg" },
            "folder-open": { "iconPath": "./../icons/folder-open.svg" },
            "src": { "iconPath": "./../icons/folder-src.svg" },
            "file": { "iconPath": "./../icons/file.svg" }
        },
        "file": "file",
        "folder": "folder",
        "folderExpanded": "folder-open",
        "fileExtensions": { "rs": "rust", "ts": "ts", "test.ts": "test-ts" },
        "fileNames": { "cargo.toml": "cargo" },
        "folderNames": { "src": "src" },
        "light": { "fileExtensions": { "rs": "rust-light" } }
    }"#;

    fn set() -> IconSet {
        IconSet::parse(MANIFEST, Path::new("/pkg/dist")).unwrap()
    }

    #[test]
    fn paths_are_relative_to_the_manifest_folder() {
        assert_eq!(set().file("x.ts"), Some(Path::new("/pkg/icons/ts.svg")));
        assert_eq!(normalize(Path::new("/a/b"), "./../c/d.svg"), PathBuf::from("/a/c/d.svg"));
    }

    #[test]
    fn whole_name_then_longest_extension_then_default() {
        let set = set();
        assert_eq!(set.file("Cargo.toml"), Some(Path::new("/pkg/icons/cargo.svg")));
        assert_eq!(set.file("a.test.ts"), Some(Path::new("/pkg/icons/test-ts.svg")));
        assert_eq!(set.file("a.ts"), Some(Path::new("/pkg/icons/ts.svg")));
        assert_eq!(set.file("README"), Some(Path::new("/pkg/icons/file.svg")));
    }

    #[test]
    fn light_entries_win_over_the_shared_ones() {
        assert_eq!(set().file("main.rs"), Some(Path::new("/pkg/icons/rust-light.svg")));
    }

    #[test]
    fn folders_switch_between_closed_and_open() {
        let set = set();
        assert_eq!(set.folder("src", false), Some(Path::new("/pkg/icons/folder-src.svg")));
        assert_eq!(set.folder("docs", false), Some(Path::new("/pkg/icons/folder.svg")));
        assert_eq!(set.folder("docs", true), Some(Path::new("/pkg/icons/folder-open.svg")));
    }

    #[test]
    fn a_broken_manifest_is_refused() {
        assert!(IconSet::parse("{", Path::new("/p")).is_err());
        assert!(IconSet::parse("{}", Path::new("/p")).is_err());
        assert!(IconSet::parse(r#"{"iconDefinitions": {"x": {}}}"#, Path::new("/p")).is_err());
    }
}
