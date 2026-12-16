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
    platform, refresh, row, section, settings_editor, text, toggle,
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
            return settings_editor(
                app,
                "delete-tag",
                t("deleteTag"),
                vec![text(t("deleteTagConfirmation"))],
                Some(button(t("remove"), action("removeTag", payload.clone()))),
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
        "backupPreferences" => {
            let state = app.state::<State>();
            let mut draft = state.backup.lock().map_err(|e| e.to_string())?;
            draft.preferences = value("preferences").as_bool().unwrap_or_default();
            draft.custom_tools = value("customTools").as_bool().unwrap_or_default();
            drop(draft);
            return backup_sheet(app);
        }
        "backupRestore" => {
            let state = app.state::<State>();
            let mut draft = state.backup.lock().map_err(|e| e.to_string())?;
            let preview = draft.preview.as_ref().ok_or_else(|| t("invalidBackup"))?;
            if draft.unresolved(preview) > 0 {
                return Err(t("backupMissingFolder").into());
            }
            let mappings = preview
                .projects
                .iter()
                .filter_map(|project| {
                    if let Some(path) = draft.mappings.get(&project.id) {
                        Some(json!({"id": project.id, "path": path, "skip": path.is_none()}))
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
            *draft = BackupDraft::default();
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
        "favoriteReorder"
        | "favoriteMove"
        | "favoriteRemove"
        | "discardFavorites"
        | "discardFavoritesOnClose"
        | "saveFavorites" => {
            let state = app.state::<State>();
            let mut draft = state.favorites.lock().map_err(|e| e.to_string())?;
            match scope {
                "discardFavorites" | "discardFavoritesOnClose" => {
                    *draft = FavoritesDraft::default()
                }
                "saveFavorites" => {
                    settings(
                        json!({"type": "saveFavorites", "order": draft.order, "removed": draft.removed}),
                    )?;
                    *draft = FavoritesDraft::default();
                }
                _ => {
                    let config = store.read()?;
                    let live = settings::data::favorites(settings::data::projects(&config));
                    draft.change(&live, scope, payload)?;
                }
            }
            if scope == "discardFavoritesOnClose" {
                return Ok(());
            }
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
    let label = |key| settings::view::text(locale, key);
    let input = |key, title, example| {
        json!({
            "kind": "labeledField", "key": key, "label": t(title),
            "value": s(entry, key), "example": example
        })
    };
    let example = |value| format!("{} · {value}", label("toolExample"));
    let binary = match kind {
        ToolKind::Editor => "code",
        ToolKind::Terminal if cfg!(windows) => "wt",
        ToolKind::Terminal => "warp",
        ToolKind::Ai => "claude",
    };
    let mut icon = input("iconSource", "appIconSource", String::new());
    icon["detail"] = json!(t("keepCustomToolIcon"));
    let fields = vec![
        input("name", "name", String::new()),
        section(
            label("toolLaunch"),
            vec![
                input("binary", "binary", example(binary)),
                input("command", "openCommandTemplate", example(binary)),
            ],
        ),
        json!({"kind": "disclosure", "label": label("toolOptionalSettings"),
            "children": [
                json!({"kind": "labeledField", "key": "flags", "label": t("toolFlags"),
                "value": s(entry, "flags"), "detail": t("toolFlagsHint")}),
                icon,
                button(t("chooseAppIcon"), action("chooseIcon", Value::Null)),
            ]
        }),
    ];
    settings_editor(
        app,
        "tool",
        t(if command.is_some() { edit } else { add }),
        fields,
        Some(button(
            t("save"),
            action("saveTool", json!({"kind": name, "command": command})),
        )),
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
    let initial = color.unwrap_or("#007AFF");
    settings_editor(
        app,
        "edit-tag",
        t("editTag"),
        vec![
            json!({"kind": "labeledField", "key": "name", "label": t("tagName"), "value": name}),
            json!({"kind": "swatches", "key": "color", "label": t("tagColor"), "value": initial, "displayColor": native_color(initial),
                "presets": popover::view::PRESET_COLORS, "groupLabel": t("tagColorOptions")}),
        ],
        Some(button(t("save"), action("saveTag", json!(tag)))),
        None,
    )
}

#[derive(Default)]
pub(super) struct FavoritesDraft {
    order: Vec<String>,
    removed: Vec<String>,
}

impl FavoritesDraft {
    pub(super) fn visible<'a>(&self, live: &[&'a Value]) -> Vec<&'a Value> {
        let by_id: HashMap<&str, &Value> = live.iter().map(|&p| (s(p, "id"), p)).collect();
        self.order
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .chain(live.iter().copied().filter(|p| {
                let id = s(p, "id");
                !self.order.iter().any(|item| item == id)
                    && !self.removed.iter().any(|item| item == id)
            }))
            .collect()
    }

    pub(super) fn changed(&self) -> bool {
        !self.order.is_empty() || !self.removed.is_empty()
    }

    fn change(&mut self, live: &[&Value], scope: &str, payload: &Value) -> Result {
        let mut order: Vec<String> = self
            .visible(live)
            .iter()
            .map(|p| s(p, "id").into())
            .collect();
        let id = s(payload, "id");
        if scope == "favoriteReorder" {
            let requested: Vec<String> = decode(payload.clone())?;
            let mut remaining = order;
            order = requested
                .into_iter()
                .filter(|id| {
                    remaining
                        .iter()
                        .position(|item| item == id)
                        .map(|index| remaining.remove(index))
                        .is_some()
                })
                .collect();
            order.extend(remaining);
        } else if let Some(index) = order.iter().position(|item| item == id) {
            if scope == "favoriteRemove" {
                self.removed.push(order.remove(index));
            } else if let Some(target) = index
                .checked_add_signed(payload["offset"].as_i64().unwrap_or(0) as isize)
                .filter(|&index| index < order.len())
            {
                order.swap(index, target);
            }
        }
        if self.removed.is_empty()
            && order
                .iter()
                .map(String::as_str)
                .eq(live.iter().map(|p| s(p, "id")))
        {
            order.clear();
        }
        self.order = order;
        Ok(())
    }
}

pub(super) struct BackupDraft {
    preview: Option<backup::Preview>,
    mappings: HashMap<String, Option<String>>,
    preferences: bool,
    custom_tools: bool,
}

impl Default for BackupDraft {
    fn default() -> Self {
        Self {
            preview: None,
            mappings: HashMap::new(),
            preferences: true,
            custom_tools: false,
        }
    }
}

impl BackupDraft {
    fn unresolved(&self, preview: &backup::Preview) -> usize {
        preview
            .projects
            .iter()
            .filter(|p| {
                !p.available && !p.duplicate && !p.remote && !self.mappings.contains_key(&p.id)
            })
            .count()
    }
}

pub(super) fn native_color(value: &str) -> Option<String> {
    if let Some(hex) = value.strip_prefix('#') {
        if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 | 4 => Some(format!(
                "#{}",
                hex.chars().take(3).flat_map(|c| [c, c]).collect::<String>()
            )),
            6 | 8 => Some(format!("#{}", &hex[..6])),
            _ => None,
        };
    }
    let rgb = value
        .strip_prefix("rgb(")
        .or_else(|| value.strip_prefix("rgba("))?
        .strip_suffix(')')?;
    let mut components = rgb
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|c| !c.is_empty());
    let mut channel = || {
        let component = components.next()?;
        let value = match component.strip_suffix('%') {
            Some(value) => value.parse::<f64>().ok()? * 255.0 / 100.0,
            None => component.parse::<f64>().ok()?,
        };
        Some(value.clamp(0.0, 255.0).round() as u8)
    };
    Some(format!(
        "#{:02X}{:02X}{:02X}",
        channel()?,
        channel()?,
        channel()?
    ))
}

pub(crate) fn backup_sheet(app: &AppHandle) -> Result {
    let t = |key| crate::local_views::text(locale(app), key);
    let state = app.state::<State>();
    let draft = state.backup.lock().map_err(|e| e.to_string())?;
    let mut nodes = vec![
        text(t("backupRestoreHint")),
        button(t("chooseBackup"), action("backupPreview", Value::Null)),
    ];
    let primary = if let Some(preview) = &draft.preview {
        nodes.push(text(&preview.filename));
        let unresolved = draft.unresolved(preview);
        nodes.push(text(
            crate::local_views::text(locale(app), "backupPreviewCount")
                .replace("{total}", &preview.projects.len().to_string())
                .replace("{missing}", &unresolved.to_string()),
        ));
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
        let mut preferences = toggle("preferences", t("restorePreferences"), draft.preferences);
        preferences["action"] = action("backupPreferences", Value::Null);
        nodes.push(preferences);
        let mut custom_tools = toggle(
            "customTools",
            t("restoreCustomTools"),
            draft.preferences && draft.custom_tools,
        );
        custom_tools["disabled"] = json!(!draft.preferences);
        nodes.push(custom_tools);
        nodes.push(text(t("backupTrustHint")));
        let mut restore = button(t("restoreLibrary"), action("backupRestore", Value::Null));
        restore["disabled"] = json!(unresolved > 0);
        Some(restore)
    } else {
        None
    };
    settings_editor(
        app,
        "backup",
        t("restoreLibrary"),
        nodes,
        primary,
        Some(action("backupCancel", Value::Null)),
    )
}

fn s<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_draft_keeps_new_entries_and_ignores_stale_drag_ids() {
        let a = json!({"id": "a"});
        let b = json!({"id": "b"});
        let c = json!({"id": "c"});
        let d = json!({"id": "d"});
        let mut draft = FavoritesDraft::default();
        draft
            .change(&[&a, &b, &c], "favoriteRemove", &json!({"id": "b"}))
            .unwrap();
        draft
            .change(
                &[&a, &b, &c, &d],
                "favoriteReorder",
                &json!(["c", "a", "b", "missing", "a"]),
            )
            .unwrap();
        assert_eq!(draft.visible(&[&a, &b, &c, &d]), vec![&c, &a, &d]);
        assert_eq!(draft.removed, ["b"]);
        assert_eq!(draft.visible(&[&b, &c, &d]), vec![&c, &d]);
        assert!(draft.changed());
    }

    #[test]
    fn returning_to_original_favorite_order_clears_the_draft() {
        let a = json!({"id": "a"});
        let b = json!({"id": "b"});
        let mut draft = FavoritesDraft::default();
        draft
            .change(&[&a, &b], "favoriteReorder", &json!(["b", "a"]))
            .unwrap();
        assert!(draft.changed());
        draft
            .change(&[&a, &b], "favoriteReorder", &json!(["a", "b"]))
            .unwrap();
        assert!(!draft.changed());
    }

    #[test]
    fn existing_tag_colors_can_be_displayed_natively() {
        assert_eq!(native_color("#f0ba").as_deref(), Some("#ff00bb"));
        assert_eq!(native_color("#11335566").as_deref(), Some("#113355"));
        assert_eq!(
            native_color("rgba(255, 50%, 0, .5)").as_deref(),
            Some("#FF8000")
        );
    }
}
