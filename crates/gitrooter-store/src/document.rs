use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{Error, Result};

pub(crate) const CURRENT_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptFile {
    pub path: PathBuf,
    pub backup: PathBuf,
    pub unreadable: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    pub recovered: Option<CorruptFile>,
}

impl<T> Loaded<T> {
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Loaded<U> {
        Loaded {
            value: f(self.value),
            recovered: self.recovered,
        }
    }
}

#[derive(Serialize)]
struct VersionedRef<'a, T> {
    version: u64,
    #[serde(flatten)]
    content: &'a T,
}

pub(crate) fn load_document<T>(path: &Path) -> Result<Loaded<T>>
where
    T: DeserializeOwned + Serialize + Default,
{
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Loaded {
                value: T::default(),
                recovered: None,
            });
        }
        Err(source) => {
            return Err(Error::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let Some(fields) = parse_fields(path, &bytes)? else {
        return recover_document(path, T::default(), None);
    };
    match serde_json::from_value(Value::Object(fields.clone())) {
        Ok(value) => Ok(Loaded {
            value,
            recovered: None,
        }),
        Err(_) => {
            let (value, unreadable) = readable_fields(fields);
            recover_document(path, value, unreadable)
        }
    }
}

pub(crate) fn save_document<T: Serialize>(path: &Path, content: &T) -> Result<()> {
    let document = VersionedRef {
        version: CURRENT_VERSION,
        content,
    };
    let mut bytes = serde_json::to_vec_pretty(&document).map_err(|source| Error::Serialize {
        path: path.to_path_buf(),
        source,
    })?;
    bytes.push(b'\n');
    write_atomically(path, &bytes)
}

fn parse_fields(path: &Path, bytes: &[u8]) -> Result<Option<Map<String, Value>>> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Ok(None);
    };
    match value.get("version").and_then(Value::as_u64) {
        Some(CURRENT_VERSION) => {}
        Some(version) if version > CURRENT_VERSION => {
            return Err(Error::UnsupportedVersion {
                path: path.to_path_buf(),
                version,
            });
        }
        _ => return Ok(None),
    }
    let Value::Object(mut fields) = value else {
        return Ok(None);
    };
    fields.remove("version");
    Ok(Some(fields))
}

fn readable_fields<T>(fields: Map<String, Value>) -> (T, Option<Vec<String>>)
where
    T: DeserializeOwned + Default,
{
    let mut unreadable = Vec::new();
    let mut readable = Map::new();
    for (name, value) in fields {
        if is_readable::<T>(&name, &value) {
            readable.insert(name, value);
            continue;
        }
        if let Some(value) = readable_entries::<T>(&name, value) {
            readable.insert(name.clone(), value);
        }
        unreadable.push(name);
    }
    match serde_json::from_value(Value::Object(readable)) {
        Ok(value) => (value, Some(unreadable)),
        Err(_) => (T::default(), None),
    }
}

fn readable_entries<T: DeserializeOwned>(name: &str, value: Value) -> Option<Value> {
    let entries = match value {
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .filter(|item| is_readable::<T>(name, &Value::Array(vec![item.clone()])))
                .collect(),
        ),
        Value::Object(entries) => Value::Object(
            entries
                .into_iter()
                .filter(|(key, entry)| {
                    let single = Map::from_iter([(key.clone(), entry.clone())]);
                    is_readable::<T>(name, &Value::Object(single))
                })
                .collect(),
        ),
        _ => return None,
    };
    is_readable::<T>(name, &entries).then_some(entries)
}

fn is_readable<T: DeserializeOwned>(name: &str, value: &Value) -> bool {
    let field = Map::from_iter([(name.to_owned(), value.clone())]);
    serde_json::from_value::<T>(Value::Object(field)).is_ok()
}

fn recover_document<T: Serialize>(
    path: &Path,
    value: T,
    unreadable: Option<Vec<String>>,
) -> Result<Loaded<T>> {
    let backup = backup_path(path);
    fs::rename(path, &backup).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    save_document(path, &value)?;
    Ok(Loaded {
        value,
        recovered: Some(CorruptFile {
            path: path.to_path_buf(),
            backup,
            unreadable,
        }),
    })
}

fn backup_path(path: &Path) -> PathBuf {
    let timestamp = Timestamp::now().strftime("%Y%m%d-%H%M%S-%3f");
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{timestamp}"));
    path.with_file_name(name)
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let io_error = |source| Error::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(io_error)?;
    }
    let temp_path = temp_path(path);
    let written = write_and_sync(&temp_path, bytes).and_then(|()| fs::rename(&temp_path, path));
    if let Err(source) = written {
        let _ = fs::remove_file(&temp_path);
        return Err(io_error(source));
    }
    Ok(())
}

fn write_and_sync(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}.tmp", Uuid::new_v4().simple()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::{Map, json};
    use tempfile::TempDir;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Sample {
        name: String,
        count: u32,
        #[serde(flatten)]
        extra: Map<String, Value>,
    }

    impl Default for Sample {
        fn default() -> Self {
            Self {
                name: "default".to_string(),
                count: 7,
                extra: Map::new(),
            }
        }
    }

    fn sample_path(dir: &TempDir) -> PathBuf {
        dir.path().join("nested").join("sample.json")
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn missing_file_loads_defaults_without_writing() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        let loaded = load_document::<Sample>(&path).unwrap();
        assert_eq!(loaded.value, Sample::default());
        assert_eq!(loaded.recovered, None);
        assert!(!path.exists());
    }

    #[test]
    fn saved_document_round_trips_with_version() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        let sample = Sample {
            name: "saved".to_string(),
            count: 3,
            extra: Map::new(),
        };
        save_document(&path, &sample).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["version"], json!(1));
        assert_eq!(load_document::<Sample>(&path).unwrap().value, sample);
    }

    #[test]
    fn unknown_fields_survive_load_and_save() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"version":1,"name":"x","future":{"nested":[1,2]},"flag":true}"#,
        )
        .unwrap();
        let mut sample = load_document::<Sample>(&path).unwrap().value;
        sample.count = 11;
        save_document(&path, &sample).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["future"], json!({"nested": [1, 2]}));
        assert_eq!(raw["flag"], json!(true));
        assert_eq!(raw["count"], json!(11));
        assert_eq!(raw["name"], json!("x"));
    }

    #[test]
    fn missing_fields_take_defaults() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"version":1,"name":"only name"}"#).unwrap();
        let loaded = load_document::<Sample>(&path).unwrap();
        assert_eq!(loaded.value.name, "only name");
        assert_eq!(loaded.value.count, 7);
        assert_eq!(loaded.recovered, None);
    }

    #[test]
    fn atomic_write_leaves_no_temp_files() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        save_document(&path, &Sample::default()).unwrap();
        save_document(&path, &Sample::default()).unwrap();
        assert_eq!(entries(path.parent().unwrap()), vec!["sample.json"]);
    }

    #[test]
    fn interrupted_write_keeps_previous_file() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        let original = Sample {
            name: "original".to_string(),
            count: 1,
            extra: Map::new(),
        };
        save_document(&path, &original).unwrap();
        fs::write(temp_path(&path), br#"{"version":1,"name":"half"#).unwrap();
        let loaded = load_document::<Sample>(&path).unwrap();
        assert_eq!(loaded.value, original);
        assert_eq!(loaded.recovered, None);
    }

    #[test]
    fn failed_write_keeps_previous_file_and_cleans_up() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("blocked");
        fs::create_dir_all(path.join("child")).unwrap();
        assert!(save_document(&path, &Sample::default()).is_err());
        assert!(path.join("child").is_dir());
        assert_eq!(entries(dir.path()), vec!["blocked"]);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_replaced_with_defaults() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ not json").unwrap();
        let loaded = load_document::<Sample>(&path).unwrap();
        assert_eq!(loaded.value, Sample::default());
        let recovered = loaded.recovered.unwrap();
        assert_eq!(recovered.unreadable, None);
        assert_eq!(recovered.path, path);
        let backup_name = recovered.backup.file_name().unwrap().to_string_lossy();
        assert!(backup_name.starts_with("sample.json.corrupt-"));
        assert_eq!(fs::read(&recovered.backup).unwrap(), b"{ not json");
        assert_eq!(
            load_document::<Sample>(&path).unwrap().value,
            Sample::default()
        );
        assert_eq!(load_document::<Sample>(&path).unwrap().recovered, None);
    }

    #[test]
    fn wrong_shape_is_treated_as_corrupt() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for content in [
            r#"{"version":1,"count":"many"}"#,
            r#"{"name":"no version"}"#,
            r#"[1,2,3]"#,
            r#"{"version":0}"#,
        ] {
            fs::write(&path, content).unwrap();
            let loaded = load_document::<Sample>(&path).unwrap();
            assert_eq!(loaded.value, Sample::default());
            assert!(loaded.recovered.is_some(), "{content}");
        }
    }

    #[test]
    fn readable_fields_survive_an_unreadable_one() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let content = r#"{"version":1,"name":"kept","count":"many","future":true}"#;
        fs::write(&path, content).unwrap();
        let loaded = load_document::<Sample>(&path).unwrap();
        assert_eq!(loaded.value.name, "kept");
        assert_eq!(loaded.value.count, 7);
        assert_eq!(loaded.value.extra["future"], json!(true));
        let recovered = loaded.recovered.unwrap();
        assert_eq!(recovered.unreadable, Some(vec!["count".to_string()]));
        assert_eq!(fs::read(&recovered.backup).unwrap(), content.as_bytes());
        let again = load_document::<Sample>(&path).unwrap();
        assert_eq!(again.value, loaded.value);
        assert_eq!(again.recovered, None);
    }

    #[test]
    fn newer_version_is_rejected_without_touching_the_file() {
        let dir = TempDir::new().unwrap();
        let path = sample_path(&dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"version":2,"name":"future"}"#).unwrap();
        let error = load_document::<Sample>(&path).unwrap_err();
        assert!(matches!(
            error,
            Error::UnsupportedVersion { version: 2, .. }
        ));
        assert_eq!(entries(path.parent().unwrap()), vec!["sample.json"]);
    }
}
