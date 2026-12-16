pub(crate) mod forms;
#[cfg(target_os = "macos")]
mod macos;
mod preferences;
mod project_actions;
pub(crate) use project_actions::open as project_actions;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use std::sync::Mutex;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Listener, Manager};
use tray_core::storage::Store;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

#[derive(Default)]
pub(crate) struct State {
    backup: Mutex<forms::BackupDraft>,
    favorites: Mutex<forms::FavoritesDraft>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    surface: String,
    action: Value,
    #[serde(default)]
    fields: Map<String, Value>,
}

type Result<T = ()> = std::result::Result<T, String>;

pub(crate) fn install(app: &AppHandle) -> Result {
    platform::install(app)?;
    for event in [
        "appUpdateChanged",
        "preferencesChanged",
        "popoverDataChanged",
        "projectRemoved",
    ] {
        let handle = app.clone();
        app.listen(event, move |_| {
            let handle = handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(error) = refresh(&handle) {
                    eprintln!("Could not update desktop views: {error}");
                }
            });
        });
    }
    Ok(())
}

pub(crate) fn open_settings(app: &AppHandle) -> Result {
    hide_main_popover(app);
    let surface = preferences::screen(app)?;
    platform::send(app, json!({"kind": "show", "surface": surface}))
}

#[cfg(windows)]
pub(crate) fn show_context(app: &AppHandle, anchor: Option<Value>) -> Result {
    let language = locale(app);
    let t = |key| crate::settings::view::text(language, key);
    let update = crate::settings::updates::snapshot(app);
    let mut nodes = vec![button(
        t("settingsMenu"),
        action("settingsWindow", Value::Null),
    )];
    if update.ready_version.is_some() {
        let mut restart = button(
            t("restartToUpdate"),
            action("settings", json!({"type": "restartToUpdate"})),
        );
        restart["disabled"] = json!(!update.can_restart());
        nodes.push(restart);
    }
    nodes.push(button(t("quit"), action("quitApplication", Value::Null)));
    hide_main_popover(app);
    platform::send(
        app,
        json!({"kind": "show", "anchor": anchor, "surface": {
            "id": "tray-menu", "title": "Tray Link", "nodes": nodes
        }}),
    )
}

pub(crate) fn locale(app: &AppHandle) -> &'static str {
    let config = app.state::<Store>().read().ok();
    crate::local_views::locale(
        config
            .as_ref()
            .and_then(|data| data.get(crate::local_views::PREFERENCES)),
    )
}

fn refresh(app: &AppHandle) -> Result {
    let surface = preferences::screen(app)?;
    platform::send(app, json!({"kind": "update", "surface": surface}))
}

fn hide_main_popover(app: &AppHandle) {
    #[cfg(windows)]
    crate::tray::hide_popover(app);
    #[cfg(target_os = "macos")]
    crate::macos_popover::hide(app);
}

fn receive(app: AppHandle, message: String) {
    let Ok(event) = serde_json::from_str::<Event>(&message) else {
        return;
    };
    if let Err(error) = dispatch(&app, &event) {
        let _ = platform::send(
            &app,
            json!({"kind": "message", "id": event.surface, "message": error, "error": true}),
        );
    }
}

fn dispatch(app: &AppHandle, event: &Event) -> Result {
    let scope = event.action["scope"].as_str().unwrap_or_default();
    let payload = &event.action["payload"];
    let store = app.state::<Store>();
    match scope {
        "settingsWindow" => return open_settings(app),
        "quitApplication" => app.exit(0),
        "settings" => crate::settings::perform(app, &store, decode(payload.clone())?, None)?,
        "projectAction" | "editProjectTag" | "saveProjectTag" => {
            return project_actions::dispatch(app, event, scope, payload);
        }
        _ => return forms::dispatch(app, event, scope, payload),
    }
    refresh(app)
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

fn action(scope: &str, payload: Value) -> Value {
    json!({"scope": scope, "payload": payload})
}

fn button(label: impl AsRef<str>, event: Value) -> Value {
    json!({"kind": "button", "label": label.as_ref(), "action": event})
}

fn text(label: impl AsRef<str>) -> Value {
    json!({"kind": "text", "label": label.as_ref()})
}

fn section(title: &str, children: Vec<Value>) -> Value {
    json!({"kind": "section", "label": title, "children": children})
}

fn row(children: Vec<Value>) -> Value {
    json!({"kind": "row", "children": children})
}

fn field(key: &str, label: &str, value: impl AsRef<str>) -> Value {
    json!({"kind": "field", "key": key, "label": label, "value": value.as_ref()})
}

fn choice(value: &str, label: &str) -> Value {
    json!({"value": value, "label": label})
}

fn picker(key: &str, label: &str, value: &str, options: Vec<Value>) -> Value {
    json!({"kind": "picker", "key": key, "label": label, "value": value, "options": options})
}

fn toggle(key: &str, label: &str, enabled: bool) -> Value {
    json!({"kind": "toggle", "key": key, "label": label, "checked": enabled})
}

fn dialog(
    app: &AppHandle,
    id: &str,
    title: &str,
    mut nodes: Vec<Value>,
    close: Option<Value>,
) -> Result {
    hide_main_popover(app);
    nodes.push(button(
        crate::local_views::text(locale(app), "cancel"),
        close
            .clone()
            .unwrap_or_else(|| action("dismiss", Value::Null)),
    ));
    platform::send(
        app,
        json!({"kind": "show", "surface": {
            "id": id, "title": title, "nodes": nodes, "close": close
        }}),
    )
}

fn settings_editor(
    app: &AppHandle,
    id: &str,
    title: &str,
    nodes: Vec<Value>,
    primary: Option<Value>,
    close: Option<Value>,
) -> Result {
    let close = close.unwrap_or_else(|| action("dismiss", Value::Null));
    let cancel = button(
        crate::local_views::text(locale(app), "cancel"),
        close.clone(),
    );
    platform::send(
        app,
        json!({"kind": "settingsEditor", "id": "settings", "surface": {
            "id": id, "title": title, "nodes": nodes, "primary": primary, "cancel": cancel, "close": close
        }}),
    )
}

fn close(app: &AppHandle, id: &str) -> Result {
    platform::send(app, json!({"kind": "close", "id": id}))
}
