use core_helper::Env;
use std::collections::HashSet;
use toml::{Table, Value};

use crate::error::ConfigError;
use crate::interpolate::{child_key, interpolate};

pub(crate) fn merge(
    base: &mut Table,
    incoming: Table,
    parent: &str,
    integers: &mut HashSet<String>,
) -> Result<(), ConfigError> {
    for (name, value) in incoming {
        let key = child_key(parent, &name);
        if let Some(old) = base.get_mut(&name) {
            match (old, value) {
                (Value::Table(a), Value::Table(b)) => merge(a, b, &key, integers)?,
                (slot, next) => {
                    if slot.is_integer() && next.is_str() {
                        integers.insert(key);
                    } else if integers.contains(&key) && next.is_integer() {
                        integers.remove(&key);
                    } else if slot.type_str() != next.type_str() {
                        return Err(ConfigError::Invalid {
                            key,
                            message: format!(
                                "expected {}, got {}",
                                slot.type_str(),
                                next.type_str()
                            ),
                        });
                    }
                    *slot = next;
                }
            }
        } else {
            base.insert(name, value);
        }
    }
    Ok(())
}

pub(crate) fn normalize(
    table: &mut Table,
    parent: &str,
    env: &Env,
    integers: &HashSet<String>,
) -> Result<(), ConfigError> {
    for (name, value) in table.iter_mut() {
        let key = child_key(parent, name);
        normalize_value(value, key, env, integers)?;
    }
    Ok(())
}

fn normalize_value(
    value: &mut Value,
    key: String,
    env: &Env,
    integers: &HashSet<String>,
) -> Result<(), ConfigError> {
    match value {
        Value::Table(children) => normalize(children, &key, env, integers)?,
        Value::String(raw) => {
            let text =
                interpolate(raw, &key, env)?.ok_or_else(|| ConfigError::Missing(key.clone()))?;
            if integers.contains(&key) {
                *value = Value::Integer(text.parse().map_err(|_| ConfigError::Invalid {
                    key,
                    message: "expected an integer".into(),
                })?);
            } else {
                *raw = text;
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                let path = format!("{key}.{index}");
                normalize_value(item, path, env, integers)?;
            }
        }
        _ => {}
    }
    Ok(())
}
