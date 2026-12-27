//! Đọc `layout/editor.jsonc` thành danh sách `LayoutEntry`. Việc áp dụng nằm ở registry, không ở đây.
//! JSONC ở đây chỉ hỗ trợ comment `//` tới hết dòng. `//` nằm trong chuỗi thì giữ nguyên.

use crate::i18n::{t, tf};
use yisus_core_entity::{LayoutEntry, Value, Values};

/// Bỏ comment `//` ngoài chuỗi. Giữ nguyên xuống dòng để báo lỗi đúng dòng.
pub fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            // Bỏ tới hết dòng, giữ ký tự xuống dòng.
            for next in chars.by_ref() {
                if next == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn value_of(json: &serde_json::Value) -> Result<Value, String> {
    match json {
        serde_json::Value::String(text) => Ok(Value::Text(text.clone())),
        serde_json::Value::Bool(flag) => Ok(Value::Flag(*flag)),
        serde_json::Value::Number(number) => number
            .as_i64()
            .map(Value::Number)
            .ok_or_else(|| tf("window.layout.bad_number", &[&number.to_string()])),
        other => Err(tf("window.layout.bad_value", &[&other.to_string()])),
    }
}

fn values_of(json: Option<&serde_json::Value>) -> Result<Values, String> {
    let Some(json) = json else {
        return Ok(Values::new());
    };
    let object = json
        .as_object()
        .ok_or_else(|| tf("window.layout.not_object", &[&json.to_string()]))?;
    object
        .iter()
        .map(|(key, value)| value_of(value).map(|value| (key.clone(), value)))
        .collect()
}

/// Đọc toàn bộ layout, nhưng lỗi của từng mục được trả riêng: `Err("module: lỗi")`.
/// Lỗi cú pháp của cả file thì trả lỗi cho cả file.
pub fn parse_each(text: &str) -> Result<Vec<Result<LayoutEntry, String>>, String> {
    let json: serde_json::Value =
        serde_json::from_str(&strip_comments(text)).map_err(|error| error.to_string())?;
    let items = json
        .as_object()
        .ok_or_else(|| t("window.layout.top_object").to_string())?;
    Ok(items
        .iter()
        .map(|(module, item)| parse_item(module, item))
        .collect())
}

/// Đọc toàn bộ layout. Chỉ cần một mục lỗi là trả lỗi cho cả file (dùng cho file đi kèm app).
pub fn parse(text: &str) -> Result<Vec<LayoutEntry>, String> {
    parse_each(text)?.into_iter().collect()
}

/// Một mục layout. Lỗi được ghi kèm tên module.
pub fn parse_item(module: &str, item: &serde_json::Value) -> Result<LayoutEntry, String> {
    {
        let object = item
            .as_object()
            .ok_or_else(|| tf("window.layout.item_object", &[module]))?;
        let mut entry = LayoutEntry::new(module);
        entry.enabled = object.get("enabled").and_then(serde_json::Value::as_bool);
        if let Some(plug) = object.get("plug") {
            let plug = plug
                .as_str()
                .ok_or_else(|| tf("window.layout.plug_string", &[module]))?;
            entry.place =
                Some(LayoutEntry::parse_plug(plug).ok_or_else(|| {
                    tf("window.layout.plug_shape", &[module, plug])
                })?);
        }
        entry.set = values_of(object.get("set")).map_err(|error| format!("{module}: {error}"))?;
        for (key, value) in object {
            if matches!(key.as_str(), "plug" | "enabled" | "set") {
                continue;
            }
            let value = value_of(value).map_err(|error| format!("{module}.{key}: {error}"))?;
            entry.relation.insert(key.clone(), value);
        }
        Ok(entry)
    }
}

/// Lớp layout của người dùng đè lên bản đi kèm. Đọc file: không có thì không có lớp nào, lỗi thì báo.
/// Mục lỗi bị bỏ, các mục khác vẫn áp dụng. Trả về `(mục đúng, lỗi)`.
pub fn user_layer(text: &str) -> Result<(Vec<LayoutEntry>, Vec<String>), String> {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for item in parse_each(text)? {
        match item {
            Ok(entry) => entries.push(entry),
            Err(error) => errors.push(error),
        }
    }
    Ok((entries, errors))
}

/// Một lớp layout đã đọc: các mục đúng và danh sách lỗi của từng mục.
pub type UserLayer = (Vec<LayoutEntry>, Vec<String>);

/// Đọc `layout.json` của người dùng nếu có. Không có file thì trả `None`, không phải lỗi.
/// File có nhưng không đọc được hoặc cú pháp sai thì trả lỗi kèm đường dẫn.
pub fn read_user_file(
    path: &std::path::Path,
) -> Result<Option<UserLayer>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => user_layer(&text)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_go_but_slashes_inside_strings_stay() {
        let text =
            "[ // đầu\n { \"module\": \"x\", \"set\": { \"url\": \"http://a\" } } // cuối\n]";
        assert_eq!(strip_comments(text).lines().count(), 3);
        assert!(strip_comments(text).contains("http://a"));
    }

    #[test]
    fn escaped_quote_does_not_end_the_string() {
        let text = r#"{"a": "b\"//c"} // đuôi"#;
        assert!(strip_comments(text).contains("b\\\"//c"));
    }

    #[test]
    fn parses_plug_relation_set_and_enabled() {
        let text = r#"{
            // ghi chú
            "sidebar": { "plug": "window.left", "order": 1, "set": { "width": 230 } },
            "explorer": { "enabled": false }
        }"#;
        let entries = parse(text).expect("đọc được");
        assert_eq!(entries.len(), 2);
        let sidebar = entries
            .iter()
            .find(|entry| entry.module == "sidebar")
            .expect("có sidebar");
        assert_eq!(sidebar.place, Some(("window".into(), "left".into())));
        assert_eq!(sidebar.relation.get("order"), Some(&Value::Number(1)));
        assert_eq!(sidebar.set.get("width"), Some(&Value::Number(230)));
        let explorer = entries
            .iter()
            .find(|entry| entry.module == "explorer")
            .expect("có explorer");
        assert_eq!(explorer.enabled, Some(false));
        assert_eq!(explorer.place, None, "không ghi plug thì giữ chỗ cũ");
    }

    #[test]
    fn a_bad_user_entry_is_dropped_and_the_others_still_apply() {
        let text = r#"{"a": {"plug": "w.l"}, "b": {"plug": "nodot"}, "c": {"enabled": false}}"#;
        let (entries, errors) = user_layer(text).expect("cú pháp đúng");
        assert_eq!(
            entries
                .iter()
                .map(|e| e.module.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("b:"), "{errors:?}");
    }

    #[test]
    fn syntax_error_in_the_file_is_reported_for_the_whole_file() {
        assert!(user_layer("{ không đóng").is_err());
    }

    #[test]
    fn bad_plug_and_non_object_entries_are_reported_by_module() {
        assert!(
            parse(r#"{"a": {"plug": "nodot"}}"#)
                .unwrap_err()
                .contains("a:")
        );
        assert!(parse(r#"{"a": 3}"#).unwrap_err().contains("a:"));
        assert!(parse("[]").unwrap_err().contains("object"));
    }

    #[test]
    fn a_list_value_is_refused_with_its_key() {
        let error = parse(r#"{"a": {"set": {"x": [1]}}}"#).unwrap_err();
        assert!(error.starts_with("a:"), "{error}");
        assert!(
            parse(r#"{"a": {"order": [1]}}"#)
                .unwrap_err()
                .contains("a.order")
        );
    }

    /// File đi kèm app phải đọc được. Lỗi ở đây là lỗi lập trình.
    #[test]
    fn the_bundled_layout_parses() {
        let entries =
            parse(include_str!("../../layout/editor.jsonc")).expect("layout đi kèm phải đọc được");
        assert_eq!(entries.len(), 22, "19 mục như mục 5.2 của plan, cộng code_action, language_status (ADR 0018) và open_folder");
        let switcher = entries
            .iter()
            .find(|entry| entry.module == "switcher")
            .expect("có switcher");
        assert_eq!(switcher.place, Some(("sidebar".into(), "top".into())));
    }

    #[test]
    fn a_missing_user_file_is_not_an_error() {
        let path = std::env::temp_dir().join("yisus-no-such-layout-file.jsonc");
        assert_eq!(read_user_file(&path), Ok(None));
    }

    #[test]
    fn a_user_file_is_read_and_its_bad_entries_reported() {
        let path =
            std::env::temp_dir().join(format!("yisus-layout-test-{}.jsonc", std::process::id()));
        std::fs::write(
            &path,
            r#"{"explorer": {"plug": "sidebar.body", "order": 9}, "x": {"plug": "bad"}}"#,
        )
        .unwrap();
        let read = read_user_file(&path);
        std::fs::remove_file(&path).ok();
        let (entries, errors) = read.expect("đọc được").expect("có file");
        assert_eq!(entries.len(), 1);
        assert_eq!(errors.len(), 1);
    }
}
