use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tray_core::storage::Store;

use crate::{
    local_views::PREFERENCES,
    popover::{
        tools::{Kind, Tools},
        view::tag_parts,
    },
    settings::{
        cli,
        data::{self, Toggle},
        legacy,
        updates::{self, Phase},
        view::{self, Page},
    },
};

use super::{Result, State, action, button, choice, picker, row, section, text, toggle};

pub(super) fn screen(app: &AppHandle) -> Result<Value> {
    let config = app.state::<Store>().read()?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = crate::local_views::locale(Some(prefs));
    let t = |key: &str| view::text(language, key);
    let language_picker = live(
        picker(
            "locale",
            t("language"),
            language,
            vec![
                choice("en", "English"),
                choice("pt", "Português"),
                choice("es", "Español"),
            ],
        ),
        json!({"type": "locale"}),
    );
    let startup = live(
        toggle(
            "enabled",
            t("openOnStartup"),
            prefs["launchOnLogin"].as_bool() == Some(true),
        ),
        json!({"type": "startup"}),
    );
    let grouping = live(
        picker(
            "mode",
            t("listGrouping"),
            prefs["groupingMode"].as_str().unwrap_or("none"),
            [
                ("none", "groupNone"),
                ("tag", "groupTag"),
                ("parentFolder", "groupParentFolder"),
                ("alphabetical", "groupAlphabetical"),
            ]
            .into_iter()
            .map(|(value, label)| choice(value, t(label)))
            .collect(),
        ),
        json!({"type": "grouping"}),
    );
    let controls = |setting: Toggle| {
        disabled(
            live(
                toggle("value", t(setting.label()), setting.value(prefs)),
                json!({"type": "toggle", "key": setting.key()}),
            ),
            setting.locked(prefs),
        )
    };
    let general = vec![
        section(t("startupAndLanguage"), vec![language_picker, startup]),
        section(
            t("projectList"),
            std::iter::once(grouping)
                .chain(Toggle::PROJECT_LIST.map(controls))
                .collect(),
        ),
        section(t("projectDeletion"), Toggle::DELETION.map(controls).into()),
    ];
    let tools = Tools::read(&config, prefs, false);
    let mut tool_controls = Vec::new();
    for kind in Kind::ALL {
        let mut options = vec![choice("", t("systemDefault"))];
        options.extend(
            tools
                .list(kind)
                .iter()
                .map(|tool| choice(&tool.command, &tool.name)),
        );
        let default_tool = live(
            picker(
                "command",
                t(kind.preference()),
                prefs[kind.preference()].as_str().unwrap_or_default(),
                options,
            ),
            json!({"type": "defaultTool", "kind": kind.value()}),
        );
        let add_key = match kind {
            Kind::Editor => "addCustomEditor",
            Kind::Terminal => "addCustomTerminal",
            Kind::AiTool => "addCustomAiTool",
        };
        let mut rows = vec![default_tool];
        if let Some(custom) = prefs[kind.custom_key()].as_array() {
            rows.extend(custom.iter().filter_map(|item| {
                let name = item["name"].as_str()?;
                let command = item["command"].as_str()?;
                Some(setting_row(
                    name,
                    s(item, "binary"),
                    vec![button(
                        t("edit"),
                        set(json!({"type": "addTool", "kind": kind.value(), "command": command})),
                    )],
                ))
            }));
        }
        rows.push(button(
            t(add_key),
            set(json!({"type": "addTool", "kind": kind.value()})),
        ));
        let group = match kind {
            Kind::Editor => t("editorTools"),
            Kind::Terminal => t("terminalTools"),
            Kind::AiTool => t("aiTools"),
        };
        tool_controls.push(section(group, rows));
    }

    let tags = data::tags(data::projects(&config), language)?;
    let tag_controls = if tags.is_empty() {
        vec![text(t("noTagsYet"))]
    } else {
        tags.into_iter()
            .map(|tag| {
                let (name, color) = tag_parts(tag);
                let mut node = setting_row(
                    name,
                    "",
                    vec![button(t("edit"), action("editTag", json!(tag)))],
                );
                node["color"] = json!(color.and_then(super::forms::native_color));
                node["menu"] = json!(button(t("deleteTag"), action("confirmTag", json!(tag))));
                node["menuLabel"] = json!(t("tagActions"));
                node
            })
            .collect()
    };
    let cli = cli::status(app, &config);
    let install = if cli.owned {
        "reinstallCli"
    } else {
        "installCli"
    };
    let cli_controls = vec![setting_row(
        "tlink",
        t(cli.description_key()),
        vec![
            disabled(
                button(t(install), set(json!({"type": "installCli"}))),
                !cli.available,
            ),
            disabled(
                button(t("uninstallCli"), set(json!({"type": "uninstallCli"}))),
                !cli.owned,
            ),
        ],
    )];

    let draft = app.state::<State>();
    let draft = draft.favorites.lock().map_err(|e| e.to_string())?;
    let stored_favorites = data::favorites(data::projects(&config));
    let favorites = draft.visible(&stored_favorites).into_iter().map(|project| {
        json!({"id": s(project, "id"), "name": s(project, "name"), "path": s(project, "path")})
    }).collect::<Vec<_>>();
    let favorite_nodes = if favorites.is_empty() && !draft.changed() {
        vec![text(t("noFavoritesYet"))]
    } else {
        vec![json!({
            "kind": "favoriteList", "items": favorites, "changed": draft.changed(),
            "save": t("save"), "discard": t("discardFavorites"), "remove": t("removeFavorite"),
            "up": t("moveUp"), "down": t("moveDown"), "empty": t("favoritesEmptyDraft"),
            "label": t("favorites"), "hint": t("favoritesDragHint")
        })]
    };
    drop(draft);
    let count = legacy::count(legacy::read(app).as_ref());
    let migrated = config.get(legacy::MIGRATED).and_then(Value::as_bool) == Some(true);
    let migration = if count != 0 && !migrated {
        t("migrationPreviewFound").replace("{{projects}}", &count.to_string())
    } else {
        t("migrationPreviewNone").into()
    };
    let nodes = vec![
        page(Page::General, language, general),
        page(Page::Tools, language, tool_controls),
        page(Page::Favorites, language, favorite_nodes),
        page(Page::Tags, language, tag_controls),
        page(Page::Cli, language, cli_controls),
        page(
            Page::Updates,
            language,
            update_controls(app, &config, prefs, t),
        ),
        page(
            Page::Backup,
            language,
            vec![
                setting_row(
                    t("exportLibrary"),
                    t("backupExportDetail"),
                    vec![button(
                        t("exportAction"),
                        action("backupExport", Value::Null),
                    )],
                ),
                setting_row(
                    t("restoreLibrary"),
                    t("backupRestoreDetail"),
                    vec![button(
                        t("restoreAction"),
                        action("backupPreview", Value::Null),
                    )],
                ),
            ],
        ),
        page(
            Page::Advanced,
            language,
            vec![
                setting_row(
                    t("openConfigFile"),
                    t("openConfigFileDescription"),
                    vec![button(t("open"), set(json!({"type": "openConfig"})))],
                ),
                setting_row(
                    t("reloadToolList"),
                    "",
                    vec![button(t("reload"), action("reloadTools", Value::Null))],
                ),
                setting_row(
                    t("migrateLegacyData"),
                    &migration,
                    vec![disabled(
                        button(t("migrate"), set(json!({"type": "migrate"}))),
                        count == 0 || migrated,
                    )],
                ),
                row(vec![
                    button(
                        "GitHub",
                        set(json!({"type": "openLink", "target": "repository"})),
                    ),
                    button(
                        t("createdBy"),
                        set(json!({"type": "openLink", "target": "creator"})),
                    ),
                    button(
                        t("releasesLink"),
                        set(json!({"type": "openLink", "target": "releases"})),
                    ),
                ]),
            ],
        ),
    ];
    Ok(
        json!({"id": "settings", "title": t("settings"), "nodes": nodes,
        "close": action("discardFavoritesOnClose", Value::Null)}),
    )
}

fn page(page: Page, language: &str, children: Vec<Value>) -> Value {
    json!({"id": page.id(), "label": page.title(language), "children": children})
}

fn update_controls(
    app: &AppHandle,
    config: &serde_json::Map<String, Value>,
    prefs: &Value,
    t: impl Fn(&str) -> &'static str,
) -> Vec<Value> {
    let update = updates::snapshot(app);
    let mut versions = vec![setting_row(
        t("currentVersion"),
        &app.package_info().version.to_string(),
        vec![],
    )];
    let mut nodes = Vec::new();
    let configured = updates::configured(app);
    let cached_version = config
        .get("app-updater-state")
        .and_then(|state| state["latestVersion"].as_str());
    let latest = if configured {
        update
            .offered_version
            .as_deref()
            .or(update.ready_version.as_deref())
    } else {
        cached_version
    };
    if let Some(version) = latest {
        versions.push(setting_row(t("latestVersion"), version, vec![]));
    }
    if let Some(version) = update.ready_version.as_deref() {
        versions.push(text(t("updateReady").replace("{{version}}", version)));
    }
    let status = match update.phase {
        Phase::Idle => None,
        Phase::Checking => Some(t("updateChecking")),
        Phase::Downloading => Some(t("updateDownloading")),
        Phase::Installing | Phase::Restarting => Some(t("updateInstalling")),
        Phase::UpToDate => Some(t("updateUpToDate")),
        Phase::Failed(error) => Some(t(error.message_key())),
    };
    if let Some(status) = status {
        versions.push(text(status));
    }
    if configured {
        let check = Toggle::CheckUpdatesInBackground;
        nodes.push(live(
            toggle("value", t(check.label()), check.value(prefs)),
            json!({"type": "toggle", "key": check.key()}),
        ));
        nodes.push(disabled(
            button(t("checkForUpdates"), set(json!({"type": "checkUpdates"}))),
            update.phase.busy(),
        ));
        if update.ready_version.is_some() {
            nodes.push(disabled(
                button(
                    t("restartToUpdate"),
                    set(json!({"type": "restartToUpdate"})),
                ),
                !update.can_restart(),
            ));
        }
    } else {
        nodes.push(text(t("updaterUnconfigured")));
        #[cfg(target_os = "macos")]
        nodes.push(button(
            t("checkForUpdates"),
            action("checkLegacy", Value::Null),
        ));
    }
    nodes.push(button(
        t("viewReleaseNotes"),
        set(json!({"type": "openLink", "target": "latestRelease"})),
    ));
    vec![
        section(t("versionStatus"), versions),
        section(t("updates"), nodes),
    ]
}

fn s<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn setting_row(label: &str, detail: &str, actions: Vec<Value>) -> Value {
    json!({"kind": "settingRow", "label": label, "detail": detail, "children": actions})
}

fn set(payload: Value) -> Value {
    action("settings", payload)
}

fn live(mut node: Value, mut payload: Value) -> Value {
    let field = node["key"].as_str().expect("Interactive preference field");
    let discriminator = payload["key"].as_str().or_else(|| payload["kind"].as_str());
    if let Some(discriminator) = discriminator {
        node["key"] = json!(format!("{field}.{discriminator}"));
    }
    payload["field"] = node["key"].clone();
    node["action"] = action("preference", payload);
    node
}

fn disabled(mut node: Value, value: bool) -> Value {
    node["disabled"] = json!(value);
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_that_store_the_same_value_type_have_independent_fields() {
        let first = live(
            toggle("value", "Positions", true),
            json!({"type": "toggle", "key": "showProjectPositions"}),
        );
        let second = live(
            toggle("value", "Recents", false),
            json!({"type": "toggle", "key": "showRecentProjects"}),
        );
        assert_ne!(first["key"], second["key"]);
        for control in [first, second] {
            assert_eq!(control["key"], control["action"]["payload"]["field"]);
        }
    }
}
