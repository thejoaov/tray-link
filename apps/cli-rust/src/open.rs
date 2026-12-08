use std::path::Path;

use chrono::{SecondsFormat, Utc};
use clap::Args;
use serde_json::{Value, json};
use tray_core::storage::Store;
use tray_core::tools::{ToolKind, catalog_entries, custom_flags, generate_slug};
use tray_launcher::remote::{Destination, Transport};

use crate::TOOL_CATALOG;

#[derive(Args)]
pub struct OpenArgs {
    project: String,
    #[arg(short, long, num_args = 0..=1)]
    editor: Option<Option<String>>,
    #[arg(short, long, num_args = 0..=1)]
    terminal: Option<Option<String>>,
    #[arg(short, long, num_args = 0..=1)]
    ai: Option<Option<String>>,
}

pub fn open_project(store: &Store, args: OpenArgs) -> Result<(), String> {
    let data = store.read()?;
    let projects = data
        .get("projects")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let name = args.project.to_lowercase();
    let project = projects
        .iter()
        .find(|project| project["id"].as_str() == Some(&args.project))
        .or_else(|| projects.iter().find(|project| {
            project["name"].as_str().is_some_and(|value| value.to_lowercase() == name)
        }))
        .ok_or_else(|| format!(
            "Error: no project found matching \"{}\"\nRun \"tlink list\" to see available projects.",
            args.project,
        ))?;
    let preferences = data.get("user-preferences").unwrap_or(&Value::Null);
    let path = Path::new(project["path"].as_str().ok_or("Project path is missing")?);
    let project_name = project["name"].as_str().unwrap_or("undefined");
    let default_terminal = project_command(project, preferences, "defaultTerminal").unwrap_or(
        match std::env::consts::OS {
            "macos" => "open -a Terminal",
            "windows" => "cmd.exe",
            _ => "gnome-terminal",
        },
    );
    if !project["remote"].is_null() {
        return open_remote(
            store,
            project,
            preferences,
            project_name,
            default_terminal,
            args,
        );
    }
    let open_both = args.editor.is_none() && args.terminal.is_none() && args.ai.is_none();
    let mut last_used = None;
    let mut errors = Vec::new();

    if open_both || args.editor.is_some() {
        let default = project_command(project, preferences, "defaultEditor").unwrap_or("code");
        let (command, flags) = resolve_command(
            ToolKind::Editor,
            "editor",
            args.editor.flatten().as_deref(),
            &preferences["customEditors"],
            default,
        )?;
        if tray_launcher::open_project(path, &command, &flags, true) {
            println!("Opened \"{project_name}\" in editor ({command})");
            last_used = Some(("editor", command));
        } else {
            errors.push(format!("Editor error: could not run {command}"));
        }
    }

    if open_both || args.terminal.is_some() {
        let (command, flags) = resolve_command(
            ToolKind::Terminal,
            "terminal",
            args.terminal.flatten().as_deref(),
            &preferences["customTerminals"],
            default_terminal,
        )?;
        if tray_launcher::open_terminal(path, &command, &flags) {
            println!("Opened \"{project_name}\" in terminal ({command})");
            last_used = Some(("terminal", command));
        } else {
            errors.push(format!("Terminal error: could not run {command}"));
        }
    }

    if let Some(slug) = args.ai {
        let default = project_command(project, preferences, "defaultAiTool");
        if slug.is_none() && default.is_none() {
            return Err("Error: no default AI tool configured.\nSet a default AI tool in Tray Link settings or pass a slug with --ai <slug>.".into());
        }
        let (command, flags) = resolve_command(
            ToolKind::Ai,
            "ai",
            slug.as_deref(),
            &preferences["customAiTools"],
            default.unwrap_or_default(),
        )?;
        if tray_launcher::open_terminal_with_command(path, default_terminal, &command, &flags) {
            if tray_launcher::is_t3_desktop_command(&command) {
                println!("Opened \"{project_name}\" in T3 Code");
            } else {
                println!("Opened \"{project_name}\" in AI tool ({command}) via {default_terminal}");
            }
            last_used = Some(("aiTool", command));
        } else {
            errors.push(format!("AI tool error: could not run {command}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    if let Some((kind, command)) = last_used {
        record_launch(store, project, kind, &command)?;
    }
    Ok(())
}

fn open_remote(
    store: &Store,
    project: &Value,
    preferences: &Value,
    name: &str,
    default_terminal: &str,
    args: OpenArgs,
) -> Result<(), String> {
    if args.ai.is_some() {
        return Err("Remote projects support editor and terminal launches.".into());
    }
    if let Some(Some(editor)) = &args.editor
        && !matches!(editor.as_str(), "code" | "visual-studio-code")
    {
        return Err("Remote projects use Visual Studio Code as the editor.".into());
    }
    let remote = &project["remote"];
    let destination = Destination::new(
        remote["transport"].as_str().unwrap_or_default(),
        remote["target"].as_str().unwrap_or_default(),
        remote["path"].as_str().unwrap_or_default(),
    )
    .map_err(|_| "Invalid remote project destination.")?;
    if destination.transport == Transport::Wsl && !cfg!(windows) {
        return Err("WSL projects require Windows.".into());
    }
    let open_both = args.editor.is_none() && args.terminal.is_none();
    let mut last = None;
    let mut errors = Vec::new();
    if open_both || args.editor.is_some() {
        match destination.open_editor() {
            Ok(()) => {
                println!("Opened \"{name}\" in VS Code");
                last = Some(("editor", "code"));
            }
            Err(_) => {
                errors.push("Could not open VS Code. Check the installation and remote extension.")
            }
        }
    }
    if open_both || args.terminal.is_some() {
        let (preference, _) = resolve_command(
            ToolKind::Terminal,
            "terminal",
            args.terminal.flatten().as_deref(),
            &preferences["customTerminals"],
            default_terminal,
        )?;
        match destination.open_terminal(&preference) {
            Ok(()) => {
                println!("Opened remote terminal for \"{name}\"");
                let command = match destination.transport {
                    Transport::Ssh => "ssh",
                    Transport::Wsl => "wsl",
                };
                last = Some(("terminal", command));
            }
            Err("remoteClientUnavailable") => errors.push("The SSH or WSL client was not found."),
            Err(_) => errors.push("Could not open a terminal for this connection."),
        }
    }
    if let Some((kind, command)) = last {
        record_launch(store, project, kind, command)?;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn record_launch(store: &Store, project: &Value, kind: &str, command: &str) -> Result<(), String> {
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    store.update(|data| {
        let projects = crate::projects(data);
        if let Some(saved) = projects
            .iter_mut()
            .find(|saved| saved["id"] == project["id"] && saved["path"] == project["path"])
        {
            saved["lastOpenedAt"] = json!(now);
            saved["lastOpenedTool"] = json!({"type": kind, "command": command});
            saved["updatedAt"] = json!(now);
        }
    })
}

fn project_command<'a>(project: &'a Value, preferences: &'a Value, field: &str) -> Option<&'a str> {
    project[field]
        .as_str()
        .or_else(|| preferences[field].as_str())
}

fn resolve_command(
    kind: ToolKind,
    label: &str,
    slug: Option<&str>,
    custom: &Value,
    default: &str,
) -> Result<(String, String), String> {
    let Some(slug) = slug else {
        return Ok((default.into(), custom_flags(custom, default).into()));
    };
    let built_in = catalog_entries(TOOL_CATALOG, kind)?;
    if let Some(resolved) = custom
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .chain(&built_in)
        .find_map(|tool| {
            let command = tool["command"]
                .as_str()
                .filter(|command| !command.is_empty())?;
            let name = tool["name"].as_str()?;
            (generate_slug(name) == slug).then(|| {
                (
                    command.into(),
                    tool["flags"].as_str().unwrap_or_default().into(),
                )
            })
        })
    {
        return Ok(resolved);
    }
    let display = if label == "ai" { "AI tool" } else { label };
    Err(format!(
        "Error: no {display} found with slug \"{slug}\"\nRun \"tlink config list {label}\" to see available slugs."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_legacy_tool_uses_its_own_flags_when_commands_match() {
        let custom = json!([
            {"name": "Earlier editor", "command": "example", "flags": "--earlier"},
            {"name": "Later editor", "command": "example", "flags": "--later"},
        ]);
        let resolved = resolve_command(
            ToolKind::Editor,
            "editor",
            Some("earlier-editor"),
            &custom,
            "example",
        )
        .unwrap();
        assert_eq!(resolved, ("example".into(), "--earlier".into()));
    }

    #[test]
    fn a_named_custom_tool_takes_precedence_over_the_catalog() {
        let custom = json!([
            {"name": "T3 Code", "command": "my-t3", "flags": "--mode=desktop"},
            {"name": "T3 Code", "command": "new-t3", "flags": "--log-level all"},
        ]);
        let resolved = resolve_command(ToolKind::Ai, "ai", Some("t3-code"), &custom, "t3").unwrap();
        assert_eq!(resolved, ("new-t3".into(), "--log-level all".into()));
    }
}
