use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Map, Value, json};
use tauri::{AppHandle, Manager};
use tray_core::storage::Store;

use super::data::projects;
use crate::{
    local_views::PREFERENCES,
    popover::data::{date, projects_mut, sort_projects},
};

pub const MIGRATED: &str = "legacy-tray-link-migration-done";

pub fn read(app: &AppHandle) -> Option<Map<String, Value>> {
    let candidates = match std::env::var_os("TRAY_LINK_PREVIEW_LEGACY_DIR") {
        Some(directory) => vec![PathBuf::from(directory)],
        None if std::env::var_os("TRAY_LINK_PREVIEW_CONFIG_DIR").is_some() => return None,
        None => {
            let base = app.path().config_dir().ok()?;
            ["TrayLink", "Tray Link", "tray-link", "vs-tray"]
                .into_iter()
                .map(|name| base.join(name))
                .collect()
        }
    };
    let destination = app.state::<Store>();
    candidates
        .into_iter()
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("config.json"))
        .filter(|path| path != destination.path())
        .filter_map(|path| Store::new(path).read().ok())
        .find(|config| {
            config.contains_key("settings")
                || config.contains_key("projects")
                || config.contains_key(PREFERENCES)
        })
}

pub fn count(source: Option<&Map<String, Value>>) -> usize {
    source.map_or(0, |config| {
        projects(config)
            .iter()
            .filter(|record| valid(record))
            .count()
    })
}

pub fn import(store: &Store, source: &Map<String, Value>) -> Result<(), String> {
    store.edit(|config| {
        if config.get(MIGRATED).and_then(Value::as_bool) == Some(true) {
            return Ok(());
        }
        let projects = projects_mut(config)?;
        let mut paths = projects
            .iter()
            .filter_map(|project| project["path"].as_str().map(str::to_owned))
            .collect::<HashSet<_>>();
        let mut ids = projects
            .iter()
            .filter_map(|project| project["id"].as_str().map(str::to_owned))
            .collect::<HashSet<_>>();
        let mut position = projects
            .iter()
            .filter_map(|project| project["position"].as_f64())
            .fold(-1.0, f64::max)
            + 1.0;
        let mut incoming = self::projects(source).to_vec();
        sort_projects(&mut incoming);
        let now = date();
        for project in incoming {
            if !valid(&project) {
                continue;
            }
            let mut record = match project {
                Value::Object(record) => record,
                _ => continue,
            };
            if !paths.insert(record["path"].as_str().unwrap_or_default().into()) {
                continue;
            }
            if !record
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .is_some_and(|id| ids.insert(id.to_owned()))
            {
                record.insert("id".into(), json!(uuid::Uuid::new_v4().to_string()));
            }
            record.entry("createdAt").or_insert_with(|| json!(now));
            record.entry("updatedAt").or_insert_with(|| json!(now));
            record.entry("isFavorite").or_insert(Value::Bool(false));
            record.insert("position".into(), json!(position));
            record.insert("migrated".into(), Value::Bool(true));
            projects.push(Value::Object(record));
            position += 1.0;
        }

        let prefs = config
            .entry(PREFERENCES)
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Invalid preferences")?;
        if let Some(saved) = source.get(PREFERENCES).and_then(Value::as_object) {
            for (key, value) in saved {
                prefs.entry(key).or_insert_with(|| value.clone());
            }
        }
        if let Some(settings) = source.get("settings") {
            if let Some(locale) = settings["locale"]
                .as_str()
                .filter(|value| !value.is_empty())
                && prefs.get("locale").and_then(Value::as_str).unwrap_or("en") == "en"
            {
                let locale = locale.to_ascii_lowercase();
                let language = ["pt", "es"]
                    .into_iter()
                    .find(|code| locale.starts_with(code))
                    .unwrap_or("en");
                prefs.insert("locale".into(), json!(language));
            }
            for key in ["defaultEditor", "defaultTerminal"] {
                if prefs.get(key).is_none_or(Value::is_null)
                    && let Some(command) = settings[key]["command"].as_str()
                {
                    prefs.insert(key.into(), json!(command));
                }
            }
        }
        if let Some(collapsed) = source.get("collapsed-sections") {
            config
                .entry("collapsed-sections")
                .or_insert_with(|| collapsed.clone());
        }
        config.insert(MIGRATED.into(), Value::Bool(true));
        Ok(())
    })
}

fn valid(project: &Value) -> bool {
    ["name", "path"]
        .into_iter()
        .all(|key| project[key].as_str().is_some_and(|value| !value.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_encoded_preferences_and_projects_without_overwriting_current_data() {
        let folder = tempfile::tempdir().unwrap();
        let legacy_path = folder.path().join("legacy.json");
        std::fs::write(&legacy_path, r#"{
          "projects": "[{\"id\":\"a\",\"name\":\"Remote\",\"path\":\"/a\",\"position\":4},{\"id\":\"a\",\"name\":\"Native\",\"path\":\"/b\",\"tag\":\"Design\",\"favoritePosition\":3,\"isFavorite\":true}]",
          "user-preferences": "{\"locale\":\"pt\",\"showRecentProjects\":false}",
          "settings": {"locale":"es-MX","defaultEditor":{"command":"code"}}
        }"#).unwrap();
        let source = Store::new(legacy_path).read().unwrap();
        let store = Store::new(folder.path().join("config.json"));
        store
            .update(|config| {
                config.insert(PREFERENCES.into(), json!({"locale":"es","unknown":42}));
                config.insert(
                    "projects".into(),
                    json!([{"id":"a","path":"/a","name":"Local","position":9}]),
                );
            })
            .unwrap();
        assert_eq!(count(Some(&source)), 2);
        import(&store, &source).unwrap();
        import(&store, &source).unwrap();

        let config = store.read().unwrap();
        let records = projects(&config);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["name"], "Local");
        assert_ne!(records[1]["id"], records[0]["id"]);
        assert_eq!(records[1]["position"].as_f64(), Some(10.0));
        assert_eq!(records[1]["favoritePosition"], 3);
        assert_eq!(records[1]["tag"], "Design");
        assert_eq!(config[PREFERENCES]["locale"], "es");
        assert_eq!(config[PREFERENCES]["defaultEditor"], "code");
        assert_eq!(config[PREFERENCES]["showRecentProjects"], false);
        assert_eq!(config[PREFERENCES]["unknown"], 42);
        assert_eq!(config[MIGRATED], true);
    }
}
