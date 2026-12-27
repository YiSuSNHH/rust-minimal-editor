//! Aggregate root: giữ mọi extension, loại, thực thể và quan hệ, và bảo đảm chúng khớp nhau.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::attribute::{Attribute, AttributeRole, AttributeSet};
use crate::domain::entity::{Entity, EntityId};
use crate::domain::error::EntityError;
use crate::domain::extended_type::{ExtendedType, Slot, is_standard};
use crate::domain::extension::Extension;
use crate::domain::layout::LayoutEntry;
use crate::domain::relation::Relation;
use crate::domain::value::{Value, Values};

/// Việc đã xảy ra. Registry chỉ trả về, app tự quyết định báo cho ai.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryEvent {
    ExtensionInstalled { key: String },
    ValueChanged { id: EntityId, key: String },
    EntityRelated { id: EntityId, target: EntityId, slot: String },
    EntityUnrelated { id: EntityId },
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    extensions: BTreeSet<String>,
    types: BTreeMap<String, ExtendedType>,
    entities: BTreeMap<EntityId, Entity>,
    /// Mỗi thực thể có tối đa một quan hệ, theo thứ tự cắm.
    relations: Vec<Relation>,
}

impl Registry {
    /// Cài một extension. Làm trên bản sao, lỗi giữa chừng không để lại gì.
    pub fn install(&mut self, extension: Extension) -> Result<RegistryEvent, EntityError> {
        let mut next = self.clone();
        let key = extension.key.clone();
        next.apply(extension)?;
        *self = next;
        Ok(RegistryEvent::ExtensionInstalled { key })
    }

    fn apply(&mut self, extension: Extension) -> Result<(), EntityError> {
        check_key(&extension.key)?;
        if !self.extensions.insert(extension.key.clone()) {
            return Err(EntityError::Duplicate { key: extension.key });
        }
        for extended_type in extension.types {
            check_type(&extended_type)?;
            let key = extended_type.key.clone();
            if self.types.insert(key.clone(), extended_type).is_some() {
                return Err(EntityError::Duplicate { key });
            }
        }
        for (key, added) in extension.added_attributes {
            let target = self.types.get_mut(&key).ok_or_else(|| EntityError::UnknownType { key: key.clone() })?;
            target.attributes.children.push(added);
            check_set(&target.attributes)?;
        }
        for entity in extension.entities {
            self.add_entity(entity)?;
        }
        for relation in extension.relations {
            self.relate(relation)?;
        }
        Ok(())
    }

    /// Thêm thực thể, ví dụ một file vừa mở.
    pub fn add_entity(&mut self, entity: Entity) -> Result<(), EntityError> {
        if entity.id.identity_value.trim().is_empty() {
            return Err(EntityError::BadKey { key: entity.id.identity_value });
        }
        check_values(&self.type_of(&entity.id)?.attributes, &entity.values)?;
        if self.entities.contains_key(&entity.id) {
            return Err(EntityError::Duplicate { key: entity.id.to_string() });
        }
        self.entities.insert(entity.id.clone(), entity);
        Ok(())
    }

    /// Cắm thực thể vào ổ. Đang nằm chỗ khác thì được chuyển sang chỗ mới.
    pub fn relate(&mut self, relation: Relation) -> Result<RegistryEvent, EntityError> {
        self.known(&relation.entity)?;
        let slot = self.slot(&relation.target, &relation.slot)?.clone();
        let fits = &self.type_of(&relation.entity)?.fits;
        if !fits.contains(&slot.accepts) {
            return Err(EntityError::NotFit {
                slot: slot.key.clone(),
                accepts: slot.accepts.clone(),
                id: relation.entity.clone(),
            });
        }
        check_values(&slot.attributes, &relation.values)?;
        // Đi từ đích lên gốc. Gặp lại chính thực thể này là vòng tròn.
        let mut above = Some(relation.target.clone());
        while let Some(id) = above {
            if id == relation.entity {
                return Err(EntityError::Cycle { id: relation.entity.clone() });
            }
            above = self.place_of(&id).map(|place| place.target.clone());
        }
        let event = RegistryEvent::EntityRelated {
            id: relation.entity.clone(),
            target: relation.target.clone(),
            slot: relation.slot.clone(),
        };
        match self.relations.iter_mut().find(|old| old.entity == relation.entity) {
            Some(old) => *old = relation,
            None => self.relations.push(relation),
        }
        Ok(event)
    }

    /// Gỡ thực thể khỏi ổ. Không có quan hệ thì không làm gì.
    pub fn unrelate(&mut self, id: &EntityId) -> Result<RegistryEvent, EntityError> {
        self.known(id)?;
        self.relations.retain(|relation| relation.entity != *id);
        Ok(RegistryEvent::EntityUnrelated { id: id.clone() })
    }

    /// Đặt giá trị cho một attribute của thực thể.
    pub fn set(&mut self, id: &EntityId, key: &str, value: Value) -> Result<RegistryEvent, EntityError> {
        let attribute = self.attribute(id, key)?;
        if !attribute.value_type.accepts(&value) {
            return Err(EntityError::BadValue { key: key.into() });
        }
        if let Some(entity) = self.entities.get_mut(id) {
            entity.values.insert(key.into(), value);
        }
        Ok(RegistryEvent::ValueChanged { id: id.clone(), key: key.into() })
    }

    /// Bỏ giá trị đã đặt để dùng lại mặc định.
    pub fn reset(&mut self, id: &EntityId, key: &str) -> Result<RegistryEvent, EntityError> {
        self.attribute(id, key)?;
        if let Some(entity) = self.entities.get_mut(id) {
            entity.values.remove(key);
        }
        Ok(RegistryEvent::ValueChanged { id: id.clone(), key: key.into() })
    }

    /// Giá trị đang dùng: giá trị đã đặt, hoặc mặc định.
    pub fn value(&self, id: &EntityId, key: &str) -> Result<&Value, EntityError> {
        let entity = self.known(id)?;
        let attribute = self.attribute(id, key)?;
        Ok(entity.values.get(key).unwrap_or(&attribute.default))
    }

    /// Mọi attribute của thực thể, đã điền mặc định.
    pub fn resolved(&self, id: &EntityId) -> Result<Values, EntityError> {
        let entity = self.known(id)?;
        let mut out = Values::new();
        for attribute in self.type_of(id)?.attributes.all() {
            let value = entity.values.get(&attribute.key).unwrap_or(&attribute.default);
            out.insert(attribute.key.clone(), value.clone());
        }
        Ok(out)
    }

    /// Áp các mục layout theo thứ tự. Mục lỗi bị bỏ, mục khác vẫn áp dụng. Trả về lỗi theo tên module.
    /// `required` là module không được tắt, và phải có chỗ cắm sau khi áp xong.
    pub fn apply_layout(&mut self, entries: &[LayoutEntry], required: &[&str]) -> Vec<(String, EntityError)> {
        let mut errors = Vec::new();
        for entry in entries {
            let mut next = self.clone();
            match next.apply_entry(entry, required) {
                Ok(()) => *self = next,
                Err(error) => errors.push((entry.module.clone(), error)),
            }
        }
        for name in required {
            let id = EntityId::main(name);
            if !self.entities.contains_key(&id) {
                errors.push(((*name).into(), EntityError::UnknownModule { name: (*name).into() }));
            } else if self.place_of(&id).is_none() {
                errors.push(((*name).into(), EntityError::Required { name: (*name).into() }));
            }
        }
        errors
    }

    fn apply_entry(&mut self, entry: &LayoutEntry, required: &[&str]) -> Result<(), EntityError> {
        let name = entry.module.as_str();
        let id = EntityId::main(name);
        if !self.entities.contains_key(&id) {
            return Err(EntityError::UnknownModule { name: name.into() });
        }
        match entry.enabled {
            Some(false) => {
                if entry.place.is_some() {
                    return Err(EntityError::BadValue { key: "enabled".into() });
                }
                if required.contains(&name) {
                    return Err(EntityError::Required { name: name.into() });
                }
                if let Some(inner) = self.holds_required(&id, required) {
                    return Err(EntityError::HasRequired { name: name.into(), inner });
                }
                self.unrelate(&id)?;
            }
            Some(true) if entry.place.is_none() && self.place_of(&id).is_none() => {
                return Err(EntityError::NotPlaced { name: name.into() });
            }
            _ => {}
        }
        // Có `place` thì chuyển chỗ và bắt đầu từ giá trị mặc định của ổ mới. Không có thì giữ chỗ cũ
        // và chỉ đổi các khóa được ghi.
        if entry.place.is_some() || !entry.relation.is_empty() {
            let placement = match &entry.place {
                Some((target, slot)) => Some((EntityId::main(target), slot.clone())),
                None => self.place_of(&id).map(|relation| (relation.target.clone(), relation.slot.clone())),
            };
            let Some((target, slot)) = placement else {
                return Err(EntityError::NotPlaced { name: name.into() });
            };
            let definition = self.slot(&target, &slot)?.clone();
            for key in entry.relation.keys() {
                let attribute = definition
                    .attributes
                    .find(key)
                    .ok_or_else(|| EntityError::UnknownAttribute { key: key.clone() })?;
                if attribute.is_setting {
                    return Err(EntityError::NotInLayout { key: key.clone() });
                }
            }
            let mut values = match entry.place {
                Some(_) => Values::new(),
                None => self.place_of(&id).map(|relation| relation.values.clone()).unwrap_or_default(),
            };
            values.extend(entry.relation.clone());
            self.relate(Relation { entity: id.clone(), target, slot, values })?;
        }
        for (key, value) in &entry.set {
            let attribute = self.attribute(&id, key)?;
            if attribute.is_setting {
                return Err(EntityError::NotInLayout { key: key.clone() });
            }
            self.set(&id, key, value.clone())?;
        }
        Ok(())
    }

    /// Mọi thứ đang nằm trong `id`, kể cả gián tiếp. Trả về tên module bắt buộc đầu tiên tìm được.
    fn holds_required(&self, id: &EntityId, required: &[&str]) -> Option<String> {
        let mut stack = vec![id.clone()];
        while let Some(parent) = stack.pop() {
            for relation in self.relations.iter().filter(|relation| relation.target == parent) {
                let kind = relation.entity.extended_type.as_str();
                if required.contains(&kind) {
                    return Some(kind.into());
                }
                stack.push(relation.entity.clone());
            }
        }
        None
    }

    /// Thực thể đang nằm trong ổ nào.
    pub fn place_of(&self, id: &EntityId) -> Option<&Relation> {
        self.relations.iter().find(|relation| relation.entity == *id)
    }

    /// Các thực thể đang cắm vào ổ, đã lọc theo ngữ cảnh và xếp theo metric.
    /// Quan hệ có đặt dimension thì chỉ hiện khi ngữ cảnh có đúng giá trị đó.
    pub fn related(&self, target: &EntityId, slot: &str, context: &Values) -> Result<Vec<&Relation>, EntityError> {
        let attributes = self.slot(target, slot)?.attributes.all();
        let dimensions: Vec<&Attribute> = attributes.iter().copied().filter(|a| a.role == AttributeRole::Dimension).collect();
        let metrics: Vec<&Attribute> = attributes.iter().copied().filter(|a| a.role == AttributeRole::Metric).collect();
        let mut found: Vec<&Relation> = self
            .relations
            .iter()
            .filter(|relation| relation.target == *target && relation.slot == slot)
            .filter(|relation| {
                dimensions.iter().all(|dimension| match relation.values.get(&dimension.key) {
                    None => true,
                    Some(wanted) => context.get(&dimension.key) == Some(wanted),
                })
            })
            .collect();
        found.sort_by_key(|relation| {
            metrics
                .iter()
                .map(|metric| match relation.values.get(&metric.key).unwrap_or(&metric.default) {
                    Value::Number(number) => *number,
                    _ => 0,
                })
                .collect::<Vec<i64>>()
        });
        Ok(found)
    }

    pub fn entity(&self, id: &EntityId) -> Option<&Entity> {
        self.entities.get(id)
    }

    pub fn extended_type(&self, key: &str) -> Option<&ExtendedType> {
        self.types.get(key)
    }

    /// Mọi thực thể của một loại, ví dụ mọi theme để hiện trong danh sách chọn.
    pub fn entities_of<'a>(&'a self, extended_type: &'a str) -> impl Iterator<Item = &'a Entity> {
        self.entities.values().filter(move |entity| entity.id.extended_type == extended_type)
    }

    fn known(&self, id: &EntityId) -> Result<&Entity, EntityError> {
        self.entities.get(id).ok_or_else(|| EntityError::UnknownEntity { id: id.clone() })
    }

    fn type_of(&self, id: &EntityId) -> Result<&ExtendedType, EntityError> {
        self.types.get(&id.extended_type).ok_or_else(|| EntityError::UnknownType { key: id.extended_type.clone() })
    }

    fn attribute(&self, id: &EntityId, key: &str) -> Result<&Attribute, EntityError> {
        self.known(id)?;
        self.type_of(id)?
            .attributes
            .find(key)
            .ok_or_else(|| EntityError::UnknownAttribute { key: key.into() })
    }

    fn slot(&self, target: &EntityId, slot: &str) -> Result<&Slot, EntityError> {
        self.known(target)?;
        self.type_of(target)?
            .slots
            .iter()
            .find(|candidate| candidate.key == slot)
            .ok_or_else(|| EntityError::UnknownSlot { target: target.clone(), slot: slot.into() })
    }
}

fn check_key(key: &str) -> Result<(), EntityError> {
    let ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b);
    if key.is_empty() || !key.bytes().all(ok) {
        return Err(EntityError::BadKey { key: key.into() });
    }
    Ok(())
}

fn check_type(extended_type: &ExtendedType) -> Result<(), EntityError> {
    check_key(&extended_type.key)?;
    for name in &extended_type.fits {
        if !is_standard(name) {
            return Err(EntityError::UnknownStandard { name: name.clone() });
        }
    }
    check_set(&extended_type.attributes)?;
    let mut seen = BTreeSet::new();
    for slot in &extended_type.slots {
        check_key(&slot.key)?;
        if !is_standard(&slot.accepts) {
            return Err(EntityError::UnknownStandard { name: slot.accepts.clone() });
        }
        check_set(&slot.attributes)?;
        if !seen.insert(&slot.key) {
            return Err(EntityError::Duplicate { key: slot.key.clone() });
        }
    }
    Ok(())
}

fn check_set(set: &AttributeSet) -> Result<(), EntityError> {
    let mut seen = BTreeSet::new();
    for attribute in set.all() {
        check_key(&attribute.key)?;
        if !seen.insert(&attribute.key) {
            return Err(EntityError::Duplicate { key: attribute.key.clone() });
        }
        let kind_ok = match attribute.role {
            AttributeRole::Metric => matches!(attribute.value_type, crate::domain::value::ValueType::Number { .. }),
            _ => true,
        };
        if !kind_ok || !attribute.value_type.accepts(&attribute.default) {
            return Err(EntityError::BadValue { key: attribute.key.clone() });
        }
    }
    Ok(())
}

fn check_value(set: &AttributeSet, key: &str, value: &Value) -> Result<(), EntityError> {
    let attribute = set.find(key).ok_or_else(|| EntityError::UnknownAttribute { key: key.into() })?;
    if !attribute.value_type.accepts(value) {
        return Err(EntityError::BadValue { key: key.into() });
    }
    Ok(())
}

fn check_values(set: &AttributeSet, values: &Values) -> Result<(), EntityError> {
    values.iter().try_for_each(|(key, value)| check_value(set, key, value))
}
