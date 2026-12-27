//! Giá trị và kiểu giá trị.

use std::collections::BTreeMap;

/// Dạng thuần của một giá trị, khớp với những gì TOML hoặc JSON đọc ra được.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(i64),
    Flag(bool),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self::Number(number)
    }
}

impl From<bool> for Value {
    fn from(flag: bool) -> Self {
        Self::Flag(flag)
    }
}

/// Giá trị theo khóa attribute. Khóa không có mặt nghĩa là đang dùng mặc định.
pub type Values = BTreeMap<String, Value>;

/// Một lựa chọn trong `ValueType::Choice`. `title` là chữ hiện cho người dùng.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: Value,
    pub title: String,
}

/// Quy tắc của một giá trị. Trang cài đặt chọn ô nhập theo kiểu này.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueType {
    Text,
    /// Số nguyên trong khoảng, tính cả hai đầu.
    Number { min: i64, max: i64 },
    Flag,
    /// Một trong các lựa chọn cho sẵn. Có thể là số.
    Choice(Vec<ChoiceOption>),
    /// Màu dạng `#rrggbb`.
    Color,
}

impl ValueType {
    pub fn accepts(&self, value: &Value) -> bool {
        match (self, value) {
            (Self::Text, Value::Text(_)) | (Self::Flag, Value::Flag(_)) => true,
            (Self::Number { min, max }, Value::Number(number)) => (min..=max).contains(&number),
            (Self::Choice(options), value) => options.iter().any(|option| &option.value == value),
            (Self::Color, Value::Text(text)) => text
                .strip_prefix('#')
                .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_type_accepts_only_its_own_values() {
        let size = ValueType::Number { min: 8, max: 32 };
        assert!(size.accepts(&8.into()) && size.accepts(&32.into()));
        assert!(!size.accepts(&7.into()) && !size.accepts(&33.into()) && !size.accepts(&"8".into()));

        let side = ValueType::Choice(vec![
            ChoiceOption { value: "left".into(), title: "Trái".into() },
            ChoiceOption { value: 4.into(), title: "4".into() },
        ]);
        assert!(side.accepts(&"left".into()) && side.accepts(&4.into()) && !side.accepts(&"top".into()));

        assert!(ValueType::Color.accepts(&"#cf222e".into()));
        for bad in ["cf222e", "#cf222", "#cf222g", "#đỏđỏ", ""] {
            assert!(!ValueType::Color.accepts(&bad.into()), "{bad}");
        }
    }
}
