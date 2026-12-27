use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum ConfigError {
    Io {
        path: PathBuf,
        message: String,
    },
    Duplicate {
        group: String,
        first: PathBuf,
        second: PathBuf,
    },
    Toml {
        path: PathBuf,
        message: String,
    },
    Placeholder {
        key: String,
        reason: &'static str,
    },
    Missing(String),
    Invalid {
        key: String,
        message: String,
    },
}

impl ConfigError {
    pub(crate) fn io(path: &Path, error: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Duplicate {
                group,
                first,
                second,
            } => write!(
                f,
                "config group `{group}` exists in both {} and {}",
                first.display(),
                second.display()
            ),
            Self::Toml { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Placeholder { key, reason } => write!(f, "config `{key}`: {reason}"),
            Self::Missing(key) => write!(f, "config `{key}` is not set"),
            Self::Invalid { key, message } => write!(f, "config `{key}`: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}
