#[cfg(not(target_os = "macos"))]
use maud::html;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tray_core::storage::Store;
use tray_launcher::remote::Destination;

use crate::local_views::{self, PREFERENCES, text};
use crate::popover::data;

const WINDOW: &str = "remote-project";

pub fn destination(project: &Value) -> Result<Destination<'_>, &'static str> {
    let remote = &project["remote"];
    Destination::new(
        remote["transport"].as_str().unwrap_or_default(),
        remote["target"].as_str().unwrap_or_default(),
        remote["path"].as_str().unwrap_or_default(),
    )
}

pub fn open(app: &AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let handle = app.clone();
        app.run_on_main_thread(move || crate::native::sheets::remote_project(&handle))
            .map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
    let store = app.state::<Store>();
    let config = store.read()?;
    let language = local_views::locale(config.get(PREFERENCES));
    let t = |key| text(language, key);
    let title = t("addRemoteProject");
    let content = html! {
        main class="library-dialog" {
            form id="remote-project" {
                label { (t("remoteProjectName"))
                    input name="name" autocomplete="off" maxlength="120" required autofocus;
                }
                label { (t("remoteConnection"))
                    select name="transport" {
                        option value="ssh" { "SSH" }
                        option value="wsl" disabled[!cfg!(windows)] { "WSL" }
                    }
                }
                label { span data-ssh=(t("sshTarget")) data-wsl=(t("wslTarget")) { (t("sshTarget")) }
                    input name="target" autocomplete="off" spellcheck="false" maxlength="255" placeholder="dev-server" required;
                }
                p class="hint" data-ssh=(t("sshHint")) data-wsl=(t("wslHint")) { (t("sshHint")) }
                label { (t("remoteFolder"))
                    input name="path" autocomplete="off" spellcheck="false" maxlength="4096" placeholder="/home/dev/project" required;
                }
                p class="dialog-status" role="alert" hidden {}
                div class="dialog-actions" {
                    button type="button" id="cancel" { (t("cancel")) }
                    button type="submit" class="primary" { (t("save")) }
                }
            }
        }
    };
    let document = local_views::document(
        language,
        title,
        "./library-dialog.css",
        "./remote-project.js",
        content,
    );
    local_views::open(app, WINDOW, title, (420., 450.), document)?
        .set_focus()
        .map_err(|error| error.to_string())
    }
}

#[derive(Deserialize)]
pub struct Draft {
    pub(crate) name: String,
    pub(crate) transport: String,
    pub(crate) target: String,
    pub(crate) path: String,
}

impl Draft {
    #[cfg(target_os = "macos")]
    pub(crate) fn new(
        name: String,
        transport: String,
        target: String,
        path: String,
    ) -> Self {
        Self {
            name,
            transport,
            target,
            path,
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn native_save(app: &AppHandle, draft: Draft) -> Result<(), String> {
    let store = app.state::<Store>();
    let config = store.read()?;
    let language = local_views::locale(config.get(PREFERENCES));
    let t = |key| text(language, key);
    let name = draft.name.trim();
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(t("invalidRemoteName").into());
    }
    let destination =
        Destination::new(&draft.transport, draft.target.trim(), &draft.path).map_err(t)?;
    if draft.transport == "wsl" && !cfg!(windows) {
        return Err(t("wslRequiresWindows").into());
    }
    let location = destination.location();
    store.edit(|config| {
        let projects = data::projects_mut(config)?;
        if projects
            .iter()
            .any(|project| project["path"].as_str() == Some(&location))
        {
            return Err(t("remoteAlreadyAdded").into());
        }
        let position = projects
            .iter()
            .filter_map(|project| project["position"].as_f64())
            .fold(-1., f64::max)
            + 1.;
        let date = data::date();
        projects.push(json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "name": name,
            "path": location,
            "remote": {
                "transport": draft.transport,
                "target": destination.target,
                "path": destination.path
            },
            "position": position,
            "createdAt": date,
            "updatedAt": date,
            "isFavorite": false
        }));
        Ok(())
    })?;
    let _ = app.emit_to(crate::POPOVER, "popoverDataChanged", ());
    Ok(())
}

#[tauri::command]
pub async fn save_remote_project(window: WebviewWindow, draft: Draft) -> Result<(), String> {
    require_window(&window)?;
    let app = window.app_handle();
    let store = app.state::<Store>();
    let config = store.read()?;
    let language = local_views::locale(config.get(PREFERENCES));
    let t = |key| text(language, key);
    let name = draft.name.trim();
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(t("invalidRemoteName").into());
    }
    let destination =
        Destination::new(&draft.transport, draft.target.trim(), &draft.path).map_err(t)?;
    if draft.transport == "wsl" && !cfg!(windows) {
        return Err(t("wslRequiresWindows").into());
    }
    let location = destination.location();
    store.edit(|config| {
        let projects = data::projects_mut(config)?;
        if projects
            .iter()
            .any(|project| project["path"].as_str() == Some(&location))
        {
            return Err(t("remoteAlreadyAdded").into());
        }
        let position = projects
            .iter()
            .filter_map(|project| project["position"].as_f64())
            .fold(-1., f64::max)
            + 1.;
        let date = data::date();
        projects.push(json!({
            "id": uuid::Uuid::new_v4().to_string(),
            "name": name,
            "path": location,
            "remote": {
                "transport": draft.transport,
                "target": destination.target,
                "path": destination.path
            },
            "position": position,
            "createdAt": date,
            "updatedAt": date,
            "isFavorite": false
        }));
        Ok(())
    })?;
    let _ = app.emit_to(crate::POPOVER, "popoverDataChanged", ());
    window.destroy().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn cancel_remote_project(window: WebviewWindow) -> Result<(), String> {
    require_window(&window)?;
    window.destroy().map_err(|error| error.to_string())
}

fn require_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != WINDOW {
        return Err("Only the remote project form can use this command".into());
    }
    Ok(())
}
