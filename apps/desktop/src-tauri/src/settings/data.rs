use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tray_core::storage::Store;

use crate::local_views::PREFERENCES;
use crate::popover::{
    data::{date, projects_mut},
    view::{tag_parts, valid_color},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Toggle {
    ShowAppIcons,
    ShowProjectPositions,
    ShowRecentProjects,
    RemoveFromDiskByDefault,
    RequireProjectDeletionConfirmation,
    CheckUpdatesInBackground,
}

impl Toggle {
    pub const PROJECT_LIST: [Self; 3] = [
        Self::ShowAppIcons,
        Self::ShowProjectPositions,
        Self::ShowRecentProjects,
    ];

    pub const DELETION: [Self; 2] = [
        Self::RemoveFromDiskByDefault,
        Self::RequireProjectDeletionConfirmation,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::ShowAppIcons => "showAppIcons",
            Self::ShowProjectPositions => "showProjectPositions",
            Self::ShowRecentProjects => "showRecentProjects",
            Self::RemoveFromDiskByDefault => "removeFromDiskByDefault",
            Self::RequireProjectDeletionConfirmation => "requireProjectDeletionConfirmation",
            Self::CheckUpdatesInBackground => "checkUpdatesInBackground",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RemoveFromDiskByDefault => "deleteFilesFromDiskByDefault",
            _ => self.key(),
        }
    }

    pub fn value(self, preferences: &Value) -> bool {
        if self.locked(preferences) {
            return true;
        }
        preferences[self.key()].as_bool().unwrap_or(matches!(
            self,
            Self::ShowProjectPositions
                | Self::ShowRecentProjects
                | Self::RequireProjectDeletionConfirmation
        ))
    }

    pub fn locked(self, preferences: &Value) -> bool {
        matches!(self, Self::RequireProjectDeletionConfirmation)
            && preferences[Self::RemoveFromDiskByDefault.key()].as_bool() == Some(true)
    }
}

pub fn set_preference(store: &Store, key: &str, value: Value) -> Result<(), String> {
    store.edit(|config| {
        let prefs = config.entry(PREFERENCES).or_insert_with(|| json!({}));
        let prefs = prefs.as_object_mut().ok_or("Invalid preferences")?;
        prefs.insert(key.into(), value);
        if prefs
            .get(Toggle::RemoveFromDiskByDefault.key())
            .and_then(Value::as_bool)
            == Some(true)
        {
            prefs.insert(
                Toggle::RequireProjectDeletionConfirmation.key().into(),
                Value::Bool(true),
            );
        }
        Ok(())
    })
}

pub fn favorites(projects: &[Value]) -> Vec<&Value> {
    let mut favorites = projects
        .iter()
        .filter(|project| {
            project["id"].is_string() && project["isFavorite"].as_bool() == Some(true)
        })
        .collect::<Vec<_>>();
    favorites.sort_by(|left, right| {
        let position = |p: &Value| p["favoritePosition"].as_f64().unwrap_or_default();
        position(left).total_cmp(&position(right))
    });
    favorites
}

pub fn save_favorites(store: &Store, order: &[String], removed: &[String]) -> Result<(), String> {
    let id = |project: &Value| project["id"].as_str().unwrap_or_default().to_owned();
    let removed: HashSet<&str> = removed.iter().map(String::as_str).collect();
    store.edit(|config| {
        let projects = projects_mut(config)?;
        let current: Vec<_> = favorites(projects)
            .into_iter()
            .filter(|project| !removed.contains(project["id"].as_str().unwrap_or_default()))
            .collect();
        let mut remaining = current.iter().map(|p| id(p)).collect::<HashSet<_>>();
        let ranked = order
            .iter()
            .filter_map(|key| remaining.remove(key).then_some(key.clone()))
            .collect::<Vec<_>>();
        let extra = current
            .into_iter()
            .map(id)
            .filter(|key| remaining.remove(key));
        let positions = ranked
            .into_iter()
            .chain(extra)
            .enumerate()
            .map(|(index, key)| (key, index))
            .collect::<HashMap<_, _>>();
        let now = date();
        for project in projects {
            if project["isFavorite"] != Value::Bool(true) {
                continue;
            }
            if project["id"]
                .as_str()
                .is_some_and(|id| removed.contains(id))
            {
                let fields = project
                    .as_object_mut()
                    .expect("favorite is a project object");
                fields.insert("isFavorite".into(), json!(false));
                fields.remove("favoritePosition");
                fields.insert("updatedAt".into(), json!(now));
            } else if let Some(position) = positions.get(&id(project)) {
                project["favoritePosition"] = json!(position);
                project["updatedAt"] = json!(now);
            }
        }
        Ok(())
    })
}

pub fn tags<'a>(projects: &'a [Value], language: &str) -> Result<Vec<&'a str>, String> {
    let mut seen = HashSet::new();
    let mut tags = projects
        .iter()
        .filter_map(|project| project["tag"].as_str().map(str::trim))
        .filter(|tag| !tag.is_empty() && seen.insert(*tag))
        .collect::<Vec<_>>();
    tray_core::project_list::sort_tag_names(&mut tags, language)?;
    Ok(tags)
}

pub fn change_tag(
    store: &Store,
    old: &str,
    replacement: Option<(&str, &str)>,
) -> Result<(), String> {
    let old_name = tag_parts(old).0;
    let replacement = replacement
        .map(|(name, color)| {
            let name = name.trim();
            if name.is_empty() || name.contains("||") || !valid_color(color) {
                return Err("Invalid tag");
            }
            Ok(format!("{name}||{color}"))
        })
        .transpose()?;
    store.edit(|config| {
        let mut date = None;
        for project in projects_mut(config)? {
            if project["tag"]
                .as_str()
                .is_some_and(|tag| tag_parts(tag).0 == old_name)
                && let Some(project) = project.as_object_mut()
            {
                if let Some(tag) = &replacement {
                    project.insert("tag".into(), json!(tag));
                } else {
                    project.shift_remove("tag");
                }
                project.insert(
                    "updatedAt".into(),
                    json!(date.get_or_insert_with(self::date)),
                );
            }
        }
        Ok(())
    })
}

pub fn projects(config: &Map<String, Value>) -> &[Value] {
    config
        .get("projects")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_deletion_requires_confirmation_and_preserves_other_preferences() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store::new(profile.path().join("config.json"));
        set_preference(&store, "unknownPreference", json!(42)).unwrap();
        set_preference(
            &store,
            Toggle::RequireProjectDeletionConfirmation.key(),
            json!(false),
        )
        .unwrap();
        set_preference(&store, Toggle::RemoveFromDiskByDefault.key(), json!(true)).unwrap();
        set_preference(
            &store,
            Toggle::RequireProjectDeletionConfirmation.key(),
            json!(false),
        )
        .unwrap();
        let config = store.read().unwrap();
        assert_eq!(
            config[PREFERENCES]["requireProjectDeletionConfirmation"],
            true
        );
        assert_eq!(config[PREFERENCES]["unknownPreference"], 42);
    }

    #[test]
    fn favorite_reorder_preserves_live_membership_and_tag_change_matches_all_colors() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store::new(profile.path().join("config.json"));
        store
            .update(|config| {
                config.insert(
                    "projects".into(),
                    json!([
                        {"id":"a","isFavorite":true,"favoritePosition":0,"tag":"Work||#ffffff"},
                        {"id":"b","isFavorite":true,"favoritePosition":1,"tag":"Work||#000000"},
                        {"id":"c","isFavorite":false,"tag":"Other||#000000"},
                        {"id":"d","isFavorite":true,"favoritePosition":2},
                    ]),
                );
            })
            .unwrap();
        save_favorites(
            &store,
            &["c".into(), "b".into(), "b".into(), "a".into()],
            &[],
        )
        .unwrap();
        change_tag(&store, "Work||#ffffff", Some(("Team", "#abcdef"))).unwrap();
        let config = store.read().unwrap();
        let list = projects(&config);
        assert_eq!(
            favorites(list)
                .iter()
                .map(|project| project["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["b", "a", "d"]
        );
        assert!(list[2].get("favoritePosition").is_none());
        assert_eq!(list[0]["tag"], "Team||#abcdef");
        assert_eq!(list[1]["tag"], "Team||#abcdef");
        assert_eq!(list[2]["tag"], "Other||#000000");
        change_tag(&store, "Team||#abcdef", None).unwrap();
        assert!(projects(&store.read().unwrap())[0].get("tag").is_none());
    }

    #[test]
    fn favorite_save_applies_explicit_removals_and_reorder_without_dropping_projects() {
        let profile = tempfile::tempdir().unwrap();
        let store = Store::new(profile.path().join("config.json"));
        store
            .update(|config| {
                config.insert(
                    "projects".into(),
                    json!([
                        {"id":"a","isFavorite":true,"favoritePosition":0,"path":"/keep/a","tag":"Work"},
                        {"id":"b","isFavorite":true,"favoritePosition":1},
                        {"id":"c","isFavorite":true,"favoritePosition":2},
                        {"id":"new","isFavorite":true,"favoritePosition":3},
                        {"id":"ordinary","isFavorite":false,"updatedAt":"before"}
                    ]),
                );
            })
            .unwrap();
        save_favorites(
            &store,
            &["c".into(), "a".into(), "b".into()],
            &["a".into(), "missing".into(), "ordinary".into()],
        )
        .unwrap();
        let config = store.read().unwrap();
        let list = projects(&config);
        assert_eq!(
            favorites(list)
                .iter()
                .map(|project| project["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["c", "b", "new"]
        );
        assert_eq!(list.len(), 5);
        assert_eq!(list[0]["isFavorite"], false);
        assert_eq!(list[0]["path"], "/keep/a");
        assert_eq!(list[0]["tag"], "Work");
        assert!(list[0].get("favoritePosition").is_none());
        assert_eq!(list[4]["updatedAt"], "before");

        save_favorites(&store, &[], &["b".into(), "c".into(), "new".into()]).unwrap();
        let config = store.read().unwrap();
        assert!(favorites(projects(&config)).is_empty());
        assert_eq!(projects(&config).len(), 5);
    }
}
