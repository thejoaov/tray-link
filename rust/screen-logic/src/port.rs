//! The Rust port of `verify/reference/settings-draft.ts`.
//!
//! The source is the favorite draft of the Settings screen, copied out of
//! `apps/desktop/web/settings.js` without its DOM calls. `rust-anything gate`
//! compares every recorded call against this file.

#![forbid(unsafe_code)]

use serde_json::json;

fn kept(draft_order: &[String], removed: &[String]) -> Vec<String> {
    draft_order
        .iter()
        .filter(|id| !removed.contains(id))
        .cloned()
        .collect()
}

/// Port of `visibleOrder` (`verify/reference/settings-draft.ts:8`).
pub fn visible_order(
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> Result<Vec<String>, String> {
    Ok(kept(&draft_order, &removed))
}

/// Port of `draftDirty` (`verify/reference/settings-draft.ts:15`).
pub fn draft_dirty(
    saved_order: Vec<String>,
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> Result<bool, String> {
    let visible = kept(&draft_order, &removed);
    Ok(saved_order
        .iter()
        .filter(|id| !removed.contains(id))
        .enumerate()
        .any(|(index, id)| visible.get(index) != Some(id)))
}

/// Port of `moveFavorite` (`verify/reference/settings-draft.ts:28`).
pub fn move_favorite(
    draft_order: Vec<String>,
    removed: Vec<String>,
    index: f64,
    up: bool,
) -> Result<Vec<String>, String> {
    let mut order = draft_order.clone();
    if !index.is_finite() || index.fract() != 0.0 || index < 0.0 {
        return Ok(order);
    }
    let visible = kept(&draft_order, &removed);
    let index = index as usize;
    let target = if up {
        match index.checked_sub(1) {
            Some(target) => target,
            None => return Ok(order),
        }
    } else {
        match visible.get(index + 1) {
            Some(_) => index + 1,
            None => return Ok(order),
        }
    };
    let (Some(id), Some(neighbor)) = (visible.get(index), visible.get(target)) else {
        return Ok(order);
    };
    let (Some(from), Some(to)) = (
        order.iter().position(|value| value == id),
        order.iter().position(|value| value == neighbor),
    ) else {
        return Ok(order);
    };
    order[from] = neighbor.clone();
    order[to] = id.clone();
    Ok(order)
}

/// Port of `savePayload` (`verify/reference/settings-draft.ts:51`).
pub fn save_payload(
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> Result<serde_json::Value, String> {
    Ok(json!({
        "order": kept(&draft_order, &removed),
        "removed": removed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn removal_drops_only_the_chosen_rows() {
        let order = ids(&["a", "b", "c"]);
        assert_eq!(
            visible_order(order.clone(), ids(&["b"])).unwrap(),
            ids(&["a", "c"])
        );
    }

    #[test]
    fn a_draft_is_dirty_only_when_the_visible_order_changes() {
        let saved = ids(&["a", "b", "c"]);
        assert!(!draft_dirty(saved.clone(), saved.clone(), Vec::new()).unwrap());
        assert!(draft_dirty(saved.clone(), ids(&["b", "a", "c"]), Vec::new()).unwrap());
        assert!(!draft_dirty(saved.clone(), saved, ids(&["b"])).unwrap());
    }

    #[test]
    fn moving_past_the_ends_leaves_the_order_alone() {
        let order = ids(&["a", "b"]);
        assert_eq!(
            move_favorite(order.clone(), vec![], 0.0, true).unwrap(),
            order
        );
        assert_eq!(
            move_favorite(order.clone(), vec![], 1.0, false).unwrap(),
            order
        );
        assert_eq!(
            move_favorite(order.clone(), vec![], -1.0, false).unwrap(),
            order
        );
        assert_eq!(
            move_favorite(order.clone(), vec![], f64::NAN, true).unwrap(),
            order
        );
    }

    #[test]
    fn the_save_payload_keeps_the_visible_order_and_the_removals() {
        let payload = save_payload(ids(&["a", "b", "c"]), ids(&["c"])).unwrap();
        assert_eq!(payload["order"], serde_json::json!(["a", "b"]));
        assert_eq!(payload["removed"], serde_json::json!(["c"]));
    }
}
