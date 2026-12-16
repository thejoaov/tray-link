pub(crate) mod cli;
pub(crate) mod data;
pub(crate) mod legacy;
pub(crate) mod updates;
pub(crate) mod view;

#[cfg(not(target_os = "linux"))]
pub(crate) use view::text;

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, WebviewWindow};
#[cfg(target_os = "linux")]
use tauri::{Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tray_core::storage::Store;

use crate::{
    POPOVER, local_views,
    popover::tools::{Kind, Tools},
};

#[cfg(target_os = "linux")]
const LABEL: &str = "settings";

pub fn open(app: &AppHandle, width: f64, height: f64) -> Result<(), String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        let _ = (width, height);
        crate::system_ui::open_settings(app)
    }
    #[cfg(target_os = "linux")]
    {
        let config = app.state::<Store>().read()?;
        let language = local_views::locale(config.get(local_views::PREFERENCES));
        let title = view::text(language, "settings");
        let window = local_views::open(
            app,
            LABEL,
            title,
            (width.max(760.0), height.max(570.0)),
            Some((420.0, 320.0)),
            local_views::document(
                language,
                title,
                "./settings.css",
                "./settings.js",
                view::shell(),
            ),
        )?;
        window.set_focus().map_err(|error| error.to_string())
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Locale {
        locale: String,
    },
    Grouping {
        mode: String,
    },
    Toggle {
        key: data::Toggle,
        value: bool,
    },
    Startup {
        enabled: bool,
    },
    DefaultTool {
        kind: Kind,
        command: String,
    },
    AddTool {
        kind: Kind,
        command: Option<String>,
    },
    OpenConfig,
    RestoreLibrary,
    OpenLink {
        target: view::Link,
    },
    CheckUpdates {
        release: Option<Value>,
    },
    RestartToUpdate,
    InstallCli,
    UninstallCli,
    Migrate,
    ReloadTools {
        catalog: Option<Value>,
    },
    SaveFavorites {
        order: Vec<String>,
        #[serde(default)]
        removed: Vec<String>,
    },
    SaveTag {
        old: String,
        name: String,
        color: String,
    },
    RemoveTag {
        tag: String,
    },
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn settings_view(
    window: WebviewWindow,
    store: State<'_, Store>,
) -> Result<view::Fragment, String> {
    require_settings(&window)?;
    let config = store.read()?;
    let app = window.app_handle();
    let source = legacy::read(app);
    let rendered = view::render(
        &config,
        legacy::count(source.as_ref()),
        cli::status(app, &config),
        &app.package_info().version.to_string(),
        updates::configured(app),
        &updates::snapshot(app),
    )?;
    window
        .set_title(rendered.title)
        .map_err(|error| error.to_string())?;
    Ok(rendered)
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn settings_action(
    window: WebviewWindow,
    store: State<'_, Store>,
    action: Action,
) -> Result<(), String> {
    require_settings(&window)?;
    let app = window.app_handle();
    perform(app, &store, action, Some(&window))
}

pub(crate) fn perform(
    app: &AppHandle,
    store: &Store,
    action: Action,
    window: Option<&WebviewWindow>,
) -> Result<(), String> {
    match action {
        Action::Locale { locale } => {
            if !matches!(locale.as_str(), "en" | "pt" | "es") {
                return Err("Unknown language".into());
            }
            data::set_preference(&store, "locale", json!(locale))?;
        }
        Action::Grouping { mode } => {
            if !matches!(
                mode.as_str(),
                "none" | "tag" | "parentFolder" | "alphabetical"
            ) {
                return Err("Unknown grouping".into());
            }
            data::set_preference(&store, "groupingMode", json!(mode))?;
        }
        Action::Toggle { key, value } => data::set_preference(&store, key.key(), json!(value))?,
        Action::Startup { enabled } => {
            let previous = app
                .autolaunch()
                .is_enabled()
                .map_err(|error| error.to_string())?;
            set_startup(app, enabled)?;
            if let Err(error) = data::set_preference(&store, "launchOnLogin", json!(enabled)) {
                if let Err(rollback) = set_startup(app, previous) {
                    return Err(format!(
                        "{error}. Restoring startup registration failed: {rollback}"
                    ));
                }
                return Err(error);
            }
        }
        Action::DefaultTool { kind, command } => {
            let command = if command.is_empty() {
                Value::Null
            } else {
                let config = store.read()?;
                let prefs = config.get(local_views::PREFERENCES).unwrap_or(&Value::Null);
                if Tools::read(&config, prefs, false)
                    .option(kind, &command)
                    .is_none()
                {
                    return Err("The selected tool is no longer available".into());
                }
                json!(command)
            };
            data::set_preference(&store, kind.preference(), command)?;
        }
        Action::AddTool { kind, command } => {
            use crate::tool_forms::ToolKind;
            let kind = match kind {
                Kind::Editor => ToolKind::Editor,
                Kind::Terminal => ToolKind::Terminal,
                Kind::AiTool => ToolKind::Ai,
            };
            return crate::tool_forms::open(app, kind, command.as_deref());
        }
        Action::RestoreLibrary => return crate::backup::open(app, &store),
        Action::OpenConfig => {
            let config = store.read()?;
            let prefs = config.get(local_views::PREFERENCES).unwrap_or(&Value::Null);
            let language = local_views::locale(Some(prefs));
            if !store.path().exists() {
                store.update(|_| ())?;
            }
            if prefs[Kind::Editor.preference()]
                .as_str()
                .is_some_and(|editor| {
                    let flags = tray_core::tools::custom_flags(&prefs["customEditors"], editor);
                    tray_launcher::open_editor_file(store.path(), editor, flags)
                })
                || open::that_detached(store.path()).is_ok()
            {
                return Ok(());
            }
            return Err(view::text(language, "openConfigFileFailed").into());
        }
        Action::OpenLink { target } => {
            return open::that_detached(target.url(&store.read()?, updates::configured(app)))
                .map_err(|error| error.to_string());
        }
        Action::CheckUpdates { release } => {
            #[cfg(target_os = "macos")]
            if updates::configured(app) {
                updates::request_check(app);
            } else {
                updates::check_legacy(app, &store, release.as_ref())?;
            }
            #[cfg(not(target_os = "macos"))]
            let _ = release;
            #[cfg(windows)]
            if updates::configured(app) {
                updates::request_check(app);
            }
        }
        Action::RestartToUpdate => {
            #[cfg(any(target_os = "macos", windows))]
            return updates::restart(app).map_err(|error| {
                eprintln!("Could not restart for update: {error}");
                let config = store.read().ok();
                let language = local_views::locale(
                    config
                        .as_ref()
                        .and_then(|data| data.get(local_views::PREFERENCES)),
                );
                view::text(language, "updateRestartUnavailable").into()
            });
            #[cfg(not(any(target_os = "macos", windows)))]
            return Err("In-app updates are unavailable in this build".into());
        }
        Action::InstallCli => cli::install(app, &store)?,
        Action::UninstallCli => cli::uninstall(app, &store)?,
        Action::Migrate => {
            if let Some(source) = legacy::read(app) {
                legacy::import(&store, &source)?;
                changed_projects(app)?;
            }
        }
        Action::ReloadTools { catalog } => {
            crate::popover::tools::reload(&store, catalog)?;
        }
        Action::SaveFavorites { order, removed } => {
            data::save_favorites(&store, &order, &removed)?;
            return changed_projects(app);
        }
        Action::SaveTag { old, name, color } => {
            data::change_tag(&store, &old, Some((&name, &color)))?;
            return changed_projects(app);
        }
        Action::RemoveTag { tag } => {
            let Some(window) = window else {
                data::change_tag(store, &tag, None)?;
                return changed_projects(app);
            };
            let config = store.read()?;
            let language = local_views::locale(config.get(local_views::PREFERENCES));
            if app
                .dialog()
                .message(view::text(language, "deleteTagConfirmation"))
                .title(view::text(language, "deleteTag"))
                .parent(window)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    view::text(language, "remove").into(),
                    view::text(language, "cancel").into(),
                ))
                .blocking_show()
            {
                data::change_tag(&store, &tag, None)?;
                return changed_projects(app);
            }
            return Ok(());
        }
    }
    preferences_changed(app)
}

pub(crate) fn preferences_changed(app: &AppHandle) -> Result<(), String> {
    #[cfg(any(target_os = "macos", windows))]
    updates::sync_preferences(app);
    app.emit("preferencesChanged", ())
        .map_err(|error| error.to_string())
}

fn changed_projects(app: &AppHandle) -> Result<(), String> {
    app.emit_to(POPOVER, "popoverDataChanged", ())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
fn require_settings(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != LABEL {
        return Err("This command is available from Settings".into());
    }
    Ok(())
}

pub fn set_startup(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let startup = app.autolaunch();
    if startup.is_enabled().map_err(|error| error.to_string())? == enabled {
        return Ok(());
    }
    if enabled {
        startup.enable()
    } else {
        startup.disable()
    }
    .map_err(|error| error.to_string())
}
