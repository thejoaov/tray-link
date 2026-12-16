use std::collections::HashMap;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tray_core::storage::Store;

use crate::{
    backup, popover, settings,
    tool_forms::{self, ToolKind},
};

use super::{
    Event, Result, State, action, button, choice, close, decode, dialog, field, locale, picker,
    platform, refresh, row, section, text, toggle,
};

pub(super) fn dispatch(app: &AppHandle, event: &Event, scope: &str, payload: &Value) -> Result {
    let store = app.state::<Store>();
    let t = |key| settings::view::text(locale(app), key);
    let value = |key| event.fields.get(key).cloned().unwrap_or_default();
    let string = |key| {
        event
            .fields
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let settings = |value| settings::perform(app, &store, decode(value)?, None);
    match scope {
        "dismiss" => return close(app, &event.surface),
        "preference" => {
            let key = match s(payload, "type") {
                "locale" => "locale",
                "grouping" => "mode",
                "toggle" => "value",
                "startup" => "enabled",
                "defaultTool" => "command",
                _ => return Err("Unknown preference".into()),
            };
            let mut command = payload.clone();
            command[key] = value(s(payload, "field"));
            settings(command)?;
        }
        "remoteSave" => {
            crate::remote_projects::native_save(app, decode(json!(event.fields))?)?;
            close(app, &event.surface)?;
        }
        "removeProject" => {
            crate::project_removal::native_confirm(
                app,
                value("deleteFiles").as_bool() == Some(true),
            )?;
            close(app, &event.surface)?;
        }
        "cancelRemoval" => {
            crate::project_removal::native_cancel(app);
            return close(app, &event.surface);
        }
        "editTag" => return edit_tag(app, payload.as_str().unwrap_or_default()),
        "saveTag" => {
            settings(
                json!({"type": "saveTag", "old": payload, "name": string("name"), "color": string("color")}),
            )?;
            close(app, &event.surface)?;
        }
        "confirmTag" => {
            return dialog(
                app,
                "delete-tag",
                t("deleteTag"),
                vec![
                    text(t("deleteTagConfirmation")),
                    button(t("remove"), action("removeTag", payload.clone())),
                ],
                None,
            );
        }
        "removeTag" => {
            settings(json!({"type": "removeTag", "tag": payload}))?;
            close(app, &event.surface)?;
        }
        "chooseIcon" => {
            if let Some(path) = tool_forms::native_pick_icon(app) {
                return platform::send(
                    app,
                    json!({"kind": "field", "id": event.surface, "key": "iconSource", "value": path}),
                );
            }
            return Ok(());
        }
        "saveTool" => {
            let draft = tool_forms::ToolDraft::new(
                string("name"),
                string("binary"),
                string("command"),
                string("iconSource"),
                string("flags"),
                payload["command"].as_str().map(str::to_owned),
            );
            tool_forms::native_save(app, tool_kind(s(payload, "kind"))?, draft)?;
            close(app, &event.surface)?;
        }
        "backupExport" => {
            if let Some(message) = backup::native_export(app)? {
                return platform::send(
                    app,
                    json!({"kind": "message", "id": event.surface, "message": message}),
                );
            }
            return Ok(());
        }
        "backupPreview" => {
            if let Some(preview) = backup::native_preview(app)? {
                let state = app.state::<State>();
                *state.backup.lock().map_err(|e| e.to_string())? = BackupDraft {
                    preview: Some(preview),
                    ..BackupDraft::default()
                };
                return backup_sheet(app);
            }
            return Ok(());
        }
        "backupMap" | "backupSkip" => {
            let id = payload.as_str().unwrap_or_default();
            let path = if scope == "backupMap" {
                let Some(chosen) = backup::native_choose_folder(app)? else {
                    return Ok(());
                };
                if chosen.duplicate {
                    return Err(t("backupDuplicate").into());
                }
                Some(chosen.path)
            } else {
                None
            };
            let state = app.state::<State>();
            let mut draft = state.backup.lock().map_err(|e| e.to_string())?;
            draft.preferences = value("preferences").as_bool().unwrap_or_default();
            draft.custom_tools = value("customTools").as_bool().unwrap_or_default();
            draft.mappings.insert(id.into(), path);
            drop(draft);
            return backup_sheet(app);
        }
        "backupRestore" => {
            let state = app.state::<State>();
            let draft = state.backup.lock().map_err(|e| e.to_string())?;
            let preview = draft.preview.as_ref().ok_or_else(|| t("invalidBackup"))?;
            let mappings = preview
                .projects
                .iter()
                .filter_map(|project| {
                    if let Some(path) = draft.mappings.get(&project.id) {
                        Some(json!({"id": project.id, "path": path, "skip": path.is_none()}))
                    } else if !project.available && !project.duplicate {
                        Some(json!({"id": project.id, "skip": true}))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let result = backup::native_restore(
                app,
                preview.token.clone(),
                decode(json!(mappings))?,
                value("preferences").as_bool() == Some(true),
                value("customTools").as_bool() == Some(true),
            )?;
            drop(draft);
            close(app, &event.surface)?;
            platform::send(
                app,
                json!({"kind": "message", "id": "settings", "message":
                    t("backupSummary").replace("{added}", &result.added.to_string())
                        .replace("{duplicates}", &result.duplicates.to_string()).replace("{skipped}", &result.skipped.to_string())
                }),
            )?;
        }
        "backupCancel" => {
            backup::native_cancel(app);
            *app.state::<State>()
                .backup
                .lock()
                .map_err(|e| e.to_string())? = BackupDraft::default();
            return close(app, &event.surface);
        }
        "editFavorites" => {
            let config = store.read()?;
            let favorites = settings::data::favorites(settings::data::projects(&config));
            let state = app.state::<State>();
            let mut draft = state.favorites.lock().map_err(|e| e.to_string())?;
            *draft = FavoritesDraft {
                order: favorites.into_iter().map(|p| s(p, "id").into()).collect(),
                removed: vec![],
            };
            drop(draft);
            return favorites_sheet(app);
        }
        "favoriteMove" | "favoriteRemove" => {
            let state = app.state::<State>();
            let mut draft = state.favorites.lock().map_err(|e| e.to_string())?;
            let id = s(payload, "id");
            if let Some(index) = draft.order.iter().position(|value| value == id) {
                if scope == "favoriteRemove" {
                    let removed = draft.order.remove(index);
                    draft.removed.push(removed);
                } else if let Some(target) = index
                    .checked_add_signed(payload["offset"].as_i64().unwrap_or(0) as isize)
                    .filter(|&index| index < draft.order.len())
                {
                    draft.order.swap(index, target);
                }
            }
            drop(draft);
            return favorites_sheet(app);
        }
        "saveFavorites" => {
            let state = app.state::<State>();
            let draft = state.favorites.lock().map_err(|e| e.to_string())?;
            settings(
                json!({"type": "saveFavorites", "order": draft.order, "removed": draft.removed}),
            )?;
            close(app, &event.surface)?;
        }
        "reloadTools" => settings(json!({"type": "reloadTools"}))?,
        "checkLegacy" => settings(json!({"type": "checkUpdates"}))?,
        _ => return Err("Unknown desktop action".into()),
    }
    refresh(app)
}

pub(crate) fn remote(app: &AppHandle) -> Result {
    let t = |key| crate::local_views::text(locale(app), key);
    let mut transports = vec![choice("ssh", "SSH")];
    if cfg!(windows) {
        transports.push(choice("wsl", "WSL"));
    }
    let transport = picker("transport", t("remoteConnection"), "ssh", transports);
    #[cfg(windows)]
    let transport = {
        let mut transport = transport;
        transport["targetLabels"] = json!({"ssh": t("sshTarget"), "wsl": t("wslTarget")});
        transport["targetHints"] = json!({"ssh": t("sshHint"), "wsl": t("wslHint")});
        transport
    };
    dialog(
        app,
        "remote",
        t("addRemoteProject"),
        vec![
            field("name", t("remoteProjectName"), ""),
            transport,
            field("target", t("sshTarget"), ""),
            json!({"kind": "remoteHint", "label": t("sshHint")}),
            field("path", t("remoteFolder"), ""),
            button(t("save"), action("remoteSave", Value::Null)),
        ],
        None,
    )
}

pub(crate) fn removal(app: &AppHandle) -> Result {
    let Some((name, local, delete)) = crate::project_removal::pending_summary(app) else {
        return Ok(());
    };
    let t = |key| crate::local_views::text(locale(app), key);
    let mut nodes = vec![text(name)];
    if local {
        nodes.push(toggle("deleteFiles", t("deleteFilesFromDisk"), delete));
    }
    nodes.push(button(t("remove"), action("removeProject", Value::Null)));
    dialog(
        app,
        "remove",
        t("removeProjectTitle"),
        nodes,
        Some(action("cancelRemoval", Value::Null)),
    )
}

pub(crate) fn tool(app: &AppHandle, kind: ToolKind, command: Option<&str>) -> Result {
    let locale = locale(app);
    let t = |key| crate::local_views::text(locale, key);
    let config = app.state::<Store>().read()?;
    let prefs = config
        .get(crate::local_views::PREFERENCES)
        .unwrap_or(&Value::Null);
    let entry = command.and_then(|command| {
        prefs[kind.custom_key()]
            .as_array()?
            .iter()
            .find(|v| v["command"] == command)
    });
    if command.is_some() && entry.is_none() {
        return Err(t("customToolUnavailable").into());
    }
    let entry = entry.unwrap_or(&Value::Null);
    let (name, add, edit) = match kind {
        ToolKind::Editor => ("editor", "addCustomEditor", "editCustomEditor"),
        ToolKind::Terminal => ("terminal", "addCustomTerminal", "editCustomTerminal"),
        ToolKind::Ai => ("aiTool", "addCustomAiTool", "editCustomAiTool"),
    };
    let mut fields = [
        ("name", "name"),
        ("binary", "binary"),
        ("command", "openCommandTemplate"),
        ("flags", "toolFlags"),
    ]
    .into_iter()
    .map(|(key, label)| field(key, t(label), s(entry, key)))
    .collect::<Vec<_>>();
    fields.push(text(t("toolFlagsHint")));
    fields.push(field("iconSource", t("appIconSource"), ""));
    fields.push(button(
        t("chooseAppIcon"),
        action("chooseIcon", Value::Null),
    ));
    fields.push(button(
        t("save"),
        action("saveTool", json!({"kind": name, "command": command})),
    ));
    dialog(
        app,
        "tool",
        t(if command.is_some() { edit } else { add }),
        fields,
        None,
    )
}

fn tool_kind(name: &str) -> Result<ToolKind> {
    match name {
        "editor" => Ok(ToolKind::Editor),
        "terminal" => Ok(ToolKind::Terminal),
        "aiTool" => Ok(ToolKind::Ai),
        _ => Err("Unknown tool type".into()),
    }
}

fn edit_tag(app: &AppHandle, tag: &str) -> Result {
    let t = |key| settings::view::text(locale(app), key);
    let (name, color) = popover::view::tag_parts(tag);
    dialog(
        app,
        "edit-tag",
        t("editTag"),
        vec![
            field("name", t("tagName"), name),
            json!({"kind": "color", "key": "color", "label": t("tagColor"), "value": color.unwrap_or("#007AFF")}),
            button(t("save"), action("saveTag", json!(tag))),
        ],
        None,
    )
}

#[derive(Default)]
pub(super) struct FavoritesDraft {
    order: Vec<String>,
    removed: Vec<String>,
}

fn favorites_sheet(app: &AppHandle) -> Result {
    let t = |key| settings::view::text(locale(app), key);
    let config = app.state::<Store>().read()?;
    let state = app.state::<State>();
    let draft = state.favorites.lock().map_err(|e| e.to_string())?;
    let mut nodes = draft
        .order
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let project = popover::data::select_project(&config, id).ok()?;
            let mut controls = Vec::new();
            for (show, offset, key) in [
                (index != 0, -1, "moveUp"),
                (index + 1 < draft.order.len(), 1, "moveDown"),
            ] {
                if show {
                    controls.push(button(
                        t(key),
                        action("favoriteMove", json!({"id": id, "offset": offset})),
                    ));
                }
            }
            controls.push(button(
                t("removeFavorite"),
                action("favoriteRemove", json!({"id": id})),
            ));
            Some(section(
                s(project, "name"),
                vec![text(s(project, "path")), row(controls)],
            ))
        })
        .collect::<Vec<_>>();
    if nodes.is_empty() {
        nodes.push(text(t("favoritesEmptyDraft")));
    }
    nodes.push(button(t("save"), action("saveFavorites", Value::Null)));
    dialog(app, "favorites", t("favorites"), nodes, None)
}

#[derive(Default)]
pub(super) struct BackupDraft {
    preview: Option<backup::Preview>,
    mappings: HashMap<String, Option<String>>,
    preferences: bool,
    custom_tools: bool,
}

pub(crate) fn backup_sheet(app: &AppHandle) -> Result {
    let t = |key| crate::local_views::text(locale(app), key);
    let state = app.state::<State>();
    let draft = state.backup.lock().map_err(|e| e.to_string())?;
    let mut nodes = vec![
        text(t("backupRestoreHint")),
        button(t("chooseBackup"), action("backupPreview", Value::Null)),
    ];
    if let Some(preview) = &draft.preview {
        nodes.push(text(&preview.filename));
        for project in &preview.projects {
            let path = draft
                .mappings
                .get(&project.id)
                .and_then(Option::as_deref)
                .unwrap_or(&project.path);
            let mut project_nodes = vec![text(path)];
            if project.duplicate {
                project_nodes.push(text(t("backupDuplicate")));
            } else if !project.remote {
                if !project.available && !draft.mappings.contains_key(&project.id) {
                    project_nodes.push(text(t("backupMissingFolder")));
                } else if draft.mappings.get(&project.id) == Some(&None) {
                    project_nodes.push(text(t("skipBackupProject")));
                }
                project_nodes.push(row(vec![
                    button(
                        t("chooseBackupFolder"),
                        action("backupMap", json!(project.id)),
                    ),
                    button(
                        t("skipBackupProject"),
                        action("backupSkip", json!(project.id)),
                    ),
                ]));
            }
            nodes.push(section(&project.name, project_nodes));
        }
        nodes.push(toggle(
            "preferences",
            t("restorePreferences"),
            draft.preferences,
        ));
        nodes.push(toggle(
            "customTools",
            t("restoreCustomTools"),
            draft.custom_tools,
        ));
        nodes.push(text(t("backupTrustHint")));
        nodes.push(button(
            t("restoreLibrary"),
            action("backupRestore", Value::Null),
        ));
    }
    dialog(
        app,
        "backup",
        t("restoreLibrary"),
        nodes,
        Some(action("backupCancel", Value::Null)),
    )
}

fn s<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
