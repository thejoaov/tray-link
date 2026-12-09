//! The Rust port of `verify/reference/settings-draft.ts`.
//!
//! The rules themselves live in `tray_core::screen_draft`, so the desktop app
//! links one implementation and this crate only proves it against the
//! recorded behavior of the original screens.

#![forbid(unsafe_code)]

use serde_json::Value;
use tray_core::screen_draft;

/// Port of `visibleOrder` (`verify/reference/settings-draft.ts:8`).
pub fn visible_order(
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> Result<Vec<String>, String> {
    Ok(screen_draft::visible_order(&draft_order, &removed))
}

/// Port of `draftDirty` (`verify/reference/settings-draft.ts:15`).
pub fn draft_dirty(
    saved_order: Vec<String>,
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> Result<bool, String> {
    Ok(screen_draft::draft_dirty(
        &saved_order,
        &draft_order,
        &removed,
    ))
}

/// Port of `moveFavorite` (`verify/reference/settings-draft.ts:28`).
pub fn move_favorite(
    draft_order: Vec<String>,
    removed: Vec<String>,
    index: f64,
    up: bool,
) -> Result<Vec<String>, String> {
    Ok(screen_draft::move_favorite(
        &draft_order,
        &removed,
        index,
        up,
    ))
}

/// Port of `savePayload` (`verify/reference/settings-draft.ts:51`).
pub fn save_payload(draft_order: Vec<String>, removed: Vec<String>) -> Result<Value, String> {
    let (order, removed) = screen_draft::save_payload(&draft_order, &removed);
    Ok(serde_json::json!({ "order": order, "removed": removed }))
}

/// Port of `backupMappings` (`verify/reference/settings-draft.ts:63`).
pub fn backup_mappings(projects: Vec<Value>) -> Result<Vec<Value>, String> {
    Ok(screen_draft::backup_mappings(&projects))
}

/// Port of `backupUnavailable` (`verify/reference/settings-draft.ts:74`).
pub fn backup_unavailable(projects: Vec<Value>) -> Result<f64, String> {
    Ok(screen_draft::backup_unavailable(&projects) as f64)
}

/// Port of `restoreEnabled` (`verify/reference/settings-draft.ts:79`).
pub fn restore_enabled(draft: bool, projects: Value) -> Result<bool, String> {
    if !draft {
        return Ok(false);
    }
    let projects = projects
        .as_array()
        .ok_or_else(|| "TypeError: projects.filter is not a function".to_string())?;
    Ok(screen_draft::restore_enabled(true, projects))
}
