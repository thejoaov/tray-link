use std::collections::HashSet;

use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use tray_core::storage::{Store, read_preview_legacy_config};

use crate::list::{inspect_text, table};

pub fn run(store: &Store, dry_run: bool) -> Result<String, String> {
    let Some(legacy) = legacy_projects() else {
        return Ok("No legacy vs-tray data found. Nothing to migrate.".into());
    };
    let legacy = normalize(legacy);
    if legacy.is_empty() {
        return Ok("Legacy config found but contains no valid projects.".into());
    }

    let new = if dry_run {
        let mut current = store.read()?;
        missing_projects(&legacy, crate::projects(&mut current))
    } else {
        let current = store.read()?;
        let existing = current
            .get("projects")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        if missing_projects(&legacy, existing).is_empty() {
            Vec::new()
        } else {
            store.edit(|data| {
                let existing = crate::projects(data);
                let new = missing_projects(&legacy, existing);
                let offset = existing.len();
                existing.extend(new.iter().enumerate().map(|(index, project)| {
                    let mut project = project.clone();
                    project["position"] = json!(offset + index);
                    project
                }));
                Ok(new)
            })?
        }
    };
    Ok(report(legacy.len(), &new, dry_run))
}

fn legacy_projects() -> Option<Vec<Value>> {
    if std::env::var_os("TRAY_LINK_PREVIEW_CONFIG_DIR").is_some()
        || std::env::var_os("TRAY_LINK_PREVIEW_LEGACY_DIR").is_some()
    {
        return read_preview_legacy_config()
            .and_then(|mut data| data["projects"].take().as_array().cloned())
            .filter(|projects| !projects.is_empty());
    }
    let base = dirs::config_dir()?;
    ["vs-tray", "tray-link", "Tray Link", "TrayLink"]
        .into_iter()
        .filter_map(|name| Store::new(base.join(name).join("config.json")).read().ok())
        .find_map(|mut data| {
            data.shift_remove("projects")
                .and_then(|projects| projects.as_array().cloned())
                .filter(|projects| !projects.is_empty())
        })
}

fn normalize(legacy: Vec<Value>) -> Vec<Value> {
    let now = Utc::now();
    let timestamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let text = |value: Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let mut projects = legacy.into_iter().filter_map(|mut project| {
        let name = text(project["name"].take())?;
        let path = text(project["path"].take())?;
        Some((name, path, project))
    }).enumerate().map(|(index, (name, path, mut project))| json!({
        "id": text(project["id"].take()).unwrap_or_else(|| format!("{}-{index}", now.timestamp_millis())),
        "name": name,
        "path": path,
        "position": project["position"].as_number().cloned().map(Value::Number).unwrap_or_else(|| json!(index)),
        "isFavorite": project["isFavorite"].as_bool().unwrap_or(false),
        "migrated": true,
        "createdAt": text(project["createdAt"].take()).unwrap_or_else(|| timestamp.clone()),
        "updatedAt": text(project["updatedAt"].take()).unwrap_or_else(|| timestamp.clone())
    })).collect::<Vec<_>>();
    projects.sort_by(|a, b| {
        a["position"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&b["position"].as_f64().unwrap_or_default())
    });
    for (index, project) in projects.iter_mut().enumerate() {
        project["position"] = json!(index);
    }
    projects
}

fn missing_projects(legacy: &[Value], existing: &[Value]) -> Vec<Value> {
    let paths = existing
        .iter()
        .filter_map(|project| project["path"].as_str())
        .collect::<HashSet<_>>();
    legacy
        .iter()
        .filter(|project| {
            project["path"]
                .as_str()
                .is_some_and(|path| !paths.contains(path))
        })
        .cloned()
        .collect()
}

fn report(total: usize, new: &[Value], dry_run: bool) -> String {
    let mut report = format!("Found {total} project(s) in legacy config.\n");
    if new.is_empty() {
        report.push_str(
            "All legacy projects already exist in the current config. Nothing to migrate.",
        );
        return report;
    }
    let skipped = total - new.len();
    if skipped > 0 {
        report.push_str(&format!(
            "Skipping {skipped} project(s) that already exist.\n"
        ));
    }
    if dry_run {
        report.push_str("\nDry run — the following projects would be migrated:\n\n");
    } else {
        report.push_str(&format!(
            "\nSuccessfully migrated {} project(s):\n\n",
            new.len()
        ));
    }
    let rows = new
        .iter()
        .enumerate()
        .map(|(index, project)| {
            [
                index.to_string(),
                inspect_text(project["name"].as_str().unwrap_or_default()),
                inspect_text(project["path"].as_str().unwrap_or_default()),
                inspect_text(if project["isFavorite"].as_bool() == Some(true) {
                    "Yes"
                } else {
                    "No"
                }),
            ]
        })
        .collect::<Vec<_>>();
    report.push_str(&table(["(index)", "Name", "Path", "Favorite"], &rows));
    report
}
