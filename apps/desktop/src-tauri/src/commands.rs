use std::path::Path;

use serde_json::{Value, json};
#[cfg(not(target_os = "macos"))]
use tauri::LogicalSize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tray_core::project_list::{self, ListInput, ListView};
use tray_core::storage::{Store, read_preview_legacy_config};
use tray_launcher as launcher;

use crate::{POPOVER, open_window, tray, window_label};

#[tauri::command]
pub async fn project_list_view(
    webview: WebviewWindow,
    input: ListInput,
) -> Result<ListView, String> {
    if webview.label() != POPOVER {
        return Err("The project list is available from the popover".into());
    }
    project_list::project_list_view(&input)
}

#[tauri::command]
pub async fn invoke_desktop(
    app: AppHandle,
    webview: WebviewWindow,
    module: String,
    method: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    let text = |index: usize| {
        args.get(index)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Missing text argument {}", index + 1))
    };

    match (module.as_str(), method.as_str()) {
        ("Storage", _) => {
            let result = storage_method(&app.state::<Store>(), &method, &args)?;
            if matches!(method.as_str(), "setItem" | "removeItem")
                && matches!(
                    args.first().and_then(Value::as_str),
                    Some("projects" | "user-preferences" | "collapsed-sections")
                )
            {
                let _ = app.emit_to(POPOVER, "popoverDataChanged", ());
            }
            Ok(result)
        }
        ("MenuBar", "openPopover") => {
            if !std::env::args_os().any(|arg| arg == "--autostart") {
                tray::show_popover(&app, None);
            }
            Ok(Value::Null)
        }
        ("MenuBar", "closePopover") => {
            tray::hide_popover(&app);
            Ok(Value::Null)
        }
        ("MenuBar", "requestProjectRemoval") if webview.label() == POPOVER => {
            crate::project_removal::request(&app, text(0)?)?;
            Ok(Value::Null)
        }
        ("MenuBar", "exitApp") => {
            app.exit(0);
            Ok(Value::Null)
        }
        ("MenuBar", "setLoginItemEnabled") => {
            let enabled = args
                .first()
                .and_then(Value::as_bool)
                .ok_or("Expected startup preference")?;
            crate::settings::set_startup(&app, enabled)?;
            Ok(Value::Null)
        }
        ("MenuBar", "showMultiOptionAlert") => {
            let confirmed = app
                .dialog()
                .message(text(1)?)
                .title(text(0)?)
                .buttons(MessageDialogButtons::OkCancel)
                .blocking_show();
            Ok(json!(u8::from(confirmed)))
        }
        ("Alert", "alert") => {
            let detail = args.get(1).and_then(Value::as_str).unwrap_or_default();
            app.dialog().message(detail).title(text(0)?).show(|_| {});
            Ok(Value::Null)
        }
        ("AutoResizerRootViewManager", "setPopoverSize") if webview.label() == POPOVER => {
            let [width, height] = args.as_slice() else {
                return Err("Expected width and height".into());
            };
            let width = width
                .as_f64()
                .filter(|value| *value > 0.0 && *value <= 4096.0)
                .ok_or("Invalid popover width")?;
            let height = height
                .as_f64()
                .filter(|value| *value > 0.0 && *value <= 4096.0)
                .ok_or("Invalid popover height")?;
            #[cfg(target_os = "macos")]
            crate::macos_popover::resize(&app, width, height)?;
            #[cfg(not(target_os = "macos"))]
            webview
                .set_size(LogicalSize::new(width, height))
                .map_err(|error| error.to_string())?;
            Ok(Value::Null)
        }
        ("WindowManager", "openWindow") => {
            let name = text(0)?;
            let opts = args.get(1).unwrap_or(&Value::Null);
            let title = opts["title"].as_str().unwrap_or(name);
            let width = opts["windowStyle"]["width"].as_f64().unwrap_or(300.0);
            let height = opts["windowStyle"]["height"].as_f64().unwrap_or(400.0);
            open_window(&app, name, title, width, height)?;
            Ok(Value::Null)
        }
        ("WindowManager", "closeWindow") => {
            if let Some(window) = app.get_webview_window(window_label(text(0)?)?) {
                window.close().map_err(|error| error.to_string())?;
            }
            Ok(Value::Null)
        }
        ("FilePicker", _) => pick_file(&app, &method, &args),
        ("Linking", "getInitialURL") => Ok(json!(crate::links::initial(&app))),
        ("Linking", "openURL") => {
            let url = tauri::Url::parse(text(0)?).map_err(|error| error.to_string())?;
            if !matches!(url.scheme(), "https" | "http") {
                return Err("Expected an HTTP or HTTPS URL".into());
            }
            open::that_detached(url.as_str()).map_err(|error| error.to_string())?;
            Ok(Value::Null)
        }
        ("ShellUtils", "fileExists") => Ok(json!(Path::new(text(0)?).exists())),
        ("ShellUtils", "openInFinder" | "openPathWithSystem") => {
            let path = Path::new(text(0)?);
            Ok(json!(
                path.is_absolute() && path.exists() && open::that_detached(path).is_ok()
            ))
        }
        ("ShellUtils", "openInEditor") => {
            let path = Path::new(text(0)?);
            let editor = text(1)?;
            Ok(json!(if path.is_dir() {
                launcher::open_project(path, editor, true)
            } else {
                launcher::open_editor_file(path, editor)
            }))
        }
        ("ShellUtils", "openInTerminal") => Ok(json!(launcher::open_project(
            Path::new(text(0)?),
            text(1)?,
            false
        ))),
        ("ShellUtils", "openInTerminalWithCommand") => Ok(json!(
            launcher::open_terminal_with_command(Path::new(text(0)?), text(1)?, text(2)?,)
        )),
        ("ShellUtils", "which") => Ok(json!(launcher::find_binary(text(0)?))),
        ("ShellUtils", "isCliInstalled") => {
            let config = app.state::<Store>().read()?;
            Ok(json!(crate::settings::cli::status(&app, &config).installed))
        }
        ("ShellUtils", "installCli" | "uninstallCli") if webview.label() == "settings" => {
            let store = app.state::<Store>();
            let result = if method == "installCli" {
                crate::settings::cli::install(&app, &store)
            } else {
                crate::settings::cli::uninstall(&app, &store)
            };
            Ok(match result {
                Ok(()) => json!({ "success": true }),
                Err(error) => json!({ "success": false, "error": error }),
            })
        }
        ("ShellUtils", "loadLegacyTrayLinkData") => Ok(json!(read_preview_legacy_config())),
        ("ShellUtils", "getFileIconDataUrl") => {
            Ok(json!(crate::icons::data_url(Path::new(text(0)?))))
        }
        _ => Err(format!(
            "Unavailable in the Rust preview: {module}.{method}"
        )),
    }
}

fn storage_method(store: &Store, method: &str, args: &[Value]) -> Result<Value, String> {
    let text = |index: usize| {
        args.get(index)
            .and_then(Value::as_str)
            .ok_or("Expected text")
    };

    match method {
        "getItem" => {
            let data = store.read()?;
            Ok(match data.get(text(0)?) {
                None | Some(Value::Null) => Value::Null,
                Some(Value::String(text)) => json!(text),
                Some(value) => json!(value.to_string()),
            })
        }
        "setItem" => {
            let key = text(0)?.to_owned();
            let value = text(1)?;
            let value = serde_json::from_str(value).unwrap_or_else(|_| json!(value));
            store.update(|data| {
                data.insert(key, value);
            })?;
            Ok(json!(true))
        }
        "removeItem" => {
            let key = text(0)?;
            store.update(|data| {
                data.shift_remove(key);
            })?;
            Ok(json!(true))
        }
        "appendErrorLog" => {
            let entry: Value = serde_json::from_str(text(0)?).map_err(|error| error.to_string())?;
            store.update(|data| {
                let list = data.entry("error-log").or_insert(Value::Null);
                if let Value::Array(entries) = list {
                    entries.push(entry);
                } else {
                    *list = Value::Array(vec![entry]);
                }
            })?;
            Ok(json!(true))
        }
        "clear" => {
            store.update(|data| data.clear())?;
            Ok(json!(true))
        }
        "getAllKeys" => Ok(json!(store.read()?.keys().collect::<Vec<_>>())),
        "getErrorLogPath" => Ok(json!(store.path().with_file_name("error-log.json"))),
        "getConfigPath" => Ok(json!(store.path())),
        _ => Err(format!("Unknown storage operation: {method}")),
    }
}

fn pick_file(app: &AppHandle, method: &str, args: &[Value]) -> Result<Value, String> {
    let path = match method {
        "pickFolder" => app.dialog().file().blocking_pick_folder(),
        "pickFolders" => {
            let folders = app
                .dialog()
                .file()
                .blocking_pick_folders()
                .ok_or("NSModalResponseCancel")?;
            return Ok(json!(
                folders
                    .into_iter()
                    .map(|folder| folder.to_string())
                    .collect::<Vec<_>>()
            ));
        }
        "pickFileWithFilenameExtension" => {
            let extensions = args
                .first()
                .and_then(Value::as_array)
                .ok_or("Expected file extensions")?;
            let extensions: Vec<_> = extensions.iter().filter_map(Value::as_str).collect();
            app.dialog()
                .file()
                .add_filter("Apps", &extensions)
                .blocking_pick_file()
        }
        _ => return Err(format!("Unknown file picker operation: {method}")),
    };
    Ok(json!(path.ok_or("NSModalResponseCancel")?.to_string()))
}
