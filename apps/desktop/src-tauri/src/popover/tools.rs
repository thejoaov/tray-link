use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value};
use tray_core::storage::Store;
use tray_core::tools::{BUILT_IN_CATALOG as BUNDLED, ToolKind, catalog_entries};

use crate::icons;

pub const CATALOG_KEY: &str = "supported-tool-catalog-cache-v1";

static ICONS: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);
static DISCOVERY: Mutex<Option<Discovery>> = Mutex::new(None);

struct Discovery {
    checked_at: Instant,
    catalog: Option<String>,
    entries: [Vec<Value>; 3],
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Editor,
    Terminal,
    AiTool,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Editor, Kind::Terminal, Kind::AiTool];

    pub fn value(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Terminal => "terminal",
            Self::AiTool => "aiTool",
        }
    }

    pub fn preference(self) -> &'static str {
        match self {
            Self::Editor => "defaultEditor",
            Self::Terminal => "defaultTerminal",
            Self::AiTool => "defaultAiTool",
        }
    }

    pub fn custom_key(self) -> &'static str {
        match self {
            Self::Editor => "customEditors",
            Self::Terminal => "customTerminals",
            Self::AiTool => "customAiTools",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Editor => "openWithEditor",
            Self::Terminal => "openWithTerminal",
            Self::AiTool => "openWithAiTool",
        }
    }

    pub fn error(self) -> &'static str {
        match self {
            Self::Editor => "invalidEditor",
            Self::Terminal => "invalidTerminal",
            Self::AiTool => "invalidAiTool",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Editor => "code-slash-outline",
            Self::Terminal => "terminal-outline",
            Self::AiTool => "sparkles-outline",
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    pub fn from_saved(value: &str) -> Self {
        match value {
            "terminal" => Self::Terminal,
            "aiTool" => Self::AiTool,
            _ => Self::Editor,
        }
    }
}

#[derive(Clone)]
pub struct Tool {
    pub name: String,
    pub command: String,
    pub artwork: Option<String>,
}

pub struct Tools([Vec<Tool>; 3]);

impl Tools {
    pub fn read(config: &Map<String, Value>, prefs: &Value, artwork: bool) -> Self {
        let cached = config
            .get(CATALOG_KEY)
            .filter(|data| data.is_object())
            .map(Value::to_string);
        let mut discovery = DISCOVERY.lock().unwrap_or_else(|error| error.into_inner());
        let discovery = match discovery.as_mut() {
            Some(previous)
                if previous.catalog == cached
                    && previous.checked_at.elapsed() < Duration::from_secs(30) =>
            {
                previous
            }
            _ => discovery.insert(Discovery {
                checked_at: Instant::now(),
                entries: Kind::ALL.map(|kind| detect(kind, cached.as_deref())),
                catalog: cached,
            }),
        };
        Self(
            Kind::ALL
                .map(|kind| build_options(prefs, kind, &discovery.entries[kind.index()], artwork)),
        )
    }

    pub fn list(&self, kind: Kind) -> &[Tool] {
        &self.0[kind.index()]
    }

    pub fn global<'a>(&'a self, prefs: &'a Value, kind: Kind) -> Option<&'a str> {
        prefs[kind.preference()]
            .as_str()
            .or_else(|| self.list(kind).first().map(|tool| tool.command.as_str()))
            .or(match kind {
                Kind::Editor => Some("code"),
                Kind::Terminal => Some("open -a Terminal"),
                Kind::AiTool => None,
            })
    }

    pub fn selected<'a>(
        &'a self,
        prefs: &'a Value,
        project: &'a Value,
        kind: Kind,
    ) -> Option<&'a str> {
        project[kind.preference()]
            .as_str()
            .or_else(|| self.global(prefs, kind))
    }

    pub fn option(&self, kind: Kind, command: &str) -> Option<&Tool> {
        self.list(kind).iter().find(|tool| tool.command == command)
    }
}

fn detect(kind: Kind, cached: Option<&str>) -> Vec<Value> {
    catalog_definitions(kind, cached)
        .into_iter()
        .filter(|definition| {
            #[cfg(any(windows, target_os = "macos"))]
            if matches!(kind, Kind::AiTool) && definition["command"] == "t3" {
                return tray_launcher::t3_desktop_available();
            }
            definition["command"].is_string()
                && (definition["alwaysAvailable"].as_bool() == Some(true)
                    || definition["binary"]
                        .as_str()
                        .is_some_and(|name| tray_launcher::find_binary(name).is_some())
                    || installation_paths(definition).any(|path| path.exists()))
        })
        .collect()
}

fn catalog_definitions(kind: Kind, cached: Option<&str>) -> Vec<Value> {
    let catalog_kind = match kind {
        Kind::Editor => ToolKind::Editor,
        Kind::Terminal => ToolKind::Terminal,
        Kind::AiTool => ToolKind::Ai,
    };
    let cached = cached
        .and_then(|cache| catalog_entries(cache, catalog_kind).ok())
        .filter(|entries| !entries.is_empty());
    let mut entries =
        cached.unwrap_or_else(|| catalog_entries(BUNDLED, catalog_kind).unwrap_or_default());
    if matches!(kind, Kind::AiTool) && !entries.iter().any(|tool| tool["binary"] == "t3") {
        entries.extend(
            catalog_entries(BUNDLED, catalog_kind)
                .unwrap_or_default()
                .into_iter()
                .filter(|tool| tool["binary"] == "t3"),
        );
    }
    entries
}

fn installation_paths(definition: &Value) -> impl Iterator<Item = PathBuf> {
    definition["commonFilepaths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|path| {
            #[cfg(windows)]
            if path.contains("%USERNAME%")
                && let Ok(name) = std::env::var("USERNAME")
            {
                return PathBuf::from(path.replace("%USERNAME%", &name));
            }
            PathBuf::from(path)
        })
}

fn builtin_artwork(definition: &Value) -> Option<String> {
    if let Some(icon) =
        installation_paths(definition).find_map(|path| path.to_str().and_then(read_icon))
    {
        return Some(icon);
    }
    #[cfg(target_os = "linux")]
    {
        definition["iconBasenames"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(definition["binary"].as_str())
            .find_map(icons::theme_icon)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn build_options(prefs: &Value, kind: Kind, built_in: &[Value], artwork: bool) -> Vec<Tool> {
    let mut tools = Vec::new();
    for definition in built_in {
        let (Some(name), Some(command)) =
            (definition["name"].as_str(), definition["command"].as_str())
        else {
            continue;
        };
        let artwork = artwork.then(|| builtin_artwork(definition)).flatten();
        insert_tool(
            &mut tools,
            Tool {
                name: name.into(),
                command: command.into(),
                artwork,
            },
        );
    }
    for entry in prefs[kind.custom_key()].as_array().into_iter().flatten() {
        let (Some(name), Some(command)) = (entry["name"].as_str(), entry["command"].as_str())
        else {
            continue;
        };
        let artwork = if artwork {
            entry["iconPath"].as_str().and_then(read_icon)
        } else {
            None
        };
        insert_tool(
            &mut tools,
            Tool {
                name: name.into(),
                command: command.into(),
                artwork,
            },
        );
    }
    tools
}

fn read_icon(source: &str) -> Option<String> {
    if source.starts_with("data:image/png;base64,")
        || source.starts_with("data:image/x-icon;base64,")
    {
        return Some(source.into());
    }
    let path = tauri::Url::parse(source)
        .ok()
        .and_then(|url| url.to_file_path().ok())
        .unwrap_or_else(|| Path::new(source).to_path_buf());
    let key = path.to_string_lossy().into_owned();
    let mut cache = ICONS.lock().ok()?;
    cache
        .entry(key)
        .or_insert_with(|| icons::data_url(&path))
        .clone()
}

fn insert_tool(tools: &mut Vec<Tool>, tool: Tool) {
    if let Some(existing) = tools.iter_mut().find(|entry| entry.command == tool.command) {
        *existing = tool;
    } else {
        tools.push(tool);
    }
}

pub fn reload(store: &Store, catalog: Option<Value>) -> Result<(), String> {
    if let Some(catalog) = catalog.filter(valid_catalog) {
        store.update(|config| {
            config.insert(CATALOG_KEY.into(), catalog);
        })?;
    }
    let mut discovery = DISCOVERY.lock().map_err(|error| error.to_string())?;
    *discovery = None;
    Ok(())
}

pub fn valid_catalog(catalog: &Value) -> bool {
    ["editors", "terminals", "aiTools"].into_iter().all(|kind| {
        ["darwin", "linux", "win32"].into_iter().all(|platform| {
            catalog[kind][platform].as_array().is_some_and(|entries| {
                entries.iter().all(|entry| {
                    entry["name"].as_str().is_some_and(|name| !name.is_empty())
                        && ["binary", "command"].into_iter().all(|key| {
                            entry.get(key).is_some_and(|value| {
                                value.is_null()
                                    || value.as_str().is_some_and(|value| !value.is_empty())
                            })
                        })
                        && ["commonFilepaths", "iconBasenames"].into_iter().all(|key| {
                            entry[key]
                                .as_array()
                                .is_some_and(|values| values.iter().all(Value::is_string))
                        })
                        && [
                            "alwaysAvailable",
                            "enableBinaryCheck",
                            "enableCommonPathCheck",
                        ]
                        .into_iter()
                        .all(|key| entry[key].is_boolean())
                })
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_t3_with_an_older_cached_catalog() {
        assert!(valid_catalog(&serde_json::from_str(BUNDLED).unwrap()));
        let cache = serde_json::json!({
            "aiTools": {
                "darwin": [{"command": "cached"}],
                "linux": [{"command": "cached"}],
                "win32": [{"command": "cached"}],
            }
        })
        .to_string();
        let entries = catalog_definitions(Kind::AiTool, Some(&cache));
        assert_eq!(entries[0]["command"], "cached");
        assert_eq!(entries[1]["command"], "t3");
        assert_eq!(entries[1]["name"], "T3 Code");
        assert_eq!(entries.len(), 2);
    }
}
