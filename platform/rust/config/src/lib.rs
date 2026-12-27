//! Laravel-style configuration: one TOML file per group, read from a list of directories
//! (the same input shape as `core-migration`). String values may reference the
//! environment with `${NAME}` or `${NAME:-default}`, like Laravel's `env('NAME', 'default')`.

mod error;
mod interpolate;
mod merge;

pub use error::ConfigError;

use core_helper::Env;
use interpolate::resolve_table;
use merge::{merge, normalize};
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use toml::{Table, Value};

/// Directories per tier, in increasing precedence. Omit unused tiers with Default.
#[derive(Default)]
pub struct ConfigLayers {
    pub core: Vec<PathBuf>,
    pub component: Vec<PathBuf>,
    pub package: Vec<PathBuf>,
    pub app: Vec<PathBuf>,
}

/// Every `*.toml` file from the source directories, keyed by file stem
/// (`database.toml` → `database`). A group may occur once per tier.
pub struct Config {
    root: Table,
}

impl Config {
    pub fn load(sources: &[PathBuf], env: &Env) -> Result<Self, ConfigError> {
        Self::read_groups(sources, |table, group| resolve_table(table, group, env))
    }

    /// Merge before interpolation. Arrays replace wholesale. A string overriding
    /// an integer must resolve to an i64. Missing whole placeholders are errors.
    pub fn load_layered(layers: &ConfigLayers, env: &Env) -> Result<Self, ConfigError> {
        let mut root = Table::new();
        let mut integers = std::collections::HashSet::new();
        for sources in [
            &layers.core,
            &layers.component,
            &layers.package,
            &layers.app,
        ] {
            let layer = Self::read_groups(sources, |table, _| Ok(table))?;
            merge(&mut root, layer.root, "", &mut integers)?;
        }
        normalize(&mut root, "", env, &integers)?;
        Ok(Self { root })
    }

    fn read_groups(
        sources: &[PathBuf],
        prepare: impl Fn(Table, &str) -> Result<Table, ConfigError>,
    ) -> Result<Self, ConfigError> {
        let mut root = Table::new();
        let mut origins: Vec<(String, PathBuf)> = Vec::new();
        for source in sources {
            let mut paths: Vec<PathBuf> = std::fs::read_dir(source)
                .map_err(|error| ConfigError::io(source, error))?
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
                .collect();
            paths.sort();
            for path in paths {
                let group = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .ok_or_else(|| ConfigError::Toml {
                        path: path.clone(),
                        message: "file name is not UTF-8".into(),
                    })?
                    .to_string();
                if let Some((_, first)) = origins.iter().find(|(name, _)| *name == group) {
                    return Err(ConfigError::Duplicate {
                        group,
                        first: first.clone(),
                        second: path,
                    });
                }
                let text = std::fs::read_to_string(&path).map_err(|e| ConfigError::io(&path, e))?;
                let table: Table =
                    text.parse()
                        .map_err(|error: toml::de::Error| ConfigError::Toml {
                            path: path.clone(),
                            message: error.message().into(),
                        })?;
                root.insert(group.clone(), Value::Table(prepare(table, &group)?));
                origins.push((group, path));
            }
        }
        Ok(Self { root })
    }

    pub fn from_toml(text: &str, env: &Env) -> Result<Self, ConfigError> {
        let table: Table = text
            .parse()
            .map_err(|error: toml::de::Error| ConfigError::Toml {
                path: PathBuf::from("<inline>"),
                message: error.message().into(),
            })?;
        Ok(Self {
            root: resolve_table(table, "", env)?,
        })
    }

    /// Reads a dotted key such as `database.connections.mysql` into any type.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<T, ConfigError> {
        let missing = || ConfigError::Missing(key.into());
        let mut parts = key.split('.');
        let first = parts.next().ok_or_else(missing)?;
        let mut value = self.root.get(first).ok_or_else(missing)?;
        for part in parts {
            value = value
                .as_table()
                .and_then(|table| table.get(part))
                .ok_or_else(missing)?;
        }
        value
            .clone()
            .try_into()
            .map_err(|error: toml::de::Error| ConfigError::Invalid {
                key: key.into(),
                message: error.message().into(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_helper::lenient;
    use serde::Deserialize;

    const DATABASE: &str = r#"
        default = "${DB_CONNECTION:-mysql}"

        [connections.mysql]
        host = "${DB_HOST:-127.0.0.1}"
        port = "${DB_PORT:-3306}"
        url = "mysql://${DB_HOST}:${DB_PORT}/app"
        socket = "${DB_SOCKET}"
        read.host = ["${DB_READ_1:-10.0.0.1}", "${DB_READ_2}"]
        sticky = true
    "#;

    #[derive(Deserialize)]
    struct Mysql {
        host: String,
        #[serde(with = "lenient")]
        port: u16,
        socket: Option<String>,
        sticky: bool,
    }

    #[test]
    fn env_values_and_defaults_fill_placeholders() {
        let env = Env::from_pairs([("DB_HOST", "db.local"), ("DB_PORT", "3307")]);
        let config = Config::from_toml(DATABASE, &env).unwrap();
        assert_eq!(config.get::<String>("default").unwrap(), "mysql");
        let mysql: Mysql = config.get("connections.mysql").unwrap();
        assert_eq!(mysql.host, "db.local");
        assert_eq!(mysql.port, 3307);
        assert_eq!(
            mysql.socket, None,
            "unset variable without default is absent"
        );
        assert!(mysql.sticky);
        assert_eq!(
            config.get::<String>("connections.mysql.url").unwrap(),
            "mysql://db.local:3307/app"
        );
        assert_eq!(
            config
                .get::<Vec<String>>("connections.mysql.read.host")
                .unwrap(),
            ["10.0.0.1"]
        );
    }

    #[test]
    fn reports_missing_and_invalid_keys() {
        let env = Env::from_pairs([("DB_PORT", "not-a-port")]);
        let config = Config::from_toml(DATABASE, &env).unwrap();
        assert!(matches!(
            config.get::<String>("connections.pgsql.host"),
            Err(ConfigError::Missing(_))
        ));
        assert!(matches!(
            config.get::<Mysql>("connections.mysql"),
            Err(ConfigError::Invalid { .. })
        ));
    }

    #[test]
    fn rejects_broken_placeholders() {
        let env = Env::from_pairs([]);
        assert!(matches!(
            Config::from_toml(r#"a = "${OPEN""#, &env),
            Err(ConfigError::Placeholder { .. })
        ));
    }

    fn temp_dir(files: &[(&str, &str)]) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "core-config-{}-{}",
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
    fn loads_groups_from_every_source() {
        let app = temp_dir(&[
            ("app.toml", r#"name = "${APP_NAME:-Demo}""#),
            ("notes.txt", "ignored"),
        ]);
        let package = temp_dir(&[("queue.toml", r#"driver = "sync""#)]);
        let config = Config::load(&[app, package], &Env::from_pairs([])).unwrap();
        assert_eq!(config.get::<String>("app.name").unwrap(), "Demo");
        assert_eq!(config.get::<String>("queue.driver").unwrap(), "sync");
    }

    #[test]
    fn rejects_a_group_defined_twice() {
        let a = temp_dir(&[("app.toml", "name = \"a\"")]);
        let b = temp_dir(&[("app.toml", "name = \"b\"")]);
        assert!(matches!(
            Config::load(&[a, b], &Env::from_pairs([])),
            Err(ConfigError::Duplicate { .. })
        ));
        assert!(matches!(
            Config::load(
                &[PathBuf::from("/nonexistent-config")],
                &Env::from_pairs([])
            ),
            Err(ConfigError::Io { .. })
        ));
    }

    fn formula(text: &str) -> Vec<PathBuf> {
        vec![temp_dir(&[("formula.toml", text)])]
    }

    #[test]
    fn layered_precedence_and_array_replacement() {
        let layers = ConfigLayers {
            core: formula("a.x=1\na.y=1\na.list=[1,2]"),
            component: formula("a.x=3\na.y=2\na.z=3"),
            package: formula("a.x=4\na.z=4"),
            app: formula("a.x=5\na.list=[9]"),
        };
        let c = Config::load_layered(&layers, &Env::from_pairs([])).unwrap();
        assert_eq!(c.get::<i64>("formula.a.x").unwrap(), 5);
        assert_eq!(c.get::<i64>("formula.a.y").unwrap(), 2);
        assert_eq!(c.get::<i64>("formula.a.z").unwrap(), 4);
        assert_eq!(c.get::<Vec<i64>>("formula.a.list").unwrap(), vec![9]);
    }

    #[test]
    fn layered_limits_are_resolved_once_per_load() {
        let layers = ConfigLayers {
            component: formula("max_range_cells=10000\nmax_range_visits=1000000\nmax_depth=64"),
            package: formula(r#"max_range_cells="${UNUSED}""#),
            app: formula(r#"max_range_cells="${CELLS:-20000}""#),
            ..Default::default()
        };
        let a = Config::load_layered(&layers, &Env::from_pairs([])).unwrap();
        let b = Config::load_layered(&layers, &Env::from_pairs([("CELLS", "30000")])).unwrap();
        assert_eq!(a.get::<u64>("formula.max_range_cells").unwrap(), 20000);
        assert_eq!(b.get::<u64>("formula.max_range_cells").unwrap(), 30000);
        assert_eq!(a.get::<u64>("formula.max_range_visits").unwrap(), 1000000);
        assert_eq!(a.get::<u64>("formula.max_depth").unwrap(), 64);
        for bad in ["secret", "9223372036854775808"] {
            assert!(
                matches!(Config::load_layered(&layers,&Env::from_pairs([("CELLS",bad)])),Err(ConfigError::Invalid{key,..}) if key=="formula.max_range_cells")
            );
        }
    }

    #[test]
    fn layered_rejects_conflicts() {
        let mut layers = ConfigLayers {
            core: formula("x=1"),
            ..Default::default()
        };
        let env = Env::from_pairs([]);
        for text in ["x=true", "x.a=2", "x=[1]"] {
            layers.app = formula(text);
            assert!(matches!(
                Config::load_layered(&layers, &env),
                Err(ConfigError::Invalid { .. })
            ));
        }
        layers.app = formula(r#"x="${ABSENT}""#);
        assert!(matches!(
            Config::load_layered(&layers, &env),
            Err(ConfigError::Missing(_))
        ));
        layers.app = formula(r#"items=[{name="${ABSENT}"}]"#);
        assert!(
            matches!(Config::load_layered(&layers,&env),Err(ConfigError::Missing(key)) if key=="formula.items.0.name")
        );
        layers.app.extend(formula("y=1"));
        assert!(matches!(
            Config::load_layered(&layers, &env),
            Err(ConfigError::Duplicate { .. })
        ));
    }
}
