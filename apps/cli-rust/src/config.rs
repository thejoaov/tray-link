use std::io::{self, IsTerminal, Write};
use std::path::Path;

use chrono::{SecondsFormat, Utc};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use tray_core::storage::Store;
use tray_core::tools::{ToolKind, catalog_entries, generate_slug};

use crate::{
    TOOL_CATALOG,
    list::{inspect_text, table},
};

#[derive(Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    action: ConfigAction,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// List known editors, terminals, or AI tools
    List {
        #[arg(value_name = "TYPE")]
        kind: String,
        #[arg(long)]
        detected: bool,
        #[arg(short, long)]
        project: Option<String>,
    },
    /// Set the default editor, terminal, or AI tool
    Set {
        #[arg(value_name = "TYPE")]
        kind: String,
        slug: Option<String>,
        #[arg(short, long)]
        interactive: bool,
        #[arg(short, long)]
        project: Option<String>,
        #[arg(long)]
        clear: bool,
    },
}

struct Kind {
    kind: ToolKind,
    label: &'static str,
    field: &'static str,
    custom_key: &'static str,
}

impl Kind {
    fn parse(value: &str) -> Result<Self, String> {
        let (kind, label, field, custom_key) = match value {
            "editor" => (ToolKind::Editor, "editor", "defaultEditor", "customEditors"),
            "terminal" => (
                ToolKind::Terminal,
                "terminal",
                "defaultTerminal",
                "customTerminals",
            ),
            "ai" => (ToolKind::Ai, "ai", "defaultAiTool", "customAiTools"),
            _ => {
                return Err(format!(
                    "Error: type must be \"editor\", \"terminal\", or \"ai\", got \"{value}\""
                ));
            }
        };
        Ok(Self {
            kind,
            label,
            field,
            custom_key,
        })
    }
}

struct Tool {
    name: String,
    slug: String,
    command: String,
}

impl Tool {
    fn from_value(value: &Value) -> Option<Self> {
        let name = value["name"].as_str()?;
        let command = value["command"].as_str()?;
        Some(Self {
            name: name.into(),
            slug: generate_slug(name),
            command: command.into(),
        })
    }
}

pub fn run(store: &Store, args: ConfigArgs) -> Result<String, String> {
    match args.action {
        ConfigAction::List {
            kind,
            detected,
            project,
        } => list(store, Kind::parse(&kind)?, detected, project.as_deref()),
        ConfigAction::Set {
            kind,
            slug,
            interactive,
            project,
            clear,
        } => set(
            store,
            Kind::parse(&kind)?,
            slug.as_deref().filter(|_| !interactive),
            project.as_deref(),
            clear,
        ),
    }
}

fn tool_list(kind: &Kind, preferences: &Value, detected: bool) -> Result<Vec<Tool>, String> {
    let built_in = catalog_entries(TOOL_CATALOG, kind.kind)?;
    if detected {
        return Ok(built_in
            .iter()
            .filter(|tool| installed(tool))
            .filter_map(Tool::from_value)
            .collect());
    }
    let mut entries = Vec::<Tool>::new();
    let custom = preferences[kind.custom_key]
        .as_array()
        .into_iter()
        .flatten();
    for tool in built_in.iter().chain(custom).filter_map(Tool::from_value) {
        let overlaps = |entry: &Tool| entry.command == tool.command || entry.slug == tool.slug;
        let index = entries.iter().position(overlaps).unwrap_or(entries.len());
        entries.retain(|entry| !overlaps(entry));
        entries.insert(index, tool);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_slug_replaces_the_catalog_entry_for_listing_and_defaults() {
        let kind = Kind::parse("ai").unwrap();
        let prefs = json!({
            "customAiTools": [{"name": "T3 Code", "command": "my-t3"}]
        });
        let entries = tool_list(&kind, &prefs, false).unwrap();
        let mut matches = entries.iter().filter(|entry| entry.slug == "t3-code");
        assert_eq!(matches.next().unwrap().command, "my-t3");
        assert!(matches.next().is_none());
    }
}

fn installed(tool: &Value) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    if tool["command"] == "t3" {
        return tray_launcher::t3_desktop_available();
    }
    let binary = tool["binary"].as_str();
    let binary_found = tool["enableBinaryCheck"].as_bool() == Some(true)
        && binary.is_some_and(|name| {
            tray_launcher::binary_in_path(name)
                || name == "t3" && tray_launcher::find_binary(name).is_some()
        });
    let path_found = tool["enableCommonPathCheck"].as_bool() == Some(true)
        && tool["commonFilepaths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|file| Path::new(file).exists());
    binary_found || path_found
}

fn find_project<'a>(
    projects: &'a Value,
    target: Option<&str>,
) -> Result<Option<&'a Value>, String> {
    let Some(target) = target else {
        return Ok(None);
    };
    let list = projects.as_array().map_or(&[][..], Vec::as_slice);
    let name = target.to_lowercase();
    list.iter().find(|project| project["id"].as_str() == Some(target)).or_else(|| {
        list.iter().find(|project| project["name"].as_str().is_some_and(|value| value.to_lowercase() == name))
    }).map(Some).ok_or_else(|| format!(
        "Error: no project found matching \"{target}\"\nRun \"tlink list\" to see available projects."
    ))
}

fn list(store: &Store, kind: Kind, detected: bool, target: Option<&str>) -> Result<String, String> {
    let data = store.read()?;
    let projects = data.get("projects").unwrap_or(&Value::Null);
    let project = find_project(projects, target)?;
    let prefs = data.get("user-preferences").unwrap_or(&Value::Null);
    let project_default = project.and_then(|project| project[kind.field].as_str());
    let effective = project_default.or_else(|| prefs[kind.field].as_str());
    let entries = tool_list(&kind, prefs, detected)?;
    if entries.is_empty() {
        return Ok(if detected {
            "No installed tools detected."
        } else {
            "No tools found."
        }
        .into());
    }
    let rows = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let prefix = if effective == Some(entry.command.as_str()) {
                "* "
            } else {
                "  "
            };
            [
                index.to_string(),
                inspect_text(&format!("{prefix}{}", entry.name)),
                inspect_text(&entry.slug),
                inspect_text(&entry.command),
            ]
        })
        .collect::<Vec<_>>();
    if project.is_none() {
        return Ok(table(["(index)", "Name", "Slug", "Command"], &rows));
    }
    let rows = rows
        .into_iter()
        .zip(&entries)
        .map(|([index, name, slug, command], entry)| {
            let source = if effective != Some(entry.command.as_str()) {
                ""
            } else if project_default.is_some_and(|value| !value.is_empty()) {
                "project"
            } else {
                "global"
            };
            [index, name, slug, command, inspect_text(source)]
        })
        .collect::<Vec<_>>();
    Ok(table(
        ["(index)", "Name", "Slug", "Command", "Source"],
        &rows,
    ))
}

fn set(
    store: &Store,
    kind: Kind,
    slug: Option<&str>,
    target: Option<&str>,
    clear: bool,
) -> Result<String, String> {
    let data = store.read()?;
    let prefs = data.get("user-preferences").unwrap_or(&Value::Null);
    let project = find_project(data.get("projects").unwrap_or(&Value::Null), target)?;
    let project_name = project.and_then(|project| project["name"].as_str());
    let label = kind.label;
    if clear {
        save_default(store, &kind, project, None)?;
        return Ok(match project_name {
            Some(name) => format!("Cleared project default {label} for \"{name}\""),
            None => format!("Cleared global default {label}"),
        });
    }

    let entries = tool_list(&kind, prefs, false)?;
    if let Some(slug) = slug {
        let entry = entries.iter().find(|entry| entry.slug == slug).ok_or_else(|| {
            format!("Error: no {label} found with slug \"{slug}\"\nRun \"tlink config list {label}\" to see available slugs.")
        })?;
        save_default(store, &kind, project, Some(&entry.command))?;
        return Ok(match project_name {
            Some(name) => format!(
                "Project default {label} for \"{name}\" set to \"{}\" ({})",
                entry.name, entry.command
            ),
            None => format!(
                "Default {label} set to \"{}\" ({})",
                entry.name, entry.command
            ),
        });
    }

    let project_default = project.and_then(|project| project[kind.field].as_str());
    let effective = project_default.or_else(|| prefs[kind.field].as_str());
    println!(
        "{}",
        if project.is_some() {
            format!("Set project default {label}")
        } else {
            format!("Set default {label}")
        }
    );
    let Some(entry) = prompt(label, project_name, &entries, effective, project_default)? else {
        return Ok("Cancelled.".into());
    };
    save_default(store, &kind, project, Some(&entry.command))?;
    Ok(match project_name {
        Some(name) => format!(
            "Project default {label} for \"{name}\" set to \"{}\"",
            entry.command
        ),
        None => format!("Default {label} set to \"{}\"", entry.command),
    })
}

fn save_default(
    store: &Store,
    kind: &Kind,
    project: Option<&Value>,
    command: Option<&str>,
) -> Result<(), String> {
    store.edit(|data| {
        if let Some(project) = project {
            let projects = crate::projects(data);
            let saved = projects
                .iter_mut()
                .find(|value| value["id"] == project["id"])
                .ok_or("Project was removed before the preference could be saved")?;
            saved["updatedAt"] = json!(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
            saved[kind.field] = json!(command);
        } else {
            let prefs = data.entry("user-preferences").or_insert(Value::Null);
            if !prefs.is_object() {
                *prefs = json!({});
            }
            for (key, value) in default_preferences() {
                prefs.as_object_mut().unwrap().entry(key).or_insert(value);
            }
            prefs[kind.field] = json!(command);
            let mut ordered = default_preferences();
            ordered.extend(prefs.as_object().unwrap().clone());
            *prefs = Value::Object(ordered);
        }
        Ok(())
    })
}

fn default_preferences() -> serde_json::Map<String, Value> {
    serde_json::from_str(r#"{"locale":"en","defaultEditor":null,"defaultTerminal":null,"defaultAiTool":null,"launchOnLogin":false,"showAppIcons":false,"removeFromDiskByDefault":false,"requireProjectDeletionConfirmation":false,"hasInstalledCli":false,"customEditors":[],"customTerminals":[],"customAiTools":[],"groupingMode":"none","showRecentProjects":true}"#)
        .expect("valid defaults")
}

fn prompt<'a>(
    label: &str,
    project: Option<&str>,
    entries: &'a [Tool],
    effective: Option<&str>,
    project_default: Option<&str>,
) -> Result<Option<&'a Tool>, String> {
    if entries.is_empty() {
        return Err(format!(
            "No {label}s are available. Configure one before running this command."
        ));
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Interactive selection requires a TTY. Pass a slug explicitly instead.".into());
    }
    match project {
        Some(name) => println!("\nChoose a default {label} for \"{name}\":"),
        None => println!("\nChoose a default {label}:"),
    }
    for (index, entry) in entries.iter().enumerate() {
        let command = Some(entry.command.as_str());
        let hint = if command != effective {
            ""
        } else if command == project_default {
            " — current project default"
        } else {
            " — current default"
        };
        println!("{}. {}{hint}", index + 1, entry.name);
    }
    let length = entries.len();
    loop {
        print!("Choose 1-{length} (press Enter to cancel): ");
        io::stdout().flush().map_err(|error| error.to_string())?;
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|error| error.to_string())?;
        let answer = answer.trim();
        if answer.is_empty() {
            return Ok(None);
        }
        if let Some(entry) = answer
            .parse::<usize>()
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| entries.get(index))
        {
            return Ok(Some(entry));
        }
        println!("Please enter a number between 1 and {length}, or press Enter to cancel.");
    }
}
