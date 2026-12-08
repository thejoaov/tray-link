//! The screen rules recorded from the Settings and library backup screens.
//!
//! The original is `verify/reference/settings-draft.ts`, copied from
//! `apps/desktop/web/settings.js` and `apps/desktop/web/library-backup.js`
//! without their DOM calls. `rust/screen-logic` records what the original
//! returns and gates this file against it with `rust-anything gate`.

use serde_json::{Value, json};

fn kept(draft_order: &[String], removed: &[String]) -> Vec<String> {
    draft_order
        .iter()
        .filter(|id| !removed.contains(id))
        .cloned()
        .collect()
}

/// The visible favorite rows after the removals in the draft.
pub fn visible_order(draft_order: &[String], removed: &[String]) -> Vec<String> {
    kept(draft_order, removed)
}

/// `settings.js` marks the draft dirty when anything was removed or the order
/// moved. Removal alone must enable Save even when a reorder is impossible.
pub fn draft_dirty(saved_order: &[String], draft_order: &[String], removed: &[String]) -> bool {
    if !removed.is_empty() {
        return true;
    }
    let visible = kept(draft_order, removed);
    saved_order
        .iter()
        .filter(|id| !removed.contains(id))
        .enumerate()
        .any(|(index, id)| visible.get(index) != Some(id))
}

/// The keyboard reorder: the row swaps with its previous or next sibling.
pub fn move_favorite(
    draft_order: &[String],
    removed: &[String],
    index: f64,
    up: bool,
) -> Vec<String> {
    let mut order = draft_order.to_vec();
    if !index.is_finite() || index.fract() != 0.0 || index < 0.0 {
        return order;
    }
    let visible = kept(draft_order, removed);
    let index = index as usize;
    let target = if up {
        match index.checked_sub(1) {
            Some(target) => target,
            None => return order,
        }
    } else {
        match visible.get(index + 1) {
            Some(_) => index + 1,
            None => return order,
        }
    };
    let (Some(id), Some(neighbor)) = (visible.get(index), visible.get(target)) else {
        return order;
    };
    let (Some(from), Some(to)) = (
        order.iter().position(|value| value == id),
        order.iter().position(|value| value == neighbor),
    ) else {
        return order;
    };
    order[from] = neighbor.clone();
    order[to] = id.clone();
    order
}

/// The payload Settings sends on Save: the visible order and the removed ids.
pub fn save_payload(draft_order: &[String], removed: &[String]) -> (Vec<String>, Vec<String>) {
    (kept(draft_order, removed), removed.to_vec())
}

/// `library-backup.js` restore: only rows with a replacement or a skip are sent.
pub fn backup_mappings(projects: &[Value]) -> Vec<Value> {
    projects
        .iter()
        .filter(|project| {
            project["replacement"]
                .as_str()
                .is_some_and(|replacement| !replacement.is_empty())
                || project["skip"].as_bool() == Some(true)
        })
        .map(|project| {
            json!({
                "id": project["id"].as_str().unwrap_or_default(),
                "path": if project["replacement"].is_string() {
                    project["replacement"].clone()
                } else {
                    Value::Null
                },
                "skip": project["skip"].as_bool() == Some(true),
            })
        })
        .collect()
}

/// `library-backup.js` restore button: how many projects have no usable folder.
pub fn backup_unavailable(projects: &[Value]) -> usize {
    projects
        .iter()
        .filter(|project| {
            project["available"].as_bool() != Some(true)
                && project["skip"].as_bool() != Some(true)
                && project["remote"].as_bool() != Some(true)
        })
        .count()
}

/// `library-backup.js` restore button: a preview exists and every missing
/// folder was remapped or skipped.
pub fn restore_enabled(draft: bool, projects: &[Value]) -> bool {
    draft && backup_unavailable(projects) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn project(id: &str, available: bool, skip: bool, replacement: Option<&str>) -> Value {
        json!({
            "id": id,
            "available": available,
            "skip": skip,
            "remote": false,
            "replacement": replacement,
        })
    }

    #[test]
    fn removal_alone_marks_the_draft_dirty() {
        let saved = ids(&["a", "b", "c"]);
        assert!(draft_dirty(&saved, &saved, &ids(&["b"])));
        assert!(!draft_dirty(&saved, &saved, &[]));
    }

    #[test]
    fn moving_past_the_ends_leaves_the_order_alone() {
        let order = ids(&["a", "b"]);
        assert_eq!(move_favorite(&order, &[], 0.0, true), order);
        assert_eq!(move_favorite(&order, &[], 1.0, false), order);
        assert_eq!(move_favorite(&order, &[], -1.0, false), order);
        assert_eq!(move_favorite(&order, &[], f64::NAN, true), order);
    }

    #[test]
    fn a_remapped_or_skipped_missing_folder_allows_restore() {
        let projects = vec![
            project("a", false, false, None),
            project("b", true, false, None),
        ];
        assert!(!restore_enabled(true, &projects));
        let remapped = vec![
            project("a", true, false, Some("/tmp/a")),
            project("b", true, false, None),
        ];
        assert!(restore_enabled(true, &remapped));
        let skipped = vec![
            project("a", false, true, None),
            project("b", true, false, None),
        ];
        assert!(restore_enabled(true, &skipped));
        assert!(!restore_enabled(false, &skipped));
    }

    #[test]
    fn mappings_carry_only_changed_rows() {
        let projects = vec![
            project("a", true, false, None),
            project("b", true, false, Some("/tmp/b")),
            project("c", false, true, None),
        ];
        let mappings = backup_mappings(&projects);
        assert_eq!(mappings.len(), 2);
        assert_eq!(mappings[0]["id"], json!("b"));
        assert_eq!(mappings[0]["path"], json!("/tmp/b"));
        assert_eq!(mappings[1]["id"], json!("c"));
        assert_eq!(mappings[1]["path"], Value::Null);
        assert_eq!(mappings[1]["skip"], json!(true));
        assert_eq!(backup_unavailable(&projects), 0);
    }
}
