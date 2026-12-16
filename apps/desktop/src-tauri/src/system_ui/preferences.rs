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

use super::{Result, action, button, choice, picker, row, text, toggle};

pub(super) fn screen(app: &AppHandle) -> Result<Value> {
    let config = app.state::<Store>().read()?;
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let language = crate::local_views::locale(Some(prefs));
    let t = |key: &str| view::text(language, key);
    let mut general = vec![
        live(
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
        ),
        live(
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
        ),
        live(
            toggle(
                "enabled",
                t("openOnStartup"),
                prefs["launchOnLogin"].as_bool() == Some(true),
            ),
            json!({"type": "startup"}),
        ),
    ];
    general.extend(Toggle::ALL.map(|setting| {
        let mut node = live(
            toggle("value", t(setting.label()), setting.value(prefs)),
            json!({"type": "toggle", "key": setting.key()}),
        );
        node["disabled"] = json!(setting.locked(prefs));
        node
    }));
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
        tool_controls.push(live(
            picker(
                "command",
                t(kind.preference()),
                prefs[kind.preference()].as_str().unwrap_or_default(),
                options,
            ),
            json!({"type": "defaultTool", "kind": kind.value()}),
        ));
        let add_key = match kind {
            Kind::Editor => "addCustomEditor",
            Kind::Terminal => "addCustomTerminal",
            Kind::AiTool => "addCustomAiTool",
        };
        let edit_key = match kind {
            Kind::Editor => "editCustomEditor",
            Kind::Terminal => "editCustomTerminal",
            Kind::AiTool => "editCustomAiTool",
        };
        let mut commands = vec![button(
            t(add_key),
            set(json!({"type": "addTool", "kind": kind.value()})),
        )];
        if let Some(custom) = prefs[kind.custom_key()].as_array() {
            for item in custom {
                if let (Some(name), Some(command)) =
                    (item["name"].as_str(), item["command"].as_str())
                {
                    commands.push(button(
                        format!("{} · {name}", t(edit_key)),
                        set(json!({"type": "addTool", "kind": kind.value(), "command": command})),
                    ));
                }
            }
        }
        tool_controls.extend(commands);
    }

    let tags = data::tags(data::projects(&config), language)?;
    let tag_controls = if tags.is_empty() {
        vec![text(t("noTagsYet"))]
    } else {
        tags.into_iter()
            .map(|tag| {
                let (name, color) = tag_parts(tag);
                let mut detail = text(name);
                detail["color"] = json!(color);
                row(vec![
                    detail,
                    button(t("editTag"), action("editTag", json!(tag))),
                    button(t("deleteTag"), action("confirmTag", json!(tag))),
                ])
            })
            .collect()
    };
    let cli = cli::status(app, &config);
    let install = if cli.installed {
        "reinstallCli"
    } else {
        "installCli"
    };
    let mut cli_controls = vec![text(t(if cli.installed {
        "cliInstalled"
    } else {
        "cliNotInstalled"
    }))];
    cli_controls.push(disabled(
        button(t(install), set(json!({"type": "installCli"}))),
        !cli.available,
    ));
    cli_controls.push(disabled(
        button(t("uninstallCli"), set(json!({"type": "uninstallCli"}))),
        !cli.owned,
    ));

    let favorites = if data::favorites(data::projects(&config)).is_empty() {
        vec![text(t("noFavoritesYet"))]
    } else {
        vec![
            text(t("favoritesDescriptionNative")),
            button(t("reorder"), action("editFavorites", Value::Null)),
        ]
    };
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
        page(Page::Favorites, language, favorites),
        page(Page::Tags, language, tag_controls),
        page(Page::Cli, language, cli_controls),
        page(Page::Updates, language, update_controls(app, prefs, t)),
        page(
            Page::Backup,
            language,
            vec![
                text(t("backupSettingsHint")),
                button(t("exportLibrary"), action("backupExport", Value::Null)),
                button(t("restoreLibrary"), set(json!({"type": "restoreLibrary"}))),
            ],
        ),
        page(
            Page::Advanced,
            language,
            vec![
                text(t("openConfigFileDescription")),
                button(t("openConfigFile"), set(json!({"type": "openConfig"}))),
                button(t("reloadToolList"), action("reloadTools", Value::Null)),
                text(migration),
                disabled(
                    button(t("migrateLegacyData"), set(json!({"type": "migrate"}))),
                    count == 0 || migrated,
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
    Ok(json!({"id": "settings", "title": t("settings"), "nodes": nodes}))
}

fn page(page: Page, language: &str, children: Vec<Value>) -> Value {
    json!({"id": page.id(), "label": page.title(language), "children": children})
}

fn update_controls(app: &AppHandle, prefs: &Value, t: impl Fn(&str) -> &'static str) -> Vec<Value> {
    let update = updates::snapshot(app);
    let mut nodes = vec![text(format!(
        "{} · {}",
        t("currentVersion"),
        app.package_info().version
    ))];
    if let Some(version) = update.offered_version.as_ref() {
        nodes.push(text(format!("{} · {version}", t("latestVersion"))));
    }
    let status = match update.phase {
        Phase::Idle => update
            .ready_version
            .as_ref()
            .map(|version| t("updateReady").replace("{{version}}", version)),
        Phase::Checking => Some(t("updateChecking").into()),
        Phase::Downloading => Some(t("updateDownloading").into()),
        Phase::Installing | Phase::Restarting => Some(t("updateInstalling").into()),
        Phase::UpToDate => Some(t("updateUpToDate").into()),
        Phase::Failed(error) => Some(t(error.message_key()).into()),
    };
    if let Some(status) = status {
        nodes.push(text(status));
    }
    if updates::configured(app) {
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
    nodes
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
