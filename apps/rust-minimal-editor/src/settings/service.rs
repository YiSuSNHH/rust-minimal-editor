//! Cài đặt của người dùng: các attribute đánh dấu là cài đặt trong khai báo của module, và giá
//! trị người dùng đã đổi. Không đọc hay ghi file.

use crate::i18n::tf;
use std::collections::BTreeMap;
use std::fmt;

use yisus_core_entity::{Extension, Value, ValueType};

/// Một mục cài đặt.
pub struct Field {
    /// Module nhận giá trị qua `configure`.
    pub module: String,
    /// Nhóm trong file, ví dụ `appearance`.
    pub group: String,
    pub key: String,
    /// `nhóm.mục`, ví dụ `appearance.font_size`.
    pub full: String,
    pub title: String,
    pub value_type: ValueType,
    pub default: Value,
}

/// Lý do một mục cài đặt bị bỏ qua. Giá trị bị bỏ chỉ là mục đó, các mục khác vẫn dùng.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    UnknownKey { key: String },
    /// Mục đúng tên nhưng giá trị không hợp lệ.
    BadValue { key: String },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey { key } => f.write_str(&tf("settings.unknown_setting", &[key])),
            Self::BadValue { key } => f.write_str(&tf("settings.bad_value", &[key])),
        }
    }
}

/// Một giá trị vừa đổi: khung đưa nó tới module này.
#[derive(Debug, PartialEq, Eq)]
pub struct Changed {
    pub module: String,
    pub key: String,
    pub value: Value,
}

pub struct Settings {
    fields: Vec<Field>,
    /// Chỉ giữ giá trị khác mặc định.
    values: BTreeMap<String, Value>,
}

impl Settings {
    /// Gom mọi attribute là cài đặt. Tên bộ con là tên nhóm trong file.
    pub fn new(extensions: Vec<Extension>) -> Self {
        let mut fields = Vec::new();
        for extended_type in extensions.into_iter().flat_map(|extension| extension.types) {
            for set in &extended_type.attributes.children {
                for attribute in set.attributes.iter().filter(|attribute| attribute.is_setting) {
                    fields.push(Field {
                        module: extended_type.key.clone(),
                        group: set.key.clone(),
                        key: attribute.key.clone(),
                        full: format!("{}.{}", set.key, attribute.key),
                        title: attribute.title.clone(),
                        value_type: attribute.value_type.clone(),
                        default: attribute.default.clone(),
                    });
                }
            }
        }
        Self { fields, values: BTreeMap::new() }
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    fn field(&self, full: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.full == full)
    }

    /// Giá trị người dùng đã đổi. `None` là đang dùng mặc định.
    pub fn changed(&self, full: &str) -> Option<&Value> {
        self.values.get(full)
    }

    /// Giá trị đang dùng, viết thành chữ.
    pub fn text(&self, full: &str) -> String {
        let value = self.values.get(full).or_else(|| self.field(full).map(|field| &field.default));
        match value {
            Some(Value::Text(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::Flag(flag)) => flag.to_string(),
            None => String::new(),
        }
    }

    /// Đặt một mục theo tên dạng `nhóm.mục`. Giá trị sai thì giữ nguyên mục đó và trả lỗi.
    pub fn set(&mut self, full: &str, text: &str) -> Result<Changed, SettingsError> {
        let field = self.field(full).ok_or_else(|| SettingsError::UnknownKey { key: full.into() })?;
        let bad = || SettingsError::BadValue { key: full.into() };
        let number = || text.parse::<i64>().map(Value::Number).map_err(|_| bad());
        let value = match &field.value_type {
            ValueType::Number { .. } => number()?,
            ValueType::Choice(options) if matches!(options.first().map(|o| &o.value), Some(Value::Number(_))) => number()?,
            ValueType::Flag => match text {
                "true" => Value::Flag(true),
                "false" => Value::Flag(false),
                _ => return Err(bad()),
            },
            _ => Value::Text(text.trim().to_string()),
        };
        if !field.value_type.accepts(&value) {
            return Err(bad());
        }
        let changed = Changed { module: field.module.clone(), key: field.key.clone(), value: value.clone() };
        if value == field.default {
            self.values.remove(full);
        } else {
            self.values.insert(full.into(), value);
        }
        Ok(changed)
    }

    /// Các cặp `(khóa, giá trị)` khác mặc định. Mục có mặc định thì không ghi.
    #[cfg(test)]
    pub fn overrides(&self) -> Vec<(String, Value)> {
        self.values.iter().map(|(key, value)| (key.clone(), value.clone())).collect()
    }

    /// Mọi giá trị khác mặc định, để đưa cho module lúc khởi động.
    pub fn changes(&self) -> Vec<Changed> {
        self.fields
            .iter()
            .filter_map(|field| {
                let value = self.values.get(&field.full)?.clone();
                Some(Changed { module: field.module.clone(), key: field.key.clone(), value })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Settings {
        Settings::new(crate::window::catalog::extensions())
    }

    #[test]
    fn values_outside_the_range_keep_the_old_value() {
        let mut settings = fresh();
        for bad in ["7", "33", "abc"] {
            assert!(settings.set("appearance.font_size", bad).is_err(), "{bad}");
        }
        assert_eq!(settings.text("appearance.font_size"), "15");
        settings.set("appearance.font_size", "24").unwrap();
        assert_eq!(settings.text("appearance.font_size"), "24");
    }

    #[test]
    fn indent_width_accepts_only_listed_widths() {
        let mut settings = fresh();
        assert!(settings.set("preferences.indent_width", "3").is_err());
        settings.set("preferences.indent_width", "8").unwrap();
        assert_eq!(settings.text("preferences.indent_width"), "8");
    }

    #[test]
    fn unknown_key_and_bad_bool_are_reported() {
        let mut settings = fresh();
        assert_eq!(
            settings.set("appearance.theme", "dark"),
            Err(SettingsError::UnknownKey { key: "appearance.theme".into() })
        );
        assert!(settings.set("preferences.line_numbers", "yes").is_err());
    }

    #[test]
    fn overrides_hold_only_changed_values() {
        let mut settings = fresh();
        assert!(settings.overrides().is_empty());
        settings.set("appearance.font_size", "20").unwrap();
        settings.set("preferences.terminal", "kitty").unwrap();
        assert_eq!(
            settings.overrides(),
            [
                ("appearance.font_size".to_string(), Value::Number(20)),
                ("preferences.terminal".to_string(), Value::Text("kitty".into()))
            ]
        );
        settings.set("appearance.font_size", "15").unwrap();
        assert_eq!(settings.overrides().len(), 1);
    }
}
