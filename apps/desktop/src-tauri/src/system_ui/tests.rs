#![cfg(test)]

use std::collections::BTreeSet;

const SETTINGS_JSON: &str = include_str!("../../translations/desktop-settings.json");
const POPOVER_JSON: &str = include_str!("../../translations/desktop-popover.json");
const DIALOGS_JSON: &str = include_str!("../../translations/desktop-dialogs.json");
const SETTINGS_SOURCE: &str = include_str!("preferences.rs");
const SHEETS_SOURCE: &str = include_str!("forms.rs");
const PROJECT_ACTIONS_SOURCE: &str = include_str!("project_actions.rs");

fn translations() -> serde_json::Value {
    let settings: serde_json::Value = serde_json::from_str(SETTINGS_JSON).unwrap();
    let popover: serde_json::Value = serde_json::from_str(POPOVER_JSON).unwrap();
    let dialogs: serde_json::Value = serde_json::from_str(DIALOGS_JSON).unwrap();
    settings
        .as_object()
        .unwrap()
        .iter()
        .map(|(language, _)| {
            let mut merged = dialogs[language].as_object().cloned().unwrap_or_default();
            merged.extend(popover[language].as_object().cloned().unwrap_or_default());
            merged.extend(settings[language].as_object().cloned().unwrap_or_default());
            (language.clone(), serde_json::Value::Object(merged))
        })
        .collect()
}

/// Every literal passed to the native text helper in the screen modules.
fn used_keys() -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for source in [SETTINGS_SOURCE, SHEETS_SOURCE, PROJECT_ACTIONS_SOURCE] {
        for (start, _) in source.match_indices("t(\"") {
            if source[..start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            if let Some((key, _)) = source[start + 3..].split_once('"') {
                keys.insert(key.to_string());
            }
        }
    }
    // Keys chosen from an enum or a runtime variable, listed here so the test
    // walks them too.
    for key in [
        "defaultEditor",
        "defaultTerminal",
        "defaultAiTool",
        "addCustomEditor",
        "addCustomTerminal",
        "addCustomAiTool",
        "editCustomEditor",
        "editCustomTerminal",
        "editCustomAiTool",
        "installCli",
        "reinstallCli",
        "deleteFilesFromDiskByDefault",
        "showAppIcons",
        "showProjectPositions",
        "showRecentProjects",
        "requireProjectDeletionConfirmation",
        "checkUpdatesInBackground",
        "groupNone",
        "groupTag",
        "groupParentFolder",
        "groupAlphabetical",
        "updateCheckFailed",
        "updateDownloadFailed",
        "updateVerificationFailed",
        "updateInstallLocationFailed",
        "updateFailed",
        "viewReleaseNotes",
        "skipBackupProject",
        "backupDuplicate",
        "backupTrustHint",
        "keepCustomToolIcon",
        "createdBy",
        "releasesLink",
        "open",
        "general",
        "tools",
        "behavior",
    ] {
        keys.insert(key.to_string());
    }
    keys
}

#[test]
fn every_native_string_exists_in_every_language() {
    let translations = translations();
    let mut missing = Vec::new();
    for key in used_keys() {
        for language in ["en", "pt", "es"] {
            if translations[language][&key].as_str().is_none() {
                missing.push(format!("{language}:{key}"));
            }
        }
    }
    assert!(missing.is_empty(), "missing translations: {missing:?}");
}

#[test]
fn native_renderers_use_platform_controls() {
    let swift = include_str!("../../../native/macos/SurfaceView.swift");
    let winui = include_str!("../../../native/windows/Controls.cs");
    for (renderer, controls) in [
        (swift, ["Form {", "Toggle(", "Menu {", "ColorPicker("]),
        (
            winui,
            [
                "new TitleBar",
                "new ToggleSwitch",
                "new MenuFlyout",
                "new ColorPicker",
            ],
        ),
    ] {
        for control in controls {
            assert!(
                renderer.contains(control),
                "missing native control: {control}"
            );
        }
    }
}
