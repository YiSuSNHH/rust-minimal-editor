use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum EnvError {
    Io {
        path: PathBuf,
        message: String,
    },
    Syntax {
        path: PathBuf,
        line: usize,
        reason: &'static str,
    },
}

impl fmt::Display for EnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Syntax { path, line, reason } => write!(f, "{}:{line}: {reason}", path.display()),
        }
    }
}

impl std::error::Error for EnvError {}

/// Environment values, resolved like Laravel: real process variables win over
/// `.env.{APP_ENV}`, which wins over `.env`. Files never modify the process environment.
pub struct Env {
    values: HashMap<String, String>,
}

impl Env {
    pub fn load(dir: &Path) -> Result<Self, EnvError> {
        Self::load_with(dir, std::env::vars().collect())
    }

    pub fn load_with(dir: &Path, process: HashMap<String, String>) -> Result<Self, EnvError> {
        let mut values = HashMap::new();
        read_file(&dir.join(".env"), &process, &mut values)?;
        let app_env = process
            .get("APP_ENV")
            .or_else(|| values.get("APP_ENV"))
            .cloned();
        if let Some(app_env) = app_env.filter(|name| is_key(name)) {
            read_file(&dir.join(format!(".env.{app_env}")), &process, &mut values)?;
        }
        values.extend(process);
        Ok(Self { values })
    }

    pub fn from_pairs<const N: usize>(pairs: [(&str, &str); N]) -> Self {
        Self {
            values: pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
}

fn read_file(
    path: &Path,
    process: &HashMap<String, String>,
    values: &mut HashMap<String, String>,
) -> Result<(), EnvError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(EnvError::Io {
                path: path.to_path_buf(),
                message: error.to_string(),
            });
        }
    };
    for (index, line) in text.lines().enumerate() {
        let syntax = |reason: &'static str| EnvError::Syntax {
            path: path.to_path_buf(),
            line: index + 1,
            reason,
        };
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (key, raw) = line
            .split_once('=')
            .ok_or_else(|| syntax("expected KEY=VALUE"))?;
        let key = key.trim();
        if !is_key(key) {
            return Err(syntax("invalid key"));
        }
        let lookup = |name: &str| process.get(name).or_else(|| values.get(name)).cloned();
        let value = parse_value(raw.trim(), lookup).map_err(syntax)?;
        values.insert(key.into(), value);
    }
    Ok(())
}

fn is_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn parse_value(raw: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, &'static str> {
    if let Some(rest) = raw.strip_prefix('\'') {
        let end = rest.find('\'').ok_or("unclosed single quote")?;
        return trailing_comment_only(&rest[end + 1..]).map(|()| rest[..end].into());
    }
    if let Some(rest) = raw.strip_prefix('"') {
        let mut unescaped = String::new();
        let mut chars = rest.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => {
                    trailing_comment_only(&rest[at + 1..])?;
                    return expand(&unescaped, lookup);
                }
                '\\' => match chars.next().map(|(_, c)| c) {
                    Some('n') => unescaped.push('\n'),
                    Some('t') => unescaped.push('\t'),
                    Some(c @ ('"' | '\\' | '$')) => unescaped.push(c),
                    _ => return Err("unknown escape"),
                },
                c => unescaped.push(c),
            }
        }
        return Err("unclosed double quote");
    }
    let value = match raw.find(" #") {
        Some(at) => raw[..at].trim_end(),
        None => raw,
    };
    expand(value, lookup)
}

fn trailing_comment_only(rest: &str) -> Result<(), &'static str> {
    let rest = rest.trim_start();
    if rest.is_empty() || rest.starts_with('#') {
        Ok(())
    } else {
        Err("text after closing quote")
    }
}

/// Expands `${NAME}` from earlier values; an unknown name expands to an empty string.
fn expand(value: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, &'static str> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}').ok_or("unclosed ${")? + start;
        let name = &rest[start + 2..end];
        if !is_key(name) {
            return Err("invalid variable name");
        }
        out.push_str(&lookup(name).unwrap_or_default());
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(files: &[(&str, &str)]) -> std::path::PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "core-config-env-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        dir
    }

    #[test]
    fn parses_quotes_comments_and_references() {
        let dir = temp_dir(&[(
            ".env",
            "# comment\nexport APP_NAME=Demo\nA=plain value # note\nB='single ${APP_NAME} # kept'\nC=\"line\\nnext ${APP_NAME}\"\nD=${MISSING}x\nEMPTY=\n",
        )]);
        let env = Env::load_with(&dir, HashMap::new()).unwrap();
        assert_eq!(env.get("APP_NAME"), Some("Demo"));
        assert_eq!(env.get("A"), Some("plain value"));
        assert_eq!(env.get("B"), Some("single ${APP_NAME} # kept"));
        assert_eq!(env.get("C"), Some("line\nnext Demo"));
        assert_eq!(env.get("D"), Some("x"));
        assert_eq!(env.get("EMPTY"), Some(""));
    }

    #[test]
    fn process_beats_environment_file_beats_base_file() {
        let dir = temp_dir(&[
            (".env", "APP_ENV=testing\nA=base\nB=base\nC=base\n"),
            (".env.testing", "B=testing\nC=testing\n"),
        ]);
        let process = HashMap::from([("C".to_string(), "process".to_string())]);
        let env = Env::load_with(&dir, process).unwrap();
        assert_eq!(env.get("A"), Some("base"));
        assert_eq!(env.get("B"), Some("testing"));
        assert_eq!(env.get("C"), Some("process"));
    }

    #[test]
    fn missing_files_are_fine() {
        let env = Env::load_with(&temp_dir(&[]), HashMap::new()).unwrap();
        assert_eq!(env.get("A"), None);
    }

    #[test]
    fn reports_the_bad_line() {
        let dir = temp_dir(&[(".env", "A=1\nnot a pair\n")]);
        match Env::load_with(&dir, HashMap::new()) {
            Err(EnvError::Syntax { line, .. }) => assert_eq!(line, 2),
            _ => panic!("expected a syntax error"),
        }
    }
}
