use serde_json::{Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub fn read_preview_legacy_config() -> Option<Value> {
    let path = PathBuf::from(std::env::var_os("TRAY_LINK_PREVIEW_LEGACY_DIR")?);
    if !path.is_absolute() {
        return None;
    }
    let file = File::open(path.join("config.json")).ok()?;
    let data: Value = serde_json::from_reader(file).ok()?;
    data.is_object().then_some(data)
}

pub struct Store {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read(&self) -> Result<Map<String, Value>, String> {
        let _guard = self.lock.lock().map_err(|error| error.to_string())?;
        self.read_unlocked()
    }

    pub fn update(&self, update: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
        self.edit(|data| {
            update(data);
            Ok(())
        })
    }

    pub fn edit<T>(
        &self,
        edit: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = self.lock.lock().map_err(|error| error.to_string())?;
        let directory = self.path.parent().ok_or("Invalid config path")?;
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_extension("lock"))
            .map_err(|error| error.to_string())?;
        lock_file.lock().map_err(|error| error.to_string())?;
        let mut data = self.read_unlocked()?;
        let result = edit(&mut data)?;
        self.write_unlocked(&data)?;
        Ok(result)
    }

    fn read_unlocked(&self) -> Result<Map<String, Value>, String> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut data: Map<String, Value> = serde_json::from_reader(file)
            .map_err(|error| format!("Could not read {}: {error}", self.path.display()))?;
        for value in data.values_mut() {
            if let Value::String(text) = value
                && let Ok(parsed) = serde_json::from_str(text)
            {
                *value = parsed;
            }
        }
        Ok(data)
    }

    fn write_unlocked(&self, data: &Map<String, Value>) -> Result<(), String> {
        let directory = self.path.parent().ok_or("Invalid config path")?;
        let mut file =
            tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"\t");
        let mut serializer = serde_json::Serializer::with_formatter(file.as_file_mut(), formatter);
        serde::Serialize::serialize(data, &mut serializer).map_err(|error| error.to_string())?;
        file.write_all(b"\n")
            .and_then(|()| file.as_file().sync_all())
            .map_err(|error| error.to_string())?;
        file.persist(&self.path)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preserves_existing_projects_and_unknown_keys_across_updates() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        fs::write(
            &path,
            br#"{"projects":"[{\"id\":\"demo\"}]","legacy-flag":"true","future":{"field":7}}"#,
        )
        .unwrap();

        let store = Store::new(path.clone());
        store
            .update(|data| {
                data.insert("user-preferences".into(), json!({"locale":"pt"}));
            })
            .unwrap();

        let data = Store::new(path).read().unwrap();
        assert_eq!(data["projects"], json!([{"id":"demo"}]));
        assert_eq!(data["legacy-flag"], json!(true));
        assert_eq!(data["future"], json!({"field":7}));
        assert_eq!(data["user-preferences"], json!({"locale":"pt"}));
    }

    #[test]
    fn protects_corrupt_config_from_overwrite() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        fs::write(&path, "invalid").unwrap();
        let store = Store::new(path.clone());

        assert!(store.update(|data| data.clear()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
    }

    #[test]
    fn separate_store_instances_do_not_overwrite_each_others_updates() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        let increment = || {
            let store = Store::new(path.clone());
            for _ in 0..20 {
                store
                    .update(|data| {
                        let count = data.get("count").and_then(Value::as_u64).unwrap_or(0);
                        data.insert("count".into(), json!(count + 1));
                    })
                    .unwrap();
            }
        };
        std::thread::scope(|scope| {
            scope.spawn(increment);
            scope.spawn(increment);
        });
        assert_eq!(Store::new(path).read().unwrap()["count"], json!(40));
    }
}
