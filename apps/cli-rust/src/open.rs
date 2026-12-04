use std::path::Path;

use chrono::{SecondsFormat, Utc};
use clap::Args;
use serde_json::{Value, json};
use tray_core::storage::Store;
use tray_core::tools::{ToolKind, catalog_entries, generate_slug};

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
    let open_both = args.editor.is_none() && args.terminal.is_none() && args.ai.is_none();
    let mut last_used = None;
    let mut errors = Vec::new();

    if open_both || args.editor.is_some() {
        let default = project_command(project, preferences, "defaultEditor").unwrap_or("code");
        let command = resolve_command(
            ToolKind::Editor,
            "editor",
            args.editor.flatten().as_deref(),
            &preferences["customEditors"],
            default,
        )?;
        if tray_launcher::open_project(path, &command, true) {
            println!("Opened \"{project_name}\" in editor ({command})");
            last_used = Some(("editor", command));
        } else {
            errors.push(format!("Editor error: could not run {command}"));
        }
    }

    if open_both || args.terminal.is_some() {
        let command = resolve_command(
            ToolKind::Terminal,
            "terminal",
            args.terminal.flatten().as_deref(),
            &preferences["customTerminals"],
            default_terminal,
        )?;
        if tray_launcher::open_project(path, &command, false) {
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
        let command = resolve_command(
            ToolKind::Ai,
            "ai",
            slug.as_deref(),
            &preferences["customAiTools"],
            default.unwrap_or_default(),
        )?;
        if tray_launcher::open_terminal_with_command(path, default_terminal, &command) {
            println!("Opened \"{project_name}\" in AI tool ({command}) via {default_terminal}");
            last_used = Some(("aiTool", command));
        } else {
            errors.push(format!("AI tool error: could not run {command}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    if let Some((kind, command)) = last_used {
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        store.update(|data| {
            let projects = crate::projects(data);
            if let Some(saved) = projects
                .iter_mut()
                .find(|saved| saved["id"] == project["id"])
            {
                saved["lastOpenedAt"] = json!(now);
                saved["lastOpenedTool"] = json!({"type": kind, "command": command});
                saved["updatedAt"] = json!(now);
            }
        })?;
    }
    Ok(())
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
) -> Result<String, String> {
    let Some(slug) = slug else {
        return Ok(default.into());
    };
    let built_in = catalog_entries(TOOL_CATALOG, kind)?;
    if let Some(command) = built_in
        .iter()
        .chain(custom.as_array().into_iter().flatten())
        .find_map(|tool| {
            let command = tool["command"]
                .as_str()
                .filter(|command| !command.is_empty())?;
            let name = tool["name"].as_str()?;
            (generate_slug(name) == slug).then_some(command)
        })
    {
        return Ok(command.into());
    }
    let display = if label == "ai" { "AI tool" } else { label };
    Err(format!(
        "Error: no {display} found with slug \"{slug}\"\nRun \"tlink config list {label}\" to see available slugs."
    ))
}
