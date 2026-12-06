use serde_json::Value;
use tray_core::storage::Store;
use unicode_width::UnicodeWidthStr;

use tray_core::tools::{ToolKind, catalog_entries, generate_slug};

use crate::TOOL_CATALOG;

pub fn list_projects(store: &Store) -> Result<String, String> {
    let data = store.read()?;
    let Some(projects) = data
        .get("projects")
        .and_then(Value::as_array)
        .filter(|list| !list.is_empty())
    else {
        return Ok("No projects registered.".into());
    };
    let preferences = data.get("user-preferences").unwrap_or(&Value::Null);
    let editors = catalog_entries(TOOL_CATALOG, ToolKind::Editor)?;
    let terminals = catalog_entries(TOOL_CATALOG, ToolKind::Terminal)?;
    let rows = projects
        .iter()
        .enumerate()
        .map(|(index, project)| {
            let (editor, terminal) = if project["remote"].is_null() {
                (
                    tool_column(
                        project,
                        "defaultEditor",
                        &editors,
                        &preferences["customEditors"],
                    ),
                    tool_column(
                        project,
                        "defaultTerminal",
                        &terminals,
                        &preferences["customTerminals"],
                    ),
                )
            } else {
                let transport = if project["remote"]["transport"] == "wsl" {
                    "WSL"
                } else {
                    "SSH"
                };
                ("VS Code".into(), transport.into())
            };
            [
                index.to_string(),
                display_field(project.get("name")),
                display_field(project.get("path")),
                inspect_text(if project["isFavorite"].as_bool().unwrap_or(false) {
                    "Yes"
                } else {
                    "No"
                }),
                inspect_text(&editor),
                inspect_text(&terminal),
            ]
        })
        .collect::<Vec<_>>();

    Ok(table(
        ["(index)", "Name", "Path", "Favorite", "Editor", "Terminal"],
        &rows,
    ))
}

fn tool_column(project: &Value, key: &str, built_in: &[Value], custom: &Value) -> String {
    let Some(command) = project[key].as_str().filter(|command| !command.is_empty()) else {
        return "global".into();
    };
    let tools = built_in
        .iter()
        .chain(custom.as_array().into_iter().flatten());
    let name = tools
        .filter(|tool| tool["command"].as_str() == Some(command))
        .find_map(|tool| tool["name"].as_str());
    let slug = name.map(generate_slug).unwrap_or_else(|| command.into());
    format!("{slug} *")
}

fn display_field(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => inspect_text(text),
        Some(other) => other.to_string(),
        None => "undefined".into(),
    }
}

pub fn inspect_text(text: &str) -> String {
    let quote = if !text.contains('\'') {
        '\''
    } else if !text.contains('"') {
        '"'
    } else if !text.contains('`') && !text.contains("${") {
        '`'
    } else {
        '\''
    };

    let mut output = String::from(quote);
    for character in text.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if c == quote => {
                output.push('\\');
                output.push(c);
            }
            c => output.push(c),
        }
    }
    output.push(quote);
    output
}

pub fn table<const N: usize>(header: [&str; N], rows: &[[String; N]]) -> String {
    let mut widths = header.map(UnicodeWidthStr::width);
    for row in rows {
        for (cell, width) in row.iter().zip(&mut widths) {
            *width = (*width).max(cell.as_str().width());
        }
    }

    let rule = |left, joint: &str, right| {
        let columns = widths.map(|width| "─".repeat(width + 2));
        format!("{left}{}{right}", columns.join(joint))
    };
    let line = |cells: [&str; N]| {
        let columns = std::array::from_fn::<_, N, _>(|index| {
            let cell = cells[index];
            format!(" {cell}{} ", " ".repeat(widths[index] - cell.width()))
        });
        format!("│{}│", columns.join("│"))
    };
    let mut lines = vec![rule("┌", "┬", "┐"), line(header), rule("├", "┼", "┤")];
    lines.extend(
        rows.iter()
            .map(|row| line(row.each_ref().map(String::as_str))),
    );
    lines.push(rule("└", "┴", "┘"));
    lines.join("\n")
}
