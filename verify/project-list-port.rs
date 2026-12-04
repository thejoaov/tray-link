#![forbid(unsafe_code)]

use serde_json::Value;
use tray_core::project_list::{self, ListInput};

pub fn project_list_view(mut input: Value) -> Result<Value, String> {
    // The Tauri JSON transport turns non-finite numbers into null. Rust Anything tags them instead.
    if let Some(projects) = input["projects"].as_array_mut() {
        for project in projects {
            for field in ["position", "favoritePosition"] {
                if project[field].get("$num").is_some() {
                    project[field] = Value::Null;
                }
            }
        }
    }
    let input: ListInput = serde_json::from_value(input).map_err(|error| error.to_string())?;
    serde_json::to_value(project_list::project_list_view(&input)?).map_err(|error| error.to_string())
}
