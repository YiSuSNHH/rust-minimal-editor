//! Gói khai báo. Cài vào `Registry` thì áp dụng tất cả, hoặc không gì cả nếu có lỗi.

use crate::domain::attribute::AttributeSet;
use crate::domain::entity::Entity;
use crate::domain::extended_type::ExtendedType;
use crate::domain::relation::Relation;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extension {
    pub key: String,
    pub types: Vec<ExtendedType>,
    /// Attribute thêm vào loại đã có: `(khóa loại, bộ thêm vào)`.
    pub added_attributes: Vec<(String, AttributeSet)>,
    pub entities: Vec<Entity>,
    pub relations: Vec<Relation>,
}

impl Extension {
    pub fn new(key: &str) -> Self {
        Self { key: key.into(), ..Self::default() }
    }
}
