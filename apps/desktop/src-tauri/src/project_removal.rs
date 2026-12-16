use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use maud::{Markup, html};
use serde::Deserialize;
use serde_json::Value;
#[cfg(target_os = "linux")]
use tauri::WebviewWindow;
#[cfg(target_os = "linux")]
use tauri::WindowEvent;
use tauri::{AppHandle, Emitter, Manager};
#[cfg(target_os = "linux")]
use tauri_plugin_dialog::DialogExt;
use tray_core::storage::Store;

use crate::local_views::{self, PREFERENCES, text};

const WINDOW: &str = "remove-project";
const REMOVED: &str = "projectRemoved";

#[derive(Default)]
pub struct PendingRemoval(Mutex<Option<Project>>);

#[derive(Deserialize, Clone)]
struct Project {
    id: String,
    name: String,
    path: PathBuf,
    #[serde(default)]
    remote: Option<Value>,
}

pub fn request(app: &AppHandle, id: &str) -> Result<(), String> {
    let store = app.state::<Store>();
    let data = store.read()?;
    let Some(project) = data
        .get("projects")
        .and_then(Value::as_array)
        .and_then(|projects| {
            projects
                .iter()
                .find(|project| project["id"].as_str() == Some(id))
        })
    else {
        return Err("Project no longer exists".into());
    };
    let project: Project =
        serde_json::from_value(project.clone()).map_err(|error| error.to_string())?;
    let prefs = data.get(PREFERENCES).unwrap_or(&Value::Null);
    let require_confirmation = prefs["requireProjectDeletionConfirmation"]
        .as_bool()
        .unwrap_or(true);
    let delete_files =
        project.remote.is_none() && prefs["removeFromDiskByDefault"].as_bool().unwrap_or(false);

    if !require_confirmation && !delete_files {
        remove(&store, &project, false).map_err(|error| error.to_string())?;
        notify_removed(app, &project.id);
        return Ok(());
    }

    let state = app.state::<PendingRemoval>();
    let mut pending = state.0.lock().map_err(|error| error.to_string())?;
    if pending.is_some() {
        drop(pending);
        if let Some(window) = app.get_webview_window(WINDOW) {
            window.set_focus().map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    let locale = local_views::locale(Some(prefs));
    let title = text(locale, "removeProjectTitle");
    let document = render(
        locale,
        &project.name,
        project.remote.is_none(),
        delete_files,
    );
    *pending = Some(project);
    drop(pending);
    #[cfg(any(target_os = "macos", windows))]
    {
        let _ = (title, document);
        let result = crate::system_ui::forms::removal(app);
        if result.is_err() {
            clear_pending(app);
        }
        result
    }
    #[cfg(target_os = "linux")]
    {
        let window = match local_views::open(app, WINDOW, title, (420., 260.), None, document) {
            Ok(window) => window,
            Err(error) => {
                clear_pending(app);
                return Err(error);
            }
        };
        let handle = app.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                clear_pending(&handle);
            }
        });
        window.set_focus().map_err(|error| error.to_string())
    }
}

#[allow(dead_code)]
fn clear_pending(app: &AppHandle) {
    if let Ok(mut pending) = app.state::<PendingRemoval>().0.lock() {
        pending.take();
    }
}

#[allow(dead_code)]
fn render(locale: &str, name: &str, local: bool, delete_files: bool) -> Markup {
    let title = text(locale, "removeProjectTitle");
    let content = html! {
        form id="project-removal" {
            h1 { (title) }
            p class="project-name" { (name) }
            @if local {
                label class="delete-files" {
                    input id="delete-from-disk" type="checkbox" role="switch" checked[delete_files];
                    span { (text(locale, "deleteFilesFromDisk")) }
                }
            }
            p id="project-removal-error" role="alert" hidden {}
            div class="actions" {
                button id="cancel-removal" type="button" { (text(locale, "cancel")) }
                button id="confirm-removal" type="submit" { (text(locale, "remove")) }
            }
        }
    };
    local_views::document(
        locale,
        title,
        "./project-removal.css",
        "./project-removal.js",
        content,
    )
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_confirm(app: &AppHandle, delete_from_disk: bool) -> Result<(), String> {
    let store = app.state::<Store>();
    let state = app.state::<PendingRemoval>();
    let mut pending = state.0.lock().map_err(|error| error.to_string())?;
    let project = pending
        .as_ref()
        .ok_or("No project removal is pending")?
        .clone();
    match remove(&store, &project, delete_from_disk) {
        Ok(()) => {
            pending.take();
            drop(pending);
            notify_removed(app, &project.id);
            Ok(())
        }
        Err(RemovalError::Disk(_)) => {
            let language = local_views::locale(
                store
                    .read()
                    .ok()
                    .as_ref()
                    .and_then(|data| data.get(PREFERENCES)),
            );
            Err(text(language, "couldNotDeleteFromDisk")
                .replace("{{path}}", &project.path.to_string_lossy())
                .to_owned())
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn pending_summary(app: &AppHandle) -> Option<(String, bool, bool)> {
    let state = app.state::<PendingRemoval>();
    let pending = state.0.lock().ok()?;
    let project = pending.as_ref()?;
    let prefs = app
        .state::<Store>()
        .read()
        .ok()
        .and_then(|config| config.get(PREFERENCES).cloned())
        .unwrap_or(Value::Null);
    let delete =
        project.remote.is_none() && prefs["removeFromDiskByDefault"].as_bool().unwrap_or(false);
    Some((project.name.clone(), project.remote.is_none(), delete))
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_cancel(app: &AppHandle) {
    if let Ok(mut pending) = app.state::<PendingRemoval>().0.lock() {
        pending.take();
    }
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn confirm_project_removal(
    webview: WebviewWindow,
    delete_from_disk: bool,
) -> Result<(), String> {
    if webview.label() != WINDOW {
        return Err("Not a project removal window".into());
    }
    let app = webview.app_handle();
    let store = app.state::<Store>();
    let state = app.state::<PendingRemoval>();
    let pending = state.0.lock().map_err(|error| error.to_string())?;
    let project = pending.as_ref().ok_or("No project removal is pending")?;

    if let Err(error) = remove(&store, project, delete_from_disk) {
        let path = project.path.clone();
        drop(pending);
        if !matches!(error, RemovalError::Disk(_)) {
            return Err(error.to_string());
        }
        eprintln!("Could not remove project files: {error}");
        let prefs = store.read().ok();
        let locale = local_views::locale(prefs.as_ref().and_then(|data| data.get(PREFERENCES)));
        webview
            .dialog()
            .message(
                text(locale, "couldNotDeleteFromDisk").replace("{{path}}", &path.to_string_lossy()),
            )
            .title(text(locale, "deleteFailed"))
            .parent(&webview)
            .blocking_show();
        return Ok(());
    }

    let id = project.id.clone();
    drop(pending);
    notify_removed(app, &id);
    webview.destroy().map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn cancel_project_removal(webview: WebviewWindow) -> Result<(), String> {
    if webview.label() != WINDOW {
        return Err("Not a project removal window".into());
    }
    webview.destroy().map_err(|error| error.to_string())
}

fn notify_removed(app: &AppHandle, id: &str) {
    if let Err(error) = app.emit_to(crate::POPOVER, REMOVED, id) {
        eprintln!("Could not notify the project list: {error}");
    }
}

#[derive(Debug)]
enum RemovalError {
    Disk(io::Error),
    Store(String),
}

impl std::fmt::Display for RemovalError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disk(error) => error.fmt(formatter),
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

fn remove(store: &Store, target: &Project, delete_from_disk: bool) -> Result<(), RemovalError> {
    let mut disk_error = None;
    let result = store.edit(|data| {
        let projects = data
            .get_mut("projects")
            .and_then(Value::as_array_mut)
            .ok_or("Project list is missing")?;
        let project = projects
            .iter()
            .find(|project| project["id"].as_str() == Some(&target.id))
            .ok_or("Project no longer exists")?;
        if project["path"].as_str().map(Path::new) != Some(target.path.as_path()) {
            return Err("The project folder changed. Open the confirmation again.".into());
        }
        if delete_from_disk && (target.remote.is_some() || !project["remote"].is_null()) {
            return Err("Remote projects cannot be deleted from disk".into());
        }
        if delete_from_disk && let Err(error) = remove_files(&target.path, store.path()) {
            let message = error.to_string();
            disk_error = Some(error);
            return Err(message);
        }
        projects.retain(|project| project["id"].as_str() != Some(&target.id));
        Ok(())
    });
    result.map_err(|error| disk_error.map_or(RemovalError::Store(error), RemovalError::Disk))
}

fn remove_files(path: &Path, config_path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path.parent().is_none()
        || path.components().any(|part| part == Component::ParentDir)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid project path",
        ));
    }

    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let kind = metadata.file_type();
    if !kind.is_symlink() {
        let resolved = path.canonicalize()?;
        let config_directory = config_path
            .parent()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Invalid configuration path")
            })?
            .canonicalize()?;
        let protects_config = if kind.is_dir() {
            config_directory.starts_with(&resolved)
        } else {
            [
                config_path.file_name(),
                config_path.with_extension("lock").file_name(),
            ]
            .into_iter()
            .flatten()
            .any(|name| config_directory.join(name) == resolved)
        };
        if protects_config {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Project contains the Tray Link configuration",
            ));
        }
    }
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::FileTypeExt;
            if kind.is_symlink_dir() {
                return fs::remove_dir(path);
            }
        }
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store_with_projects(directory: &Path, project_path: &Path) -> Store {
        let store = Store::new(directory.join("app/config.json"));
        store
            .update(|data| {
                data.insert(
                    "projects".into(),
                    json!([
                        {"id": "example", "name": "Example", "path": project_path},
                        {"id": "other", "name": "Other", "path": directory.join("other")},
                    ]),
                );
                data.insert(PREFERENCES.into(), json!({"locale": "pt"}));
            })
            .unwrap();
        store
    }

    fn project(path: PathBuf) -> Project {
        Project {
            remote: None,
            id: "example".into(),
            name: "Example".into(),
            path,
        }
    }

    #[test]
    fn remote_registration_cannot_remove_a_local_directory() {
        let directory = tempfile::tempdir().unwrap();
        let location = directory.path().join("local");
        fs::create_dir(&location).unwrap();
        let store = Store::new(directory.path().join("config.json"));
        let target = project(location.clone());
        store
            .update(|data| {
                data.insert(
                    "projects".into(),
                    serde_json::json!([{
                        "id": target.id,
                        "path": location,
                        "remote": {"transport": "ssh", "target": "host", "path": "/local"}
                    }]),
                );
            })
            .unwrap();
        assert!(remove(&store, &target, true).is_err());
        assert!(location.is_dir());
        assert_eq!(
            store.read().unwrap()["projects"].as_array().unwrap().len(),
            1
        );
        assert!(
            !render("en", "Remote", false, true)
                .into_string()
                .contains("delete-from-disk")
        );
        remove(&store, &target, false).unwrap();
        assert!(location.is_dir());
    }

    #[test]
    fn removing_a_registration_preserves_files_and_other_config() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("project");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("source.txt"), "fixture").unwrap();
        let store = store_with_projects(directory.path(), &folder);

        remove(&store, &project(folder.clone()), false).unwrap();

        assert_eq!(
            fs::read_to_string(folder.join("source.txt")).unwrap(),
            "fixture"
        );
        let data = store.read().unwrap();
        assert_eq!(data["projects"].as_array().unwrap().len(), 1);
        assert_eq!(data["projects"][0]["id"], "other");
        assert_eq!(data[PREFERENCES]["locale"], "pt");
    }

    #[test]
    fn deleting_the_registered_directory_removes_files_and_registration() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("project").join("nested");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("source.txt"), "fixture").unwrap();
        let target = folder.parent().unwrap();
        let store = store_with_projects(directory.path(), target);

        remove(&store, &project(target.into()), true).unwrap();

        assert!(!target.exists());
        assert_eq!(store.read().unwrap()["projects"][0]["id"], "other");
    }

    #[test]
    fn refuses_stale_paths_and_preserves_both_directories() {
        let directory = tempfile::tempdir().unwrap();
        let current = directory.path().join("current");
        let stale = directory.path().join("stale");
        fs::create_dir(&current).unwrap();
        fs::create_dir(&stale).unwrap();
        let store = store_with_projects(directory.path(), &current);

        assert!(matches!(
            remove(&store, &project(stale.clone()), true),
            Err(RemovalError::Store(_))
        ));
        assert!(current.is_dir() && stale.is_dir());
        assert_eq!(store.read().unwrap()["projects"][0]["id"], "example");
    }

    #[test]
    fn refuses_to_delete_the_config_directory_or_lock() {
        let directory = tempfile::tempdir().unwrap();
        let store = store_with_projects(directory.path(), directory.path());

        assert!(matches!(
            remove(&store, &project(directory.path().into()), true),
            Err(RemovalError::Disk(_))
        ));
        assert!(remove_files(store.path(), store.path()).is_err());
        assert!(remove_files(&store.path().with_extension("lock"), store.path()).is_err());
        assert_eq!(store.read().unwrap()["projects"][0]["id"], "example");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_symbolic_link_leaves_its_target_alone() {
        let directory = tempfile::tempdir().unwrap();
        let actual_folder = directory.path().join("actual");
        let shortcut = directory.path().join("shortcut");
        fs::create_dir(&actual_folder).unwrap();
        std::os::unix::fs::symlink(&actual_folder, &shortcut).unwrap();
        let store = store_with_projects(directory.path(), &shortcut);

        remove(&store, &project(shortcut.clone()), true).unwrap();

        assert!(fs::symlink_metadata(shortcut).is_err());
        assert!(actual_folder.is_dir());
    }

    #[test]
    fn confirmation_escapes_project_names_and_reflects_the_saved_default() {
        let page = render("pt", "<Example & project>", true, true).into_string();
        assert!(page.contains("Remover projeto?"));
        assert!(page.contains("&lt;Example &amp; project&gt;"));
        assert!(page.contains("role=\"switch\" checked"));
        assert!(
            !render("en", "Example", true, false)
                .into_string()
                .contains(" checked")
        );
    }
}
