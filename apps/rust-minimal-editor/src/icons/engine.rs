//! Đọc gói icon từ `~/.config/rust-minimal-editor/extensions/`. Một gói là thư mục có `package.json`
//! theo kiểu VS Code, khai báo `contributes.iconThemes`. Gói chỉ là dữ liệu, không chạy mã.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use yisus_core_entity::{Entity, EntityId, Extension, Registry, Relation, Values};

use super::domain::{IconSet, normalize};
use crate::i18n::tf;

/// Loại entity của bộ icon, và ổ của theme nhận nó.
pub const TYPE: &str = "icon-theme";
pub const THEME: &str = "theme";
pub const SLOT: &str = "icons";

#[derive(Debug, PartialEq, Eq)]
pub struct Package {
    /// Tên gói, dùng làm khóa extension. Ví dụ `material-icon-theme`.
    pub name: String,
    /// Mã bộ trong `iconThemes`, dùng làm danh tính entity.
    pub id: String,
    pub version: String,
    /// Đường dẫn tới manifest JSON của bộ.
    pub manifest: PathBuf,
}

/// Đọc `package.json` của một gói. `dir` là thư mục chứa nó.
pub fn parse_package(text: &str, dir: &Path) -> Result<Package, String> {
    let json: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let text_of = |value: Option<&Value>, what: &str| {
        value.and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("thiếu {what}"))
    };
    let name = text_of(json.get("name"), "name")?;
    let version = json.get("version").and_then(Value::as_str).unwrap_or_default().to_string();
    let first = json
        .get("contributes")
        .and_then(|contributes| contributes.get("iconThemes"))
        .and_then(Value::as_array)
        .and_then(|themes| themes.first())
        .ok_or_else(|| "không khai báo iconThemes".to_string())?;
    let id = text_of(first.get("id"), "iconThemes[0].id")?;
    let path = text_of(first.get("path"), "iconThemes[0].path")?;
    Ok(Package { name, id, version, manifest: normalize(dir, &path) })
}

/// Đọc mọi gói trong `dir`, theo thứ tự tên thư mục. Gói hỏng thì ghi lỗi và bỏ qua.
pub fn packages(dir: &Path) -> (Vec<Package>, Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
    };
    let mut folders: Vec<PathBuf> = entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).filter(|p| p.is_dir()).collect();
    folders.sort();
    let mut found = Vec::new();
    let mut errors = Vec::new();
    for folder in folders {
        let outcome = fs::read_to_string(folder.join("package.json"))
            .map_err(|error| error.to_string())
            .and_then(|text| parse_package(&text, &folder));
        match outcome {
            Ok(package) => found.push(package),
            Err(error) => errors.push(tf("window.error.icon_package", &[&folder.display().to_string(), &error])),
        }
    }
    (found, errors)
}

/// Extension của một gói. Chỉ gói đầu tiên được cắm vào `theme.icons`; các gói sau có entity nhưng chưa cắm.
pub fn extension(package: &Package, plugged: bool) -> Extension {
    let id = EntityId::new(TYPE, &package.id);
    let mut extension = Extension::new(&package.name);
    extension.entities = vec![Entity::new(id.clone())
        .with("path", package.manifest.to_string_lossy().as_ref())
        .with("version", package.version.as_str())];
    if plugged {
        extension.relations = vec![Relation::new(id, EntityId::main(THEME), SLOT)];
    }
    extension
}

/// Cài mọi gói trong `dir` vào registry. Trả lỗi để báo cho người dùng.
pub fn install(registry: &mut Registry, dir: &Path) -> Vec<String> {
    let (found, mut errors) = packages(dir);
    for (index, package) in found.iter().enumerate() {
        if let Err(error) = registry.install(extension(package, index == 0)) {
            errors.push(tf("window.error.icon_package", &[&package.name, &crate::notice::entity_error(&error)]));
        }
    }
    errors
}

/// Bộ icon đang cắm vào `theme.icons`, đọc manifest của nó. Không có thì `None`.
pub fn from_registry(registry: &Registry) -> Option<IconSet> {
    let relation = registry.related(&EntityId::main(THEME), SLOT, &Values::new()).ok()?.into_iter().next()?;
    let values = registry.resolved(&relation.entity).ok()?;
    let manifest = match values.get("path")? {
        yisus_core_entity::Value::Text(path) => PathBuf::from(path),
        _ => return None,
    };
    let text = fs::read_to_string(&manifest).ok()?;
    IconSet::parse(&text, manifest.parent()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = r#"{
        "name": "material-icon-theme",
        "version": "5.41.0",
        "contributes": { "iconThemes": [ { "id": "material", "path": "./dist/material-icons.json" } ] }
    }"#;

    /// Gói giả trong thư mục tạm: `package.json`, một manifest và một icon.
    fn package_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yisus-icons-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("material/dist")).unwrap();
        fs::create_dir_all(dir.join("material/icons")).unwrap();
        fs::write(dir.join("material/package.json"), PACKAGE).unwrap();
        fs::write(
            dir.join("material/dist/material-icons.json"),
            r#"{"iconDefinitions": {"rust": {"iconPath": "./../icons/rust.svg"}}, "fileExtensions": {"rs": "rust"}}"#,
        )
        .unwrap();
        fs::write(dir.join("material/icons/rust.svg"), "<svg/>").unwrap();
        dir
    }

    #[test]
    fn a_package_names_its_theme_and_manifest() {
        let package = parse_package(PACKAGE, Path::new("/x/material")).unwrap();
        assert_eq!(package.name, "material-icon-theme");
        assert_eq!(package.id, "material");
        assert_eq!(package.manifest, PathBuf::from("/x/material/dist/material-icons.json"));
        assert!(parse_package("{}", Path::new("/x")).is_err());
    }

    #[test]
    fn a_plugged_theme_reaches_the_explorer_through_theme_icons() {
        let dir = package_dir("plug");
        let mut registry = crate::window::catalog::registry(None).0;
        let errors = install(&mut registry, &dir);
        assert!(errors.is_empty(), "{errors:?}");
        let set = from_registry(&registry).expect("bộ icon đã cắm");
        assert_eq!(set.file("main.rs"), Some(dir.join("material/icons/rust.svg").as_path()));
        assert_eq!(set.file("notes.txt"), None);
    }

    #[test]
    fn without_a_package_there_is_no_theme_and_nothing_breaks() {
        let dir = std::env::temp_dir().join(format!("yisus-icons-none-{}", std::process::id()));
        let mut registry = crate::window::catalog::registry(None).0;
        assert!(install(&mut registry, &dir).is_empty());
        assert!(from_registry(&registry).is_none());
    }

    #[test]
    fn a_broken_package_is_reported_and_skipped() {
        let dir = std::env::temp_dir().join(format!("yisus-icons-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("broken")).unwrap();
        fs::write(dir.join("broken/package.json"), "{").unwrap();
        let (found, errors) = packages(&dir);
        assert!(found.is_empty());
        assert_eq!(errors.len(), 1);
    }
}
