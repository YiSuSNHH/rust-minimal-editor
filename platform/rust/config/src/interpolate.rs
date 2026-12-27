use core_helper::Env;
use toml::{Table, Value};

use crate::error::ConfigError;

pub(crate) fn child_key(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.into()
    } else {
        format!("{parent}.{child}")
    }
}

pub(crate) fn resolve_table(table: Table, key: &str, env: &Env) -> Result<Table, ConfigError> {
    let mut resolved = Table::new();
    for (name, value) in table {
        let key = child_key(key, &name);
        if let Some(value) = resolve(value, &key, env)? {
            resolved.insert(name, value);
        }
    }
    Ok(resolved)
}

/// `None` drops the key: like Laravel's `env()` returning null, an unset variable
/// without a default leaves the setting absent so optional fields read as unset.
fn resolve(value: Value, key: &str, env: &Env) -> Result<Option<Value>, ConfigError> {
    Ok(match value {
        Value::String(text) => interpolate(&text, key, env)?.map(Value::String),
        Value::Array(items) => {
            let mut resolved = Vec::with_capacity(items.len());
            for (index, item) in items.into_iter().enumerate() {
                if let Some(item) = resolve(item, &format!("{key}.{index}"), env)? {
                    resolved.push(item);
                }
            }
            Some(Value::Array(resolved))
        }
        Value::Table(table) => Some(Value::Table(resolve_table(table, key, env)?)),
        other => Some(other),
    })
}

pub(crate) fn interpolate(text: &str, key: &str, env: &Env) -> Result<Option<String>, ConfigError> {
    let placeholder = |reason| ConfigError::Placeholder {
        key: key.into(),
        reason,
    };
    let mut out = String::new();
    let mut rest = text;
    let mut unresolved_whole = false;
    while let Some(start) = rest.find("${") {
        let end = rest[start..]
            .find('}')
            .ok_or_else(|| placeholder("unclosed ${"))?
            + start;
        let inner = &rest[start + 2..end];
        let (name, default) = match inner.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (inner, None),
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(placeholder("invalid variable name"));
        }
        let value = env.get(name).or(default);
        if value.is_none() && start == 0 && end + 1 == rest.len() && out.is_empty() {
            unresolved_whole = true;
        }
        out.push_str(&rest[..start]);
        out.push_str(value.unwrap_or_default());
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok((!unresolved_whole).then_some(out))
}
