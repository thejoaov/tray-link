pub(crate) mod data;
pub(crate) mod tools;
pub(crate) mod view;

use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tray_core::storage::Store;
use tray_launcher as launcher;

use crate::local_views::{PREFERENCES, locale};
use crate::{POPOVER, project_removal, tray};

use tools::{Kind, Tools};

pub use view::document;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Show,
    Add,
    AddRemote,
    Group,
    Settings,
    Quit,
    Favorite {
        id: String,
        favorite: bool,
    },
    Remove {
        id: String,
    },
    Folder {
        id: String,
    },
    Recent {
        id: String,
    },
    Collapse {
        section: String,
        collapsed: bool,
    },
    Move {
        id: String,
        relative_to: String,
        before: bool,
    },
    Tag {
        id: String,
        tag: String,
    },
    DefaultTool {
        id: String,
        kind: Kind,
        command: String,
    },
    Launch {
        id: String,
        kind: Kind,
        command: Option<String>,
    },
    CacheTools {
        catalog: Value,
    },
    CacheRelease {
        release: Option<Value>,
    },
}

#[tauri::command]
pub async fn popover_view(
    webview: WebviewWindow,
    store: State<'_, Store>,
    state: view::Navigation,
) -> Result<view::Fragment, String> {
    require_popover(&webview)?;
    view::render(&store.read()?, state)
}

#[tauri::command]
pub fn resize_popover(webview: WebviewWindow, height: f64) -> Result<(), String> {
    require_popover(&webview)?;
    if !(height > 0.0 && height <= 4096.0) {
        return Err("Invalid popover height".into());
    }
    #[cfg(target_os = "macos")]
    return crate::macos_popover::resize(webview.app_handle(), 380.0, height);
    #[cfg(not(target_os = "macos"))]
    webview
        .set_size(tauri::LogicalSize::new(380.0, height))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn popover_action(
    webview: WebviewWindow,
    store: State<'_, Store>,
    action: Action,
) -> Result<bool, String> {
    require_popover(&webview)?;
    let app = webview.app_handle();
    match action {
        Action::Show => {
            if !std::env::args_os().any(|arg| arg == "--autostart") {
                tray::show_popover(app, None);
            }
            Ok(())
        }
        Action::Add => {
            let Some(paths) = app.dialog().file().blocking_pick_folders() else {
                return Ok(false);
            };
            let paths = paths
                .into_iter()
                .filter_map(|path| path.into_path().ok())
                .collect();
            data::add_folders(&store, paths)
        }
        Action::AddRemote => crate::remote_projects::open(app),
        Action::Group => {
            data::cycle_group(&store)?;
            if let Err(error) = app.emit("preferencesChanged", ()) {
                eprintln!("{error}");
            }
            Ok(())
        }
        Action::Settings => crate::settings::open(app, 400.0, 500.0),
        Action::Quit => {
            app.exit(0);
            Ok(())
        }
        Action::Favorite { id, favorite } => data::set_favorite(&store, &id, favorite),
        Action::Remove { id } => project_removal::request(app, &id),
        Action::Folder { id } => {
            let config = store.read()?;
            let project = data::select_project(&config, &id)?;
            let path = project_path(project)?;
            open::that_detached(path).map_err(|error| error.to_string())
        }
        Action::Recent { id } => return launch(&webview, &store, &id, None),
        Action::Launch { id, kind, command } => {
            return launch(&webview, &store, &id, Some((kind, command)));
        }
        Action::Collapse { section, collapsed } => data::set_collapsed(&store, &section, collapsed),
        Action::Move {
            id,
            relative_to,
            before,
        } => data::reorder(&store, &id, &relative_to, before),
        Action::Tag { id, tag } => data::edit_project(&store, &id, |project| {
            if tag.trim().is_empty() {
                if let Some(project) = project.as_object_mut() {
                    project.remove("tag");
                }
            } else {
                project["tag"] = json!(tag.trim());
            }
            Ok(())
        }),
        Action::DefaultTool { id, kind, command } => {
            let config = store.read()?;
            let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
            if Tools::read(&config, prefs, false)
                .option(kind, &command)
                .is_none()
            {
                return Err(view::text(locale(Some(prefs)), kind.error()).into());
            }
            data::edit_project(&store, &id, |project| {
                project[kind.preference()] = json!(command);
                Ok(())
            })
        }
        Action::CacheTools { catalog } => {
            if !tools::valid_catalog(&catalog) {
                return Ok(true);
            }
            store.update(|config| {
                config.insert(tools::CATALOG_KEY.into(), catalog);
            })
        }
        Action::CacheRelease { release } => {
            #[cfg(target_os = "macos")]
            {
                crate::settings::updates::cache_legacy_release(app, &store, release.as_ref())
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = release;
                Ok(())
            }
        }
    }
    .map(|()| true)
}

#[cfg(target_os = "macos")]
pub(crate) fn cache_release(
    store: &Store,
    release: Option<&Value>,
    current_version: &str,
) -> Result<(), String> {
    let latest = release.and_then(|release| {
        let has_asset = release["assets"].as_array()?.iter().any(|asset| {
            asset["name"].as_str().is_some_and(|name| {
                let name = name.to_ascii_lowercase();
                name.contains("darwin")
                    && name.ends_with(".zip")
                    && !name
                        .replace(['-', '_', '.', ' '], "")
                        .contains("traylinkmacosuniversal")
            })
        });
        if !has_asset {
            return None;
        }
        let version = release["tag_name"]
            .as_str()
            .filter(|value| !value.is_empty())
            .or_else(|| release["name"].as_str())
            .unwrap_or(current_version);
        let lower = version.to_ascii_lowercase();
        let version = if lower.starts_with("tray-link-v") {
            &version[11..]
        } else if lower.starts_with('v') {
            &version[1..]
        } else {
            version
        };
        Some((version.trim(), release["html_url"].as_str()))
    });
    store.edit(|config| {
        let current = config
            .entry("app-updater-state")
            .or_insert_with(|| json!({}));
        if !current.is_object() {
            *current = json!({});
        }
        current["lastCheckedAt"] = json!(data::date());
        if let Some((version, release_page)) = latest {
            current["latestVersion"] = json!(version);
            current["releasePageUrl"] = json!(release_page);
        }
        Ok(())
    })
}

fn require_popover(webview: &WebviewWindow) -> Result<(), String> {
    if webview.label() == POPOVER {
        Ok(())
    } else {
        Err("Only the popover can use this command".into())
    }
}

fn project_path(project: &Value) -> Result<&Path, String> {
    if !project["remote"].is_null() {
        return Err("Project is remote".into());
    }
    project["path"]
        .as_str()
        .map(Path::new)
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or_else(|| "Project folder is unavailable".into())
}

fn launch(
    webview: &WebviewWindow,
    store: &Store,
    id: &str,
    choice: Option<(Kind, Option<String>)>,
) -> Result<bool, String> {
    let config = store.read()?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = locale(Some(prefs));
    let project = data::select_project(&config, id)?;
    if !project["remote"].is_null() {
        let t = |key| crate::local_views::text(language, key);
        let destination = crate::remote_projects::destination(project).map_err(t)?;
        let kind =
            choice
                .map(|(kind, _)| kind)
                .unwrap_or_else(|| match project["lastOpenedTool"]["type"].as_str() {
                    Some("editor") => Kind::Editor,
                    _ => Kind::Terminal,
                });
        let (opened, command) = match kind {
            Kind::Editor => (destination.open_editor(), "code"),
            Kind::Terminal => {
                let tools = Tools::read(&config, prefs, false);
                let terminal = tools
                    .selected(prefs, project, Kind::Terminal)
                    .unwrap_or_default();
                (
                    destination.open_terminal(terminal),
                    match destination.transport {
                        tray_launcher::remote::Transport::Ssh => "ssh",
                        tray_launcher::remote::Transport::Wsl => "wsl",
                    },
                )
            }
            Kind::AiTool => return Ok(false),
        };
        opened.map_err(t)?;
        let path = project["path"]
            .as_str()
            .ok_or_else(|| t("invalidRemotePath"))?;
        return data::record_launch(store, id, Path::new(path), kind.value(), command)
            .map(|()| true);
    }
    let tools = Tools::read(&config, prefs, false);
    let (kind, command) = match &choice {
        Some((kind, command)) => {
            let command = match command {
                Some(command) => tools
                    .option(*kind, command)
                    .map(|option| option.command.as_str()),
                None => tools.selected(prefs, project, *kind),
            };
            (*kind, command)
        }
        None => {
            let recent = &project["lastOpenedTool"];
            let kind = Kind::from_saved(recent["type"].as_str().unwrap_or_default());
            (
                kind,
                recent["command"]
                    .as_str()
                    .or_else(|| tools.selected(prefs, project, kind)),
            )
        }
    };
    let terminal = tools
        .selected(prefs, project, Kind::Terminal)
        .unwrap_or_default();
    if let (Ok(path), Some(command)) = (project_path(project), command) {
        let flags = tray_core::tools::custom_flags(&prefs[kind.custom_key()], command);
        let opened = match kind {
            Kind::Editor => launcher::open_project(path, command, flags, true),
            Kind::Terminal => launcher::open_project(path, command, flags, false),
            Kind::AiTool => launcher::open_terminal_with_command(path, terminal, command, flags),
        };
        if opened {
            return data::record_launch(store, id, path, kind.value(), command).map(|()| true);
        }
    }
    webview
        .app_handle()
        .dialog()
        .message(view::text(language, "invalidValues"))
        .title(view::text(language, kind.error()))
        .buttons(MessageDialogButtons::Ok)
        .show(|_| {});
    Ok(false)
}
