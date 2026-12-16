use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tray_core::storage::Store;

use super::{Event, Result, action, button, close, decode, dialog, field, section};
use crate::{
    POPOVER,
    local_views::{PREFERENCES, locale},
    popover::{
        self, data,
        tools::{Kind, Tools},
        view::{tag_parts, text, valid_color},
    },
};

const ID: &str = "project-actions";
const TAG_ID: &str = "project-tag";

pub(crate) fn open(app: &AppHandle, id: &str) -> Result {
    let config = app.state::<Store>().read()?;
    let project = data::select_project(&config, id)?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = locale(Some(prefs));
    let t = |key| text(language, key);
    let project_action = |kind: &str| action("projectAction", json!({"type": kind, "id": id}));
    let mut nodes = Vec::new();
    if project["remote"].is_null() {
        let tools = Tools::read(&config, prefs, false);
        let mut defaults = Vec::new();
        for kind in Kind::ALL {
            if tools.list(kind).is_empty() {
                continue;
            }
            let tool_items = |command_type: &str| {
                tools.list(kind).iter().map(|tool| {
                    let mut node = button(&tool.name, action("projectAction", json!({
                        "type": command_type, "id": id, "kind": kind.value(), "command": tool.command
                    })));
                    node["selected"] = json!(command_type == "defaultTool"
                        && project[kind.preference()].as_str() == Some(&tool.command));
                    node
                }).collect::<Vec<_>>()
            };
            nodes.push(menu(t(kind.title()), tool_items("launch")));
            defaults.push(menu(t(kind.title()), tool_items("defaultTool")));
        }
        if !defaults.is_empty() {
            nodes.push(section(t("selectProjectDefaults"), defaults));
        }
    }
    let mut tags: Vec<_> = config
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|project| project["tag"].as_str())
        .filter(|tag| !tag.is_empty())
        .collect();
    tags.sort_unstable();
    tags.dedup();
    let mut tag_items = vec![button(t("tagLabel"), action("editProjectTag", json!(id)))];
    for tag in tags {
        let mut item = button(
            tag_parts(tag).0,
            action(
                "projectAction",
                json!({"type": "tag", "id": id, "tag": tag}),
            ),
        );
        item["selected"] = json!(project["tag"] == tag);
        tag_items.push(item);
    }
    if project["tag"].as_str().is_some_and(|tag| !tag.is_empty()) {
        let mut remove = project_action("tag");
        remove["payload"]["tag"] = json!("");
        tag_items.push(button(t("deleteTag"), remove));
    }
    nodes.push(menu(t("tagLabel"), tag_items));
    dialog(app, ID, t("moreActions"), nodes, None)
}

pub(super) fn dispatch(app: &AppHandle, event: &Event, scope: &str, payload: &Value) -> Result {
    let store = app.state::<Store>();
    let id = payload.as_str().unwrap_or_default();
    match scope {
        "editProjectTag" => {
            let config = store.read()?;
            let project = data::select_project(&config, id)?;
            let (name, color) = tag_parts(project["tag"].as_str().unwrap_or_default());
            let language = locale(config.get(PREFERENCES));
            let t = |key| text(language, key);
            close(app, ID)?;
            return dialog(
                app,
                TAG_ID,
                t("tagLabel"),
                vec![
                    field("name", t("tagName"), name),
                    json!({"kind": "color", "key": "color", "label": t("tagColor"),
                    "value": color.unwrap_or("#007AFF")}),
                    button(t("save"), action("saveProjectTag", json!(id))),
                ],
                None,
            );
        }
        "saveProjectTag" => {
            let name = event
                .fields
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            let color = event
                .fields
                .get("color")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if name.is_empty() || !valid_color(color) {
                return Err(text(super::locale(app), "invalidValues").into());
            }
            popover::perform(
                app,
                &store,
                popover::Action::Tag {
                    id: id.to_owned(),
                    tag: format!("{name}||{color}"),
                },
            )?;
        }
        _ => {
            if !popover::perform(app, &store, decode(payload.clone())?)? {
                return Ok(());
            }
        }
    }
    app.emit_to(POPOVER, "popoverDataChanged", ())
        .map_err(|error| error.to_string())?;
    close(app, &event.surface)
}

fn menu(label: &str, children: Vec<Value>) -> Value {
    json!({"kind": "menu", "label": label, "children": children})
}
