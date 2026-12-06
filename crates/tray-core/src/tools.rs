use serde_json::Value;

pub const BUILT_IN_CATALOG: &str = include_str!("../assets/supported-tool-catalog.json");

#[derive(Clone, Copy)]
pub enum ToolKind {
    Editor,
    Terminal,
    Ai,
}

pub fn custom_tool<'a>(tools: &'a Value, command: &str) -> Option<&'a Value> {
    tools
        .as_array()?
        .iter()
        .rev()
        .find(|tool| tool["command"].as_str() == Some(command))
}

pub fn custom_flags<'a>(tools: &'a Value, command: &str) -> &'a str {
    custom_tool(tools, command)
        .and_then(|tool| tool["flags"].as_str())
        .unwrap_or_default()
}

pub fn catalog_entries(source: &str, kind: ToolKind) -> Result<Vec<Value>, String> {
    let key = match kind {
        ToolKind::Editor => "editors",
        ToolKind::Terminal => "terminals",
        ToolKind::Ai => "aiTools",
    };
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        value => value,
    };
    let mut catalog: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    match catalog[key][platform].take() {
        Value::Array(entries) => Ok(entries),
        _ => Ok(Vec::new()),
    }
}

pub fn generate_slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut pending_separator = false;
    for character in name.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            if pending_separator {
                slug.push('-');
            }
            slug.push(character);
            pending_separator = false;
        } else {
            pending_separator = !slug.is_empty();
        }
    }
    slug
}
