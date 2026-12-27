//! Quan hệ cắm: `entity` nằm trong ổ `slot` của `target`.

use crate::domain::entity::EntityId;
use crate::domain::value::{Value, Values};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub entity: EntityId,
    pub target: EntityId,
    pub slot: String,
    /// Dimension và metric của quan hệ này.
    pub values: Values,
}

impl Relation {
    pub fn new(entity: EntityId, target: EntityId, slot: &str) -> Self {
        Self { entity, target, slot: slot.into(), values: Values::new() }
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.values.insert(key.into(), value.into());
        self
    }
}
