use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use tray_core::storage::Store;

use crate::local_views::PREFERENCES;

pub fn date() -> String {
    DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn sort_projects(projects: &mut [Value]) {
    projects.sort_by(|a, b| number(a, "position").total_cmp(&number(b, "position")));
}

pub fn add_folders(store: &Store, paths: Vec<PathBuf>) -> Result<(), String> {
    let date = date();
    store.edit(|config| {
        let projects = projects_mut(config)?;
        let mut position = projects
            .iter()
            .map(|project| number(project, "position"))
            .fold(-1., f64::max)
            + 1.;
        for path in paths {
            let Some(path_string) = path.to_str() else {
                continue;
            };
            if !path.is_absolute()
                || !path.is_dir()
                || projects
                    .iter()
                    .any(|value| value["path"].as_str() == Some(path_string))
            {
                continue;
            }
            projects.push(json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "name": path.file_name().and_then(|name| name.to_str()).unwrap_or("New Project"),
                "path": path_string,
                "position": position,
                "createdAt": date,
                "updatedAt": date,
                "isFavorite": false,
                "defaultEditor": null,
                "defaultTerminal": null,
            }));
            position += 1.;
        }
        Ok(())
    })
}

pub fn select_project<'a>(config: &'a Map<String, Value>, id: &str) -> Result<&'a Value, String> {
    config
        .get("projects")
        .and_then(Value::as_array)
        .and_then(|projects| {
            projects
                .iter()
                .find(|value| value["id"].as_str() == Some(id))
        })
        .ok_or_else(|| "Project no longer exists".into())
}

pub fn edit_project(
    store: &Store,
    id: &str,
    edit: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<(), String> {
    store.edit(|config| {
        let project = projects_mut(config)?
            .iter_mut()
            .find(|value| value["id"].as_str() == Some(id))
            .ok_or("Project no longer exists")?;
        edit(project)?;
        project["updatedAt"] = json!(date());
        Ok(())
    })
}

pub fn record_launch(
    store: &Store,
    id: &str,
    path: &Path,
    tool: &str,
    command: &str,
) -> Result<(), String> {
    edit_project(store, id, |project| {
        if project["path"].as_str().map(Path::new) != Some(path) {
            return Err("Project path changed during launch".into());
        }
        project["lastOpenedAt"] = json!(date());
        project["lastOpenedTool"] = json!({ "type": tool, "command": command });
        Ok(())
    })
}

pub fn set_favorite(store: &Store, id: &str, favorite: bool) -> Result<(), String> {
    store.edit(|config| {
        let projects = projects_mut(config)?;
        let selected = index_of(projects, id)?;
        if projects[selected]["isFavorite"]
            .as_bool()
            .unwrap_or_default()
            == favorite
        {
            return Ok(());
        }
        projects[selected]["isFavorite"] = json!(favorite);
        projects[selected]["updatedAt"] = json!(date());
        let mut favorites: Vec<usize> = projects
            .iter()
            .enumerate()
            .filter(|(index, project)| {
                *index != selected && project["isFavorite"].as_bool() == Some(true)
            })
            .map(|(index, _)| index)
            .collect();
        favorites.sort_by(|&a, &b| {
            number(&projects[a], "favoritePosition")
                .total_cmp(&number(&projects[b], "favoritePosition"))
        });
        if favorite {
            favorites.push(selected);
        } else if let Some(project) = projects[selected].as_object_mut() {
            project.remove("favoritePosition");
        }
        for (position, index) in favorites.into_iter().enumerate() {
            projects[index]["favoritePosition"] = json!(position);
        }
        Ok(())
    })
}

pub fn reorder(store: &Store, id: &str, relative_to: &str, before: bool) -> Result<(), String> {
    if id == relative_to {
        return Ok(());
    }
    store.edit(|config| {
        let projects = projects_mut(config)?;
        sort_projects(projects);
        let source = index_of(projects, id)?;
        let moving = projects.remove(source);
        let target = index_of(projects, relative_to)? + usize::from(!before);
        projects.insert(target, moving);
        let date = date();
        for (position, project) in projects.iter_mut().enumerate() {
            if let Some(project) = project.as_object_mut() {
                project.insert("position".into(), json!(position));
                project.insert("updatedAt".into(), json!(date));
            }
        }
        Ok(())
    })
}

pub fn cycle_group(store: &Store) -> Result<(), String> {
    store.edit(|config| {
        let prefs = config.entry(PREFERENCES).or_insert_with(|| json!({}));
        let prefs = prefs.as_object_mut().ok_or("Invalid user preferences")?;
        let mode = match prefs.get("groupingMode").and_then(Value::as_str) {
            None | Some("none") => "tag",
            Some("tag") => "parentFolder",
            _ => "none",
        };
        prefs.insert("groupingMode".into(), json!(mode));
        Ok(())
    })
}

pub fn set_collapsed(store: &Store, id: &str, collapsed: bool) -> Result<(), String> {
    store.edit(|config| {
        let mut sections = config
            .get("collapsed-sections")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(old) = config.remove("favorites-collapsed")
            && (old.as_bool() == Some(true) || old.as_str() == Some("true"))
        {
            sections.entry("header-favorites").or_insert(json!(true));
        }
        sections.insert(id.into(), json!(collapsed));
        config.insert("collapsed-sections".into(), Value::Object(sections));
        Ok(())
    })
}

pub(crate) fn projects_mut(config: &mut Map<String, Value>) -> Result<&mut Vec<Value>, String> {
    config
        .entry("projects")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| "Invalid saved projects".into())
}

fn index_of(projects: &[Value], id: &str) -> Result<usize, String> {
    projects
        .iter()
        .position(|project| project["id"].as_str() == Some(id))
        .ok_or_else(|| "Project no longer exists".into())
}

fn number(project: &Value, field: &str) -> f64 {
    project[field].as_f64().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_using_current_ids_and_preserves_other_projects() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|config| {
                config.insert(
                    "projects".into(),
                    json!([
                        {"id":"one","position":0,"newMetadata":true},
                        {"id":"added-by-cli","position":1},
                        {"id":"two","position":2}
                    ]),
                );
            })
            .unwrap();
        reorder(&store, "two", "one", true).unwrap();
        let data = store.read().unwrap();
        let rows = data["projects"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["two", "one", "added-by-cli"]
        );
        assert_eq!(rows[1]["newMetadata"], true);
        assert!(reorder(&store, "one", "missing", false).is_err());
        assert_eq!(store.read().unwrap()["projects"], data["projects"]);
    }

    #[test]
    fn restoring_favorites_collapse_migrates_the_legacy_key() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|config| {
                config.insert("favorites-collapsed".into(), json!(true));
            })
            .unwrap();
        set_collapsed(&store, "header-recents", true).unwrap();
        set_collapsed(&store, "header-favorites", false).unwrap();
        let data = store.read().unwrap();
        assert!(!data.contains_key("favorites-collapsed"));
        assert_eq!(
            data["collapsed-sections"],
            json!({"header-recents":true,"header-favorites":false})
        );
    }
}
