//! Attribute và bộ attribute lồng nhau.

use crate::domain::value::{Value, ValueType};

/// Vai trò của attribute trên một relation: để lọc, để xếp thứ tự, hoặc chỉ là dữ liệu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttributeRole {
    #[default]
    Plain,
    /// Ngữ cảnh để lọc. Relation có đặt dimension thì chỉ hiện khi ngữ cảnh khớp.
    Dimension,
    /// Con số để xếp thứ tự. Phải có kiểu `Number`.
    Metric,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub key: String,
    pub title: String,
    pub role: AttributeRole,
    pub value_type: ValueType,
    pub default: Value,
    /// Giá trị do người dùng đặt trong `settings`. Layout không được đặt.
    pub is_setting: bool,
}

impl Attribute {
    pub fn new(key: &str, title: &str, value_type: ValueType, default: impl Into<Value>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            role: AttributeRole::Plain,
            value_type,
            default: default.into(),
            is_setting: false,
        }
    }

    pub fn dimension(self) -> Self {
        Self { role: AttributeRole::Dimension, ..self }
    }

    pub fn metric(self) -> Self {
        Self { role: AttributeRole::Metric, ..self }
    }

    pub fn setting(self) -> Self {
        Self { is_setting: true, ..self }
    }
}

/// Bộ attribute, có thể chứa bộ con. Khóa là duy nhất trong cả cây.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttributeSet {
    pub key: String,
    pub title: String,
    pub attributes: Vec<Attribute>,
    pub children: Vec<AttributeSet>,
}

impl AttributeSet {
    pub fn new(key: &str, title: &str, attributes: Vec<Attribute>) -> Self {
        Self { key: key.into(), title: title.into(), attributes, children: Vec::new() }
    }

    pub fn with_child(mut self, child: AttributeSet) -> Self {
        self.children.push(child);
        self
    }

    /// Mọi attribute trong cây: của bộ này trước, rồi tới từng bộ con.
    pub fn all(&self) -> Vec<&Attribute> {
        let mut out: Vec<_> = self.attributes.iter().collect();
        for child in &self.children {
            out.extend(child.all());
        }
        out
    }

    pub fn find(&self, key: &str) -> Option<&Attribute> {
        self.attributes
            .iter()
            .find(|attribute| attribute.key == key)
            .or_else(|| self.children.iter().find_map(|child| child.find(key)))
    }
}
