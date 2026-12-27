//! Thực thể: một thứ cụ thể thuộc một loại, nhận biết bằng loại cộng giá trị danh tính.

use std::fmt;

use crate::domain::value::Values;

/// Danh tính: loại cộng một giá trị duy nhất trong loại đó, ví dụ `explorer:main` hoặc `color-theme:github-light`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    pub extended_type: String,
    pub identity_value: String,
}

impl EntityId {
    pub fn new(extended_type: &str, identity_value: &str) -> Self {
        Self { extended_type: extended_type.into(), identity_value: identity_value.into() }
    }

    /// Module thường chỉ có một thực thể, danh tính `main`.
    pub fn main(extended_type: &str) -> Self {
        Self::new(extended_type, "main")
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.extended_type, self.identity_value)
    }
}

/// Một thực thể. `values` chỉ giữ giá trị đã được đặt, phần còn lại lấy mặc định của attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entity {
    pub id: EntityId,
    pub values: Values,
}

impl Entity {
    pub fn new(id: EntityId) -> Self {
        Self { id, values: Values::new() }
    }

    pub fn with(mut self, key: &str, value: impl Into<crate::domain::value::Value>) -> Self {
        self.values.insert(key.into(), value.into());
        self
    }
}
