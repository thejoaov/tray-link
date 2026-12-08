#![cfg(test)]

use std::collections::BTreeSet;

const SETTINGS_JSON: &str = include_str!("../../translations/desktop-settings.json");
const POPOVER_JSON: &str = include_str!("../../translations/desktop-popover.json");
const DIALOGS_JSON: &str = include_str!("../../translations/desktop-dialogs.json");
const SETTINGS_SOURCE: &str = include_str!("settings.rs");
const SHEETS_SOURCE: &str = include_str!("sheets.rs");

fn translations() -> serde_json::Value {
    let settings: serde_json::Value = serde_json::from_str(SETTINGS_JSON).unwrap();
    let popover: serde_json::Value = serde_json::from_str(POPOVER_JSON).unwrap();
    let dialogs: serde_json::Value = serde_json::from_str(DIALOGS_JSON).unwrap();
    settings
        .as_object()
        .unwrap()
        .iter()
        .map(|(language, _)| {
            let mut merged = dialogs[language]
                .as_object()
                .cloned()
                .unwrap_or_default();
            merged.extend(
                popover[language]
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            );
            merged.extend(settings[language].as_object().cloned().unwrap_or_default());
            (language.clone(), serde_json::Value::Object(merged))
        })
        .collect()
}

/// Every literal passed to the native text helper in the two screen modules.
fn used_keys() -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for source in [SETTINGS_SOURCE, SHEETS_SOURCE] {
        for pattern in [".t(\"", "t(app, \"", "t(&app, \""] {
            let mut rest = source;
            while let Some(start) = rest.find(pattern) {
                rest = &rest[start + pattern.len()..];
                if let Some(end) = rest.find('"') {
                    keys.insert(rest[..end].to_string());
                }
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
fn the_native_visual_code_uses_system_colors_only() {
    let sources = [SETTINGS_SOURCE, SHEETS_SOURCE, include_str!("ui.rs")];
    for source in sources {
        for line in source.lines() {
            let hex = line
                .split('#')
                .skip(1)
                .any(|tail| tail.chars().take(6).all(|c| c.is_ascii_hexdigit()));
            assert!(
                !hex,
                "fixed color literal in native code: {}",
                line.trim()
            );
        }
    }
}
