use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(target_os = "linux")]
use maud::html;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
#[cfg(target_os = "linux")]
use tauri::WindowEvent;
use tauri::{AppHandle, Manager};
#[cfg(target_os = "linux")]
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tray_core::project_list::Project;
use tray_core::storage::Store;
use tray_core::tools::{BUILT_IN_CATALOG, ToolKind, catalog_entries};

use crate::local_views::{self, PREFERENCES, text};
use crate::popover::data;

#[cfg(target_os = "linux")]
const WINDOW: &str = "library-restore";
const FORMAT: &str = "tray-link-library";
const VERSION: u32 = 1;
const MAX_SIZE: u64 = 32 * 1024 * 1024;
const MACHINE_PREFERENCES: [&str; 2] = ["launchOnLogin", "hasInstalledCli"];
const TOOL_PREFERENCES: [(ToolKind, &str, &str); 3] = [
    (ToolKind::Editor, "customEditors", "defaultEditor"),
    (ToolKind::Terminal, "customTerminals", "defaultTerminal"),
    (ToolKind::Ai, "customAiTools", "defaultAiTool"),
];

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
    pub(crate) token: String,
    pub(crate) filename: String,
    pub(crate) projects: Vec<PreviewProject>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewProject {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) remote: bool,
    pub(crate) available: bool,
    pub(crate) duplicate: bool,
}

#[derive(Serialize)]
pub struct ChosenFolder {
    pub(crate) path: String,
    pub(crate) duplicate: bool,
}

#[derive(Deserialize)]
pub struct Mapping {
    pub(crate) id: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) skip: bool,
}

#[derive(Default, Serialize)]
pub struct RestoreResult {
    pub(crate) added: usize,
    pub(crate) duplicates: usize,
    pub(crate) skipped: usize,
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
        custom_tools: bool,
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
                let canonical;
                let path = if path
                    .components()
                    .any(|part| part == std::path::Component::ParentDir)
                {
                    canonical = dunce::canonicalize(path).map_err(|_| "invalidBackupMapping")?;
                    canonical.as_path()
                } else {
                    path
                };
                project["path"] = json!(path.to_str().ok_or("invalidBackupMapping")?);
            } else if remap.is_some() {
                return Err("invalidBackupMapping".into());
            }
            staged.push(project);
        }

        store.edit(|config| {
            if preferences {
                merge_preferences(config, &self.preferences, custom_tools)?;
                extend_section(config, "collapsed-sections", &self.collapsed_sections)?;
            }
            let approved_tools = approved_commands(config.get(PREFERENCES));
            let projects = data::projects_mut(config)?;
            let mut ids: HashSet<String> = projects
                .iter()
                .filter_map(|project| project["id"].as_str().map(str::to_owned))
                .collect();
            let mut known_paths = known_paths(projects);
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
                sanitize_project(&mut project, &approved_tools, preferences)?;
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
            Ok(result)
        })
    }
}

fn path_key(path: &str) -> String {
    if path.starts_with("ssh://") || path.starts_with("wsl://") {
        return path.to_owned();
    }
    let local = Path::new(path);
    let normalized = if local_folder_can_be_checked(local) {
        local
            .canonicalize()
            .unwrap_or_else(|_| local.components().collect())
    } else {
        local.components().collect()
    };
    let path = normalized.to_string_lossy();
    if cfg!(windows) {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.into_owned()
    }
}

fn known_paths(projects: &[Value]) -> HashSet<String> {
    projects
        .iter()
        .filter_map(|entry| entry["path"].as_str().map(path_key))
        .collect()
}

fn local_folder_can_be_checked(path: &Path) -> bool {
    // A backup may name a network share. Prompt for an explicit folder selection first.
    #[cfg(windows)]
    if matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
        if !matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return false;
    }
    path.is_absolute()
}

fn original_folder_available(path: &Path) -> bool {
    local_folder_can_be_checked(path) && path.is_dir()
}

fn approved_commands(preferences: Option<&Value>) -> [HashSet<String>; 3] {
    TOOL_PREFERENCES.map(|(kind, list, _)| {
        let catalog = catalog_entries(BUILT_IN_CATALOG, kind).unwrap_or_default();
        let customs = preferences.and_then(|value| value[list].as_array());
        catalog
            .iter()
            .chain(customs.into_iter().flatten())
            .filter_map(|entry| entry["command"].as_str())
            .map(str::to_owned)
            .collect()
    })
}

fn sanitize_project(
    entry: &mut Value,
    commands: &[HashSet<String>; 3],
    preferences: bool,
) -> Result<(), String> {
    const PORTABLE_FIELDS: [&str; 11] = [
        "id",
        "name",
        "path",
        "remote",
        "tag",
        "isFavorite",
        "favoritePosition",
        "position",
        "createdAt",
        "updatedAt",
        "source",
    ];
    let fields = entry.as_object_mut().ok_or("invalidBackup")?;
    fields.retain(|key, value| {
        PORTABLE_FIELDS.contains(&key.as_str())
            || preferences
                && TOOL_PREFERENCES
                    .iter()
                    .zip(commands)
                    .any(|((_, _, field), allowed)| {
                        key == field && value.as_str().is_some_and(|v| allowed.contains(v))
                    })
    });
    Ok(())
}

fn merge_preferences(
    config: &mut Map<String, Value>,
    imported: &Map<String, Value>,
    custom_tools: bool,
) -> Result<(), String> {
    let prefs = config.entry(PREFERENCES).or_insert_with(|| json!({}));
    let values = prefs.as_object_mut().ok_or("invalidBackupProfile")?;
    values.extend(
        imported
            .iter()
            .filter(|(key, _)| {
                !MACHINE_PREFERENCES.contains(&key.as_str())
                    && !TOOL_PREFERENCES
                        .iter()
                        .any(|(_, list, default)| key.as_str() == *list || key.as_str() == *default)
            })
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    if custom_tools {
        for (_, key, _) in TOOL_PREFERENCES {
            let Some(imported) = imported.get(key).and_then(Value::as_array) else {
                continue;
            };
            let current = values
                .entry(key)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or("invalidBackupProfile")?;
            for tool in imported {
                let Some(command) = tool["command"].as_str().filter(|v| !v.trim().is_empty())
                else {
                    continue;
                };
                if tool["name"]
                    .as_str()
                    .is_some_and(|name| !name.trim().is_empty())
                    && !current
                        .iter()
                        .any(|entry| entry["command"] == command || entry["name"] == tool["name"])
                {
                    current.push(tool.clone());
                }
            }
        }
    }
    let commands = approved_commands(Some(prefs));
    for ((_, _, field), allowed) in TOOL_PREFERENCES.into_iter().zip(commands) {
        if let Some(default) = imported.get(field)
            && (default.is_null()
                || default
                    .as_str()
                    .is_some_and(|value| allowed.contains(value)))
        {
            prefs[field] = default.clone();
        }
    }
    if prefs["removeFromDiskByDefault"] == true {
        prefs["requireProjectDeletionConfirmation"] = json!(true);
    }
    Ok(())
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

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_cancel(app: &AppHandle) {
    if let Ok(mut pending) = app.state::<PendingBackup>().0.lock() {
        pending.take();
    }
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_export(app: &AppHandle) -> Result<Option<String>, String> {
    let store = app.state::<Store>();
    let profile = store.read()?;
    let language = local_views::locale(profile.get(PREFERENCES));
    let t = |key: &str| text(language, key);
    let backup = Backup::from_profile(&profile).map_err(|_| t("invalidExportProfile"))?;
    let contents = serde_json::to_vec_pretty(&backup).map_err(|error| error.to_string())?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let Some(directory) = app
        .dialog()
        .file()
        .set_title(t("chooseExportFolder"))
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let directory = directory.into_path().map_err(|error| error.to_string())?;
    let stamp = data::date().replace(':', "-");
    let path = directory.join(format!("tray-link-library-{stamp}.json"));
    let mut file =
        tempfile::NamedTempFile::new_in(&directory).map_err(|_| t("backupWriteFailed"))?;
    file.write_all(&contents)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| t("backupWriteFailed"))?;
    file.persist_noclobber(&path)
        .map_err(|_| t("backupWriteFailed"))?;
    Ok(Some(
        t("backupExported").replace("{path}", &path.to_string_lossy()),
    ))
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_preview(app: &AppHandle) -> Result<Option<Preview>, String> {
    let store = app.state::<Store>();
    let pending = app.state::<PendingBackup>();
    let language = local_views::locale(store.read()?.get(PREFERENCES));
    let t = |key: &str| text(language, key);
    #[cfg(debug_assertions)]
    let chosen = std::env::var_os("TRAY_LINK_PREVIEW_BACKUP_FILE").map(std::path::PathBuf::from);
    #[cfg(not(debug_assertions))]
    let chosen: Option<std::path::PathBuf> = None;
    let path = match chosen {
        Some(path) => path,
        None => {
            let Some(path) = app
                .dialog()
                .file()
                .set_title(t("chooseBackup"))
                .add_filter("JSON", &["json"])
                .blocking_pick_file()
            else {
                return Ok(None);
            };
            path.into_path().map_err(|error| error.to_string())?
        }
    };
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut contents = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_SIZE + 1).read_to_end(&mut contents))
        .map_err(|_| t("invalidBackup"))?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let mut backup: Backup = serde_json::from_slice(&contents).map_err(|_| t("invalidBackup"))?;
    backup.validate().map_err(|key| t(&key))?;
    let current = store.read()?;
    let existing = current
        .get("projects")
        .and_then(Value::as_array)
        .map(|projects| known_paths(projects))
        .unwrap_or_default();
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
                duplicate: existing.contains(&path_key(path)),
            }
        })
        .collect();
    let token = uuid::Uuid::new_v4().to_string();
    *pending.0.lock().map_err(|error| error.to_string())? = Some((token.clone(), backup));
    Ok(Some(Preview {
        token,
        filename,
        projects,
    }))
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_choose_folder(app: &AppHandle) -> Result<Option<ChosenFolder>, String> {
    let store = app.state::<Store>();
    let language = local_views::locale(store.read()?.get(PREFERENCES));
    app.dialog()
        .file()
        .set_title(text(language, "chooseBackupFolder"))
        .blocking_pick_folder()
        .map(|path| {
            let path = path
                .into_path()
                .map_err(|error| error.to_string())?
                .into_os_string()
                .into_string()
                .map_err(|_| text(language, "invalidBackupMapping"))?;
            let duplicate = store
                .read()?
                .get("projects")
                .and_then(Value::as_array)
                .is_some_and(|projects| known_paths(projects).contains(&path_key(&path)));
            Ok(ChosenFolder { path, duplicate })
        })
        .transpose()
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_restore(
    app: &AppHandle,
    token: String,
    mappings: Vec<Mapping>,
    preferences: bool,
    custom_tools: bool,
) -> Result<RestoreResult, String> {
    let store = app.state::<Store>();
    let pending = app.state::<PendingBackup>();
    let language = local_views::locale(store.read()?.get(PREFERENCES));
    let mut pending = pending.0.lock().map_err(|error| error.to_string())?;
    let (_, backup) = pending
        .as_ref()
        .filter(|(active, _)| active == &token)
        .ok_or_else(|| text(language, "invalidBackup"))?;
    let result = backup
        .merge(&store, mappings, preferences, custom_tools)
        .map_err(|key| match key.as_str() {
            "invalidBackup" | "invalidBackupMapping" | "invalidBackupProfile" => {
                text(language, &key).into()
            }
            _ => key,
        })?;
    pending.take();
    drop(pending);
    let _ = crate::settings::preferences_changed(app);
    Ok(result)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn export_library_backup(
    window: WebviewWindow,
    store: State<'_, Store>,
) -> Result<Option<String>, String> {
    if window.label() != "settings" {
        return Err("Only Settings can export backups".into());
    }
    let profile = store.read()?;
    let language = local_views::locale(profile.get(PREFERENCES));
    let t = |key: &str| text(language, key);
    let backup = Backup::from_profile(&profile).map_err(|_| t("invalidExportProfile"))?;
    let contents = serde_json::to_vec_pretty(&backup).map_err(|error| error.to_string())?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let Some(directory) = window
        .dialog()
        .file()
        .set_title(t("chooseExportFolder"))
        .set_parent(&window)
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let directory = directory.into_path().map_err(|error| error.to_string())?;
    let stamp = data::date().replace(':', "-");
    let path = directory.join(format!("tray-link-library-{stamp}.json"));
    let mut file =
        tempfile::NamedTempFile::new_in(&directory).map_err(|_| t("backupWriteFailed"))?;
    file.write_all(&contents)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| t("backupWriteFailed"))?;
    file.persist_noclobber(&path)
        .map_err(|_| t("backupWriteFailed"))?;
    Ok(Some(
        t("backupExported").replace("{path}", &path.to_string_lossy()),
    ))
}

pub fn open(app: &AppHandle, store: &Store) -> Result<(), String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        let _ = store;
        crate::system_ui::forms::backup_sheet(app)
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(window) = app.get_webview_window(WINDOW) {
            return window.set_focus().map_err(|error| error.to_string());
        }
        let config = store.read()?;
        let language = local_views::locale(config.get(PREFERENCES));
        let t = |key: &str| text(language, key);
        let title = t("restoreLibrary");
        let content = html! {
            main class="library-dialog" id="backup-restore" data-summary=(t("backupSummary")) data-preview-count=(t("backupPreviewCount")) {
                p class="hint" { (t("backupRestoreHint")) }
                div class="dialog-actions source-actions" {
                    button type="button" id="choose-backup" { (t("chooseBackup")) }
                    small id="backup-file" class="hint" hidden {}
                    button type="button" id="close-restore" { (t("close")) }
                }
                form hidden {
                    p id="backup-counts" class="hint" role="status" {}
                    ul id="backup-projects" tabindex="0" aria-label=(t("backupProjects")) {}
                    label class="check" {
                        input type="checkbox" id="restore-preferences" checked;
                        (t("restorePreferences"))
                    }
                    label class="check" {
                        input type="checkbox" id="restore-custom-tools";
                        (t("restoreCustomTools"))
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
                        small class="hint duplicate-project" { (t("backupDuplicate")) }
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
        let window = local_views::open(app, WINDOW, title, (490., 550.), None, document)?;
        let handle = app.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed)
                && let Ok(mut pending) = handle.state::<PendingBackup>().0.lock()
            {
                pending.take();
            }
        });
        window.set_focus().map_err(|error| error.to_string())
    }
}

#[cfg(target_os = "linux")]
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
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut contents = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_SIZE + 1).read_to_end(&mut contents))
        .map_err(|_| t("invalidBackup"))?;
    if contents.len() as u64 > MAX_SIZE {
        return Err(t("backupTooLarge").into());
    }
    let mut backup: Backup = serde_json::from_slice(&contents).map_err(|_| t("invalidBackup"))?;
    backup.validate().map_err(|key| t(&key))?;
    let current = store.read()?;
    let existing = current
        .get("projects")
        .and_then(Value::as_array)
        .map(|projects| known_paths(projects))
        .unwrap_or_default();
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
                duplicate: existing.contains(&path_key(path)),
            }
        })
        .collect();
    let token = uuid::Uuid::new_v4().to_string();
    *pending.0.lock().map_err(|error| error.to_string())? = Some((token.clone(), backup));
    Ok(Some(Preview {
        token,
        filename,
        projects,
    }))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn choose_library_folder(
    window: WebviewWindow,
    store: State<'_, Store>,
) -> Result<Option<ChosenFolder>, String> {
    let language = require_restore(&window, &store)?;
    window
        .dialog()
        .file()
        .set_title(text(language, "chooseBackupFolder"))
        .set_parent(&window)
        .blocking_pick_folder()
        .map(|path| {
            let path = path
                .into_path()
                .map_err(|error| error.to_string())?
                .into_os_string()
                .into_string()
                .map_err(|_| text(language, "invalidBackupMapping"))?;
            let current = store.read()?;
            let duplicate = current
                .get("projects")
                .and_then(Value::as_array)
                .is_some_and(|projects| known_paths(projects).contains(&path_key(&path)));
            Ok(ChosenFolder { path, duplicate })
        })
        .transpose()
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn restore_library_backup(
    window: WebviewWindow,
    store: State<'_, Store>,
    pending: State<'_, PendingBackup>,
    token: String,
    mappings: Vec<Mapping>,
    preferences: bool,
    custom_tools: bool,
) -> Result<RestoreResult, String> {
    let language = require_restore(&window, &store)?;
    let mut pending = pending.0.lock().map_err(|error| error.to_string())?;
    let (_, backup) = pending
        .as_ref()
        .filter(|(active, _)| active == &token)
        .ok_or_else(|| text(language, "invalidBackup"))?;
    let result = backup
        .merge(&store, mappings, preferences, custom_tools)
        .map_err(|key| match key.as_str() {
            "invalidBackup" | "invalidBackupMapping" | "invalidBackupProfile" => {
                text(language, &key).into()
            }
            _ => key,
        })?;
    pending.take();
    drop(pending);
    let app = window.app_handle();
    let _ = crate::settings::preferences_changed(app);
    Ok(result)
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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
            PREFERENCES: {"locale":"pt","showRecentProjects":false,"launchOnLogin":true,"checkUpdatesInBackground":true},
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
                    json!({"launchOnLogin":false,"existing":true,"checkUpdatesInBackground":false}),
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

        let result = backup.merge(&store, mappings(), true, false).unwrap();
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
            json!({"locale":"pt","showRecentProjects":false,"launchOnLogin":false,"existing":true,"checkUpdatesInBackground":true})
        );
        assert_eq!(restored["collapsed-sections"]["header-recents"], true);
        assert!(!restored.contains_key("app-updater-state"));
        let second = backup.merge(&store, mappings(), false, false).unwrap();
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
        assert!(backup.merge(&store, Vec::new(), true, false).is_err());
        assert_eq!(snapshot, std::fs::read(store.path()).unwrap());
        store
            .update(|profile| {
                profile.insert(PREFERENCES.into(), json!([]));
            })
            .unwrap();
        let snapshot_with_invalid_preferences = std::fs::read(store.path()).unwrap();
        let skip_missing = vec![Mapping {
            id: "two".into(),
            path: None,
            skip: true,
        }];
        assert_eq!(
            backup
                .merge(&store, skip_missing, true, false)
                .err()
                .as_deref(),
            Some("invalidBackupProfile")
        );
        assert_eq!(
            snapshot_with_invalid_preferences,
            std::fs::read(store.path()).unwrap()
        );
        backup.version += 1;
        assert_eq!(backup.validate().unwrap_err(), "unsupportedBackup");
    }

    #[test]
    fn backups_cannot_activate_unapproved_commands() {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let command = "unapproved-command --fixture";
        let unknown = "unregistered-command --fixture";
        let profile = json!({
            "projects": [{
                "id":"test", "name":"Project", "path":project,
                "defaultEditor":command, "defaultTerminal":unknown,
                "lastOpenedAt":"2026-12-05T10:00:00Z",
                "lastOpenedTool":{"type":"editor","command":unknown}
            }],
            PREFERENCES: {
                "defaultEditor": command,
                "defaultTerminal": unknown,
                "customEditors": [{"name":"Test fixture","command":command}]
            }
        });
        let backup = Backup::from_profile(profile.as_object().unwrap()).unwrap();
        for (preferences, custom_tools, allowed) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let store = Store::new(
                directory
                    .path()
                    .join(format!("config-{preferences}-{custom_tools}.json")),
            );
            backup
                .merge(&store, Vec::new(), preferences, custom_tools)
                .unwrap();
            let restored = store.read().unwrap();
            let project = &restored["projects"][0];
            assert_eq!(
                project["defaultEditor"].as_str(),
                allowed.then_some(command)
            );
            assert!(project["defaultTerminal"].is_null());
            assert!(project["lastOpenedTool"].is_null());
            assert!(project["lastOpenedAt"].is_null());
            let prefs = restored.get(PREFERENCES).unwrap_or(&Value::Null);
            assert_eq!(prefs["defaultEditor"].as_str(), allowed.then_some(command));
            assert_eq!(prefs["customEditors"].as_array().is_some(), allowed);
            assert!(prefs["defaultTerminal"].is_null());
        }
    }

    #[test]
    fn equivalent_existing_folders_are_kept_as_one_project() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("project");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|profile| {
                profile.insert(
                    "projects".into(),
                    json!([{"id":"original","name":"Original","path":root}]),
                );
            })
            .unwrap();
        let profile = json!({
            "projects": [{"id":"imported","name":"Imported","path":root.join("nested").join("..")}],
        });
        let backup = Backup::from_profile(profile.as_object().unwrap()).unwrap();
        let result = backup.merge(&store, Vec::new(), true, false).unwrap();
        assert_eq!((result.added, result.duplicates), (0, 1));
        assert_eq!(store.read().unwrap()["projects"][0]["id"], "original");
    }
}
