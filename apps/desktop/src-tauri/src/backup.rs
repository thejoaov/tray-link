use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maud::html;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tray_core::project_list::Project;
use tray_core::storage::Store;

use crate::local_views::{self, PREFERENCES, text};
use crate::popover::data;

const WINDOW: &str = "library-restore";
const FORMAT: &str = "tray-link-library";
const VERSION: u32 = 1;
const MAX_SIZE: u64 = 32 * 1024 * 1024;
const MACHINE_PREFERENCES: [&str; 2] = ["launchOnLogin", "hasInstalledCli"];

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    format: String,
    version: u32,
    projects: Vec<Value>,
    preferences: Map<String, Value>,
    collapsed_sections: Map<String, Value>,
}

#[derive(Default)]
pub struct PendingBackup(Mutex<Option<(String, Backup)>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    token: String,
    projects: Vec<PreviewProject>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewProject {
    id: String,
    name: String,
    path: String,
    remote: bool,
    available: bool,
}

#[derive(Deserialize)]
pub struct Mapping {
    id: String,
    path: Option<PathBuf>,
    skip: bool,
}

#[derive(Default, Serialize)]
pub struct RestoreResult {
    added: usize,
    duplicates: usize,
    skipped: usize,
}

impl Backup {
    fn from_profile(profile: &Map<String, Value>) -> Result<Self, String> {
        let mut backup = Self {
            format: FORMAT.into(),
            version: VERSION,
            projects: profile
                .get("projects")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            preferences: profile
                .get(PREFERENCES)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            collapsed_sections: profile
                .get("collapsed-sections")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
        };
        if let Some(collapsed) = profile.get("favorites-collapsed").and_then(|value| {
            value
                .as_bool()
                .or_else(|| value.as_str().map(|value| value == "true"))
        }) {
            backup
                .collapsed_sections
                .entry("header-favorites")
                .or_insert(json!(collapsed));
        }
        backup.validate()?;
        Ok(backup)
    }

    fn validate(&mut self) -> Result<(), String> {
        if self.format != FORMAT || self.version != VERSION {
            return Err("unsupportedBackup".into());
        }
        let mut ids = HashSet::new();
        for entry in &self.projects {
            let project =
                serde_json::from_value::<Project>(entry.clone()).map_err(|_| "invalidBackup")?;
            if project.id.is_empty() || project.name.trim().is_empty() || !ids.insert(project.id) {
                return Err("invalidBackup".into());
            }
            if entry["remote"].is_null() {
                if project.path.is_empty() || project.path.contains('\0') {
                    return Err("invalidBackup".into());
                }
            } else {
                let remote =
                    crate::remote_projects::destination(entry).map_err(|_| "invalidBackup")?;
                if project.path != remote.location() {
                    return Err("invalidBackup".into());
                }
            }
        }
        for key in MACHINE_PREFERENCES {
            self.preferences.remove(key);
        }
        Ok(())
    }

    fn merge(
        &self,
        store: &Store,
        mappings: Vec<Mapping>,
        preferences: bool,
    ) -> Result<RestoreResult, String> {
        let project_ids: HashSet<&str> = self
            .projects
            .iter()
            .filter_map(|project| project["id"].as_str())
            .collect();
        let mut by_id = HashMap::new();
        for mapping in mappings {
            if !project_ids.contains(mapping.id.as_str())
                || by_id.insert(mapping.id.clone(), mapping).is_some()
            {
                return Err("invalidBackupMapping".into());
            }
        }

        let mut imported = self.projects.clone();
        data::sort_projects(&mut imported);
        let mut staged = Vec::new();
        let mut result = RestoreResult::default();
        for mut project in imported {
            let id = project["id"].as_str().ok_or("invalidBackup")?;
            let mapping = by_id.get(id);
            if mapping.is_some_and(|mapping| mapping.skip) {
                result.skipped += 1;
                continue;
            }
            let remap = mapping.and_then(|mapping| mapping.path.as_deref());
            if project["remote"].is_null() {
                let path = remap
                    .or_else(|| project["path"].as_str().map(Path::new))
                    .ok_or("invalidBackupMapping")?;
                let available = if remap.is_some() {
                    path.is_absolute() && path.is_dir()
                } else {
                    original_folder_available(path)
                };
                if !available {
                    return Err("invalidBackupMapping".into());
                }
                project["path"] = json!(path.to_str().ok_or("invalidBackupMapping")?);
            } else if remap.is_some() {
                return Err("invalidBackupMapping".into());
            }
            staged.push(project);
        }

        store.edit(|config| {
            let projects = data::projects_mut(config)?;
            let mut ids: HashSet<String> = projects
                .iter()
                .filter_map(|project| project["id"].as_str().map(str::to_owned))
                .collect();
            let mut known_paths: HashSet<String> = projects
                .iter()
                .filter_map(|project| project["path"].as_str().map(path_key))
                .collect();
            let next_index = |field: &str| {
                projects
                    .iter()
                    .filter_map(|project| project[field].as_f64())
                    .fold(-1., f64::max)
                    + 1.
            };
            let mut next_position = next_index("position");
            // Older profiles can contain favorites without an explicit rank.
            let first_favorite = next_index("favoritePosition").max(projects.len() as f64);
            let mut added_favorites = Vec::new();
            for mut project in staged {
                let path = project["path"].as_str().ok_or("invalidBackup")?;
                if !known_paths.insert(path_key(path)) {
                    result.duplicates += 1;
                    continue;
                }
                let id = project["id"].as_str().ok_or("invalidBackup")?;
                if !ids.insert(id.to_owned()) {
                    let new_id = uuid::Uuid::new_v4().to_string();
                    ids.insert(new_id.clone());
                    project["id"] = json!(new_id);
                }
                project["position"] = json!(next_position);
                next_position += 1.;
                if project["isFavorite"] == true {
                    added_favorites.push(projects.len());
                }
                projects.push(project);
                result.added += 1;
            }
            added_favorites.sort_by(|&a, &b| {
                let rank = |index: usize| {
                    projects[index]["favoritePosition"]
                        .as_f64()
                        .unwrap_or_default()
                };
                rank(a).total_cmp(&rank(b))
            });
            for (offset, index) in added_favorites.into_iter().enumerate() {
                projects[index]["favoritePosition"] = json!(first_favorite + offset as f64);
            }
            if preferences {
                extend_section(config, PREFERENCES, &self.preferences)?;
                extend_section(config, "collapsed-sections", &self.collapsed_sections)?;
            }
            Ok(result)
        })
    }
}

fn path_key(path: &str) -> String {
    if cfg!(windows) && !path.starts_with("ssh://") && !path.starts_with("wsl://") {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.to_owned()
    }
}

fn original_folder_available(path: &Path) -> bool {
    // A backup may name a network share. Prompt for an explicit folder selection first.
    #[cfg(windows)]
    if matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
        if !matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return false;
    }
    path.is_absolute() && path.is_dir()
}

fn extend_section(
    config: &mut Map<String, Value>,
    key: &str,
    additions: &Map<String, Value>,
) -> Result<(), String> {
    config
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("invalidBackupProfile")?
        .extend(additions.clone());
    Ok(())
}

pub fn export(window: &WebviewWindow, store: &Store) -> Result<(), String> {
    let profile = store.read()?;
    let language = local_views::locale(profile.get(PREFERENCES));
    let t = |key: &str| text(language, key);
    let backup = Backup::from_profile(&profile).map_err(|key| t(&key))?;
    let contents = serde_json::to_vec_pretty(&backup).map_err(|error| error.to_string())?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let Some(path) = window
        .dialog()
        .file()
        .set_title(t("exportLibrary"))
        .set_file_name("tray-link-library.json")
        .add_filter("JSON", &["json"])
        .set_parent(window)
        .blocking_save_file()
    else {
        return Ok(());
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let protected = store.path().canonicalize().ok();
    if path == store.path() || protected.is_some() && path.canonicalize().ok() == protected {
        return Err(t("backupIsLiveProfile").into());
    }
    let parent = path.parent().ok_or_else(|| t("backupWriteFailed"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| t("backupWriteFailed"))?;
    file.write_all(&contents)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| t("backupWriteFailed"))?;
    file.persist(&path).map_err(|_| t("backupWriteFailed"))?;
    Ok(())
}

pub fn open(app: &AppHandle, store: &Store) -> Result<(), String> {
    let config = store.read()?;
    let language = local_views::locale(config.get(PREFERENCES));
    let t = |key: &str| text(language, key);
    let title = t("restoreLibrary");
    let content = html! {
        main class="library-dialog" id="backup-restore" data-summary=(t("backupSummary")) {
            h1 { (title) }
            p class="hint" { (t("backupRestoreHint")) }
            div class="dialog-actions source-actions" {
                button type="button" id="choose-backup" { (t("chooseBackup")) }
                span id="backup-file" {}
            }
            form hidden {
                ul id="backup-projects" aria-label=(t("backupProjects")) {}
                label class="check" {
                    input type="checkbox" id="restore-preferences" checked;
                    (t("restorePreferences"))
                }
                p class="hint" { (t("backupTrustHint")) }
                div class="dialog-actions" {
                    button type="button" id="cancel-restore" { (t("cancel")) }
                    button type="submit" class="primary" { (title) }
                }
            }
            p class="dialog-status" role="status" hidden {}
            template {
                li class="preview-project" {
                    strong class="preview-name" {}
                    small class="preview-path" {}
                    small class="hint missing-folder" { (t("backupMissingFolder")) }
                    div class="project-controls" {
                        button type="button" class="remap" { (t("chooseBackupFolder")) }
                        label class="check" { input type="checkbox" class="skip"; (t("skipBackupProject")) }
                    }
                }
            }
        }
    };
    let document = local_views::document(
        language,
        title,
        "./library-dialog.css",
        "./library-backup.js",
        content,
    );
    local_views::open(app, WINDOW, title, (490., 550.), document)?
        .set_focus()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn preview_library_backup(
    window: WebviewWindow,
    store: State<'_, Store>,
    pending: State<'_, PendingBackup>,
) -> Result<Option<Preview>, String> {
    let language = require_restore(&window, &store)?;
    let t = |key: &str| text(language, key);
    let Some(path) = window
        .dialog()
        .file()
        .set_title(t("chooseBackup"))
        .add_filter("JSON", &["json"])
        .set_parent(&window)
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let mut contents = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_SIZE + 1).read_to_end(&mut contents))
        .map_err(|_| t("invalidBackup"))?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let mut backup: Backup = serde_json::from_slice(&contents).map_err(|_| t("invalidBackup"))?;
    backup.validate().map_err(|key| t(&key))?;
    let projects = backup
        .projects
        .iter()
        .map(|project| {
            let path = project["path"].as_str().unwrap_or_default();
            let remote = !project["remote"].is_null();
            PreviewProject {
                id: project["id"].as_str().unwrap_or_default().into(),
                name: project["name"].as_str().unwrap_or_default().into(),
                path: path.into(),
                remote,
                available: remote || original_folder_available(Path::new(path)),
            }
        })
        .collect();
    let token = uuid::Uuid::new_v4().to_string();
    *pending.0.lock().map_err(|error| error.to_string())? = Some((token.clone(), backup));
    Ok(Some(Preview { token, projects }))
}

#[tauri::command]
pub async fn choose_library_folder(
    window: WebviewWindow,
    store: State<'_, Store>,
) -> Result<Option<String>, String> {
    let language = require_restore(&window, &store)?;
    window
        .dialog()
        .file()
        .set_title(text(language, "chooseBackupFolder"))
        .set_parent(&window)
        .blocking_pick_folder()
        .map(|path| {
            path.into_path()
                .map_err(|error| error.to_string())?
                .into_os_string()
                .into_string()
                .map_err(|_| text(language, "invalidBackupMapping").into())
        })
        .transpose()
}

#[tauri::command]
pub async fn restore_library_backup(
    window: WebviewWindow,
    store: State<'_, Store>,
    pending: State<'_, PendingBackup>,
    token: String,
    mappings: Vec<Mapping>,
    preferences: bool,
) -> Result<RestoreResult, String> {
    let language = require_restore(&window, &store)?;
    let mut pending = pending.0.lock().map_err(|error| error.to_string())?;
    let (_, backup) = pending
        .as_ref()
        .filter(|(active, _)| active == &token)
        .ok_or_else(|| text(language, "invalidBackup"))?;
    let result = backup
        .merge(&store, mappings, preferences)
        .map_err(|key| match key.as_str() {
            "invalidBackup" | "invalidBackupMapping" | "invalidBackupProfile" => {
                text(language, &key).into()
            }
            _ => key,
        })?;
    pending.take();
    let app = window.app_handle();
    let _ = app.emit("preferencesChanged", ());
    Ok(result)
}

#[tauri::command]
pub fn close_library_backup(
    window: WebviewWindow,
    pending: State<'_, PendingBackup>,
) -> Result<(), String> {
    if window.label() != WINDOW {
        return Err("Only the backup restore window can use this command".into());
    }
    pending.0.lock().map_err(|error| error.to_string())?.take();
    window.destroy().map_err(|error| error.to_string())
}

fn require_restore(window: &WebviewWindow, store: &Store) -> Result<&'static str, String> {
    if window.label() != WINDOW {
        return Err("Only the backup restore window can use this command".into());
    }
    Ok(local_views::locale(store.read()?.get(PREFERENCES)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_tags_favorites_and_preferences_with_a_remapped_folder() {
        let directory = tempfile::tempdir().unwrap();
        let project_path = directory.path().join("Project with spaces");
        std::fs::create_dir(&project_path).unwrap();
        let profile = json!({
            "projects": [
                {"id":"one","name":"Local","path":"/old/Local","tag":"Client||#34C759","isFavorite":true,"favoritePosition":0},
                {"id":"two","name":"Remote","path":"ssh://work/home/dev/app","remote":{"transport":"ssh","target":"work","path":"/home/dev/app"},"isFavorite":true,"favoritePosition":1}
            ],
            PREFERENCES: {"locale":"pt","showRecentProjects":false,"launchOnLogin":true},
            "collapsed-sections": {"header-recents":true},
            "app-updater-state": {"latestVersion":"99"}
        });
        let backup = Backup::from_profile(profile.as_object().unwrap()).unwrap();
        let file = serde_json::to_string(&backup).unwrap();
        let mut backup: Backup = serde_json::from_str(&file).unwrap();
        backup.validate().unwrap();

        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|profile| {
                profile.insert(
                    PREFERENCES.into(),
                    json!({"launchOnLogin":false,"existing":true}),
                );
                profile.insert(
                    "projects".into(),
                    json!([
                        {"id":"one","name":"Existing","path":directory.path(),"isFavorite":true}
                    ]),
                );
            })
            .unwrap();
        let mappings = || {
            vec![Mapping {
                id: "one".into(),
                path: Some(project_path.clone()),
                skip: false,
            }]
        };

        let result = backup.merge(&store, mappings(), true).unwrap();
        assert_eq!((result.added, result.duplicates), (2, 0));
        let restored = store.read().unwrap();
        assert_eq!(restored["projects"][0]["name"], "Existing");
        assert_ne!(restored["projects"][1]["id"], "one");
        assert_eq!(restored["projects"][1]["path"], json!(project_path));
        assert_eq!(restored["projects"][1]["tag"], "Client||#34C759");
        assert_eq!(restored["projects"][1]["favoritePosition"], 1.0);
        assert_eq!(restored["projects"][2]["favoritePosition"], 2.0);
        assert_eq!(restored["projects"][2]["remote"]["target"], "work");
        assert_eq!(
            restored[PREFERENCES],
            json!({"locale":"pt","showRecentProjects":false,"launchOnLogin":false,"existing":true})
        );
        assert_eq!(restored["collapsed-sections"]["header-recents"], true);
        assert!(!restored.contains_key("app-updater-state"));
        let second = backup.merge(&store, mappings(), false).unwrap();
        assert_eq!((second.added, second.duplicates), (0, 2));
        assert_eq!(restored, store.read().unwrap());
    }

    #[test]
    fn invalid_remap_leaves_the_profile_byte_for_byte_intact() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|profile| {
                profile.insert("untouched".into(), json!(true));
            })
            .unwrap();
        let snapshot = std::fs::read(store.path()).unwrap();
        let profile = json!({
            "projects": [
                {"id":"one","name":"Valid","path":directory.path()},
                {"id":"two","name":"Missing","path":directory.path().join("missing")}
            ],
            PREFERENCES: {"locale":"pt"}
        });
        let mut backup = Backup::from_profile(profile.as_object().unwrap()).unwrap();
        assert!(backup.merge(&store, Vec::new(), true).is_err());
        assert_eq!(snapshot, std::fs::read(store.path()).unwrap());
        backup.version += 1;
        assert_eq!(backup.validate().unwrap_err(), "unsupportedBackup");
    }
}
