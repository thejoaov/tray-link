use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use maud::{Markup, html};
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use tauri::WebviewWindow;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;
use tray_core::storage::Store;
#[cfg(target_os = "linux")]
use tray_core::tools::custom_tool;

use crate::local_views::{self, PREFERENCES, text};

const ICON_EXTENSIONS: &[&str] = &[
    "app", "exe", "appimage", "desktop", "png", "ico", "icns", "apk", "ipa", "tar", "gzip",
];

#[derive(Clone, Copy)]
pub enum ToolKind {
    Editor,
    Terminal,
    Ai,
}

impl ToolKind {
    #[cfg(any(target_os = "linux", test))]
    pub fn from_window(label: &str) -> Option<Self> {
        let label = match label.split_once("-edit-") {
            Some((kind, suffix))
                if suffix.len() == 16 && u64::from_str_radix(suffix, 16).is_ok() =>
            {
                kind
            }
            Some(_) => return None,
            None => label,
        };
        match label {
            "custom-editor" => Some(Self::Editor),
            "custom-terminal" => Some(Self::Terminal),
            "custom-ai-tool" => Some(Self::Ai),
            _ => None,
        }
    }

    fn fields(self) -> FormFields {
        match self {
            Self::Editor => FormFields {
                key: "customEditors",
                title: "addCustomEditor",
                heading: "customEditor",
                save: "saveCustomEditor",
                examples: ["Cursor", "cursor", "cursor", "/Applications/Cursor.app"],
            },
            Self::Terminal => FormFields {
                key: "customTerminals",
                title: "addCustomTerminal",
                heading: "customTerminal",
                save: "saveCustomTerminal",
                examples: ["Warp", "warp", "open -a Warp", "/Applications/Warp.app"],
            },
            Self::Ai => FormFields {
                key: "customAiTools",
                title: "addCustomAiTool",
                heading: "customAiTool",
                save: "saveCustomAiTool",
                examples: [
                    "Claude Code",
                    "claude",
                    "claude",
                    "/Applications/Claude.app",
                ],
            },
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn custom_key(self) -> &'static str {
        self.fields().key
    }

    fn preference(self) -> &'static str {
        match self {
            Self::Editor => "defaultEditor",
            Self::Terminal => "defaultTerminal",
            Self::Ai => "defaultAiTool",
        }
    }

    fn recent_kind(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Terminal => "terminal",
            Self::Ai => "aiTool",
        }
    }
}

#[allow(dead_code)]
struct FormFields {
    key: &'static str,
    title: &'static str,
    heading: &'static str,
    save: &'static str,
    examples: [&'static str; 4],
}

#[allow(dead_code)]
fn window_label(kind: ToolKind, command: Option<&str>) -> String {
    let base = match kind {
        ToolKind::Editor => "custom-editor",
        ToolKind::Terminal => "custom-terminal",
        ToolKind::Ai => "custom-ai-tool",
    };
    if let Some(command) = command {
        let mut hasher = DefaultHasher::new();
        command.hash(&mut hasher);
        format!("{base}-edit-{:016x}", hasher.finish())
    } else {
        base.to_owned()
    }
}

pub fn open(app: &AppHandle, kind: ToolKind, command: Option<&str>) -> Result<(), String> {
    #[cfg(any(target_os = "macos", windows))]
    {
        crate::system_ui::forms::tool(app, kind, command)
    }
    #[cfg(target_os = "linux")]
    {
        let label = window_label(kind, command);
        let config = app.state::<Store>().read()?;
        let prefs = config.get(PREFERENCES);
        let locale = local_views::locale(prefs);
        let existing = command
            .map(|command| {
                prefs
                    .and_then(|prefs| custom_tool(&prefs[kind.fields().key], command))
                    .ok_or_else(|| text(locale, "customToolUnavailable").to_owned())
            })
            .transpose()?;
        let title = tool_form_title(kind, locale, existing);
        local_views::open(
            app,
            &label,
            &title,
            (480.0, 516.0),
            None,
            render(kind, locale, existing),
        )?
        .set_focus()
        .map_err(|error| error.to_string())
    }
}

fn current_locale(store: &Store) -> &'static str {
    let preferences = store.read().ok();
    local_views::locale(preferences.as_ref().and_then(|data| data.get(PREFERENCES)))
}

#[allow(dead_code)]
fn tool_form_title(kind: ToolKind, locale: &str, existing: Option<&Value>) -> String {
    if let Some(name) = existing.and_then(|entry| entry["name"].as_str()) {
        format!("{} · {name}", text(locale, "editCustomTool"))
    } else {
        text(locale, kind.fields().title).into()
    }
}

#[allow(dead_code)]
fn render(kind: ToolKind, locale: &str, existing: Option<&Value>) -> Markup {
    let fields = kind.fields();
    let value = |name: &str| {
        existing
            .and_then(|entry| entry[name].as_str())
            .unwrap_or_default()
    };
    let icon_placeholder = if value("iconPath").is_empty() {
        fields.examples[3]
    } else {
        text(locale, "keepCustomToolIcon")
    };
    let content = html! {
    form id="custom-tool" novalidate {
        h1 { (text(locale, fields.heading)) }
        @if let Some(entry) = existing {
            input type="hidden" name="originalCommand" value=(entry["command"].as_str().unwrap_or_default());
        }
        @for ((name, label), example) in [
            ("name", "name"),
            ("binary", "binary"),
            ("command", "openCommandTemplate"),
        ].into_iter().zip(&fields.examples[..3]) {
            label for=(name) { (text(locale, label)) }
            input id=(name) name=(name) type="text" value=(value(name))
                aria-describedby=(format!("{name}-example")) autocomplete="off" spellcheck="false";
            small id=(format!("{name}-example")) class="field-help" {
                (crate::settings::view::text(locale, "toolExample")) " · " (example)
            }
        }
        label for="flags" { (text(locale, "toolFlags")) }
        input id="flags" name="flags" type="text" value=(value("flags"))
            placeholder="--mode=desktop --log-level all" aria-describedby="tool-flags-hint" autocomplete="off" spellcheck="false";
        p id="tool-flags-hint" { (text(locale, "toolFlagsHint")) }
        label for="iconSource" { (text(locale, "appIconSource")) }
        div class="icon-source" {
            input id="iconSource" name="iconSource" type="text" aria-describedby="icon-source-hint" autocomplete="off" spellcheck="false";
            button id="choose-icon" type="button" { (text(locale, "chooseAppIcon")) }
        }
        small id="icon-source-hint" class="field-help" { (icon_placeholder) }
        p id="tool-form-error" role="alert" hidden {}
        div class="tool-form-actions" {
            button id="cancel-tool" type="button" { (text(locale, "cancel")) }
            button id="save-tool" type="submit" { (text(locale, fields.save)) }
        }
    }
    };
    local_views::document(
        locale,
        &tool_form_title(kind, locale, existing),
        "./tool-form.css",
        "./tool-form.js",
        content,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDraft {
    pub(crate) name: String,
    pub(crate) binary: String,
    pub(crate) command: String,
    pub(crate) icon_source: String,
    #[serde(default)]
    flags: String,
    pub(crate) original_command: Option<String>,
}

impl ToolDraft {
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) fn new(
        name: String,
        binary: String,
        command: String,
        icon_source: String,
        flags: String,
        original_command: Option<String>,
    ) -> Self {
        Self {
            name,
            binary,
            command,
            icon_source,
            flags,
            original_command,
        }
    }
}

#[derive(Debug)]
enum SaveError {
    Missing(&'static str),
    InvalidIcon,
    InvalidFlags,
    Storage(String),
}

fn save(store: &Store, kind: ToolKind, draft: ToolDraft, id: &str) -> Result<(), SaveError> {
    for (value, error) in [
        (&draft.name, "customToolNameRequired"),
        (&draft.binary, "customToolBinaryRequired"),
        (&draft.command, "customToolCommandRequired"),
    ] {
        if value.trim().is_empty() {
            return Err(SaveError::Missing(error));
        }
    }
    let icon_source = draft.icon_source.trim();
    if tray_launcher::parse_flags(&draft.flags).is_none() {
        return Err(SaveError::InvalidFlags);
    }
    let icon = if icon_source.is_empty() {
        None
    } else {
        Some(crate::icons::data_url(Path::new(icon_source)).ok_or(SaveError::InvalidIcon)?)
    };
    store
        .edit(|data| {
            let preferences = data
                .entry(PREFERENCES)
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or("Invalid user preferences")?;
            let list = preferences
                .entry(kind.fields().key)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or("Invalid custom tools list")?;
            if draft.original_command.as_deref() != Some(draft.command.as_str())
                && list.iter().any(|entry| entry["command"] == draft.command)
            {
                return Err("duplicateCustomToolCommand".into());
            }
            let record = json!({
                "name": draft.name,
                "binary": draft.binary,
                "command": draft.command,
                "flags": draft.flags,
            });
            if let Some(original) = &draft.original_command {
                let saved = list
                    .iter_mut()
                    .rev()
                    .find(|entry| entry["command"].as_str() == Some(original.as_str()))
                    .and_then(Value::as_object_mut)
                    .ok_or("customToolUnavailable")?;
                saved.extend(record.as_object().unwrap().clone());
                if let Some(icon) = icon {
                    saved.insert("iconPath".into(), json!(icon));
                }
                if *original != draft.command {
                    let preference = kind.preference();
                    if preferences.get(preference).and_then(Value::as_str)
                        == Some(original.as_str())
                    {
                        preferences.insert(preference.into(), json!(draft.command));
                    }
                    for project in data
                        .get_mut("projects")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        if project[preference].as_str() == Some(original.as_str()) {
                            project[preference] = json!(draft.command);
                        }
                        if let Some(recent) = project.get_mut("lastOpenedTool")
                            && recent["type"] == kind.recent_kind()
                            && recent["command"].as_str() == Some(original.as_str())
                        {
                            recent["command"] = json!(draft.command);
                        }
                    }
                }
            } else {
                let mut record = record;
                record["id"] = json!(id);
                record["iconPath"] = json!(icon);
                list.push(record);
            }
            Ok(())
        })
        .map_err(SaveError::Storage)
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_pick_icon(app: &AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("Apps", ICON_EXTENSIONS)
        .blocking_pick_file()
        .map(|path| path.to_string())
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn native_save(app: &AppHandle, kind: ToolKind, draft: ToolDraft) -> Result<(), String> {
    let store = app.state::<Store>();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    if let Err(error) = save(&store, kind, draft, &now.as_millis().to_string()) {
        let locale = current_locale(&store);
        return Err(match error {
            SaveError::Missing(field) => text(locale, field).to_owned(),
            SaveError::InvalidIcon => text(locale, "invalidAppIcon").to_owned(),
            SaveError::InvalidFlags => text(locale, "invalidToolFlags").to_owned(),
            SaveError::Storage(error) => match error.as_str() {
                "duplicateCustomToolCommand" | "customToolUnavailable" => {
                    text(locale, &error).to_owned()
                }
                _ => error,
            },
        });
    }
    app.emit("preferencesChanged", ())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn choose_tool_icon(webview: WebviewWindow) -> Result<Option<String>, String> {
    ToolKind::from_window(webview.label()).ok_or("Not a custom tool window")?;
    Ok(webview
        .dialog()
        .file()
        .set_parent(&webview)
        .add_filter("Apps", ICON_EXTENSIONS)
        .blocking_pick_file()
        .map(|path| path.to_string()))
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub fn cancel_custom_tool(webview: WebviewWindow) -> Result<(), String> {
    ToolKind::from_window(webview.label()).ok_or("Not a custom tool window")?;
    webview.close().map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn save_custom_tool(webview: WebviewWindow, draft: ToolDraft) -> Result<(), String> {
    let kind = ToolKind::from_window(webview.label()).ok_or("Not a custom tool window")?;
    let app = webview.app_handle();
    let store = app.state::<Store>();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    if let Err(error) = save(&store, kind, draft, &now.as_millis().to_string()) {
        let locale = current_locale(&store);
        return Err(match error {
            SaveError::Missing(field) => text(locale, field).to_owned(),
            SaveError::InvalidIcon => text(locale, "invalidAppIcon").to_owned(),
            SaveError::InvalidFlags => text(locale, "invalidToolFlags").to_owned(),
            SaveError::Storage(error) => match error.as_str() {
                "duplicateCustomToolCommand" | "customToolUnavailable" => {
                    text(locale, &error).to_owned()
                }
                _ => error,
            },
        });
    }

    if let Err(error) = app.emit("preferencesChanged", ()) {
        eprintln!("Could not notify windows of the preferences change: {error}");
    }
    webview.destroy().map_err(|error| error.to_string())?;
    if let Some(settings) = app.get_webview_window("settings") {
        let _ = settings.set_focus();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn draft(name: &str, icon_source: &str) -> ToolDraft {
        ToolDraft {
            name: name.into(),
            binary: "example-cli".into(),
            command: "example-cli --new".into(),
            icon_source: icon_source.into(),
            flags: r#"--mode=desktop --log-level all --completions="fish""#.into(),
            original_command: None,
        }
    }

    #[test]
    fn saves_each_tool_in_its_own_list_and_preserves_other_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|data| {
                data.insert(
                    PREFERENCES.into(),
                    json!({"locale": "pt", "defaultTerminal": "warp", "customEditors": [{"id": "existing"}]}),
                );
            })
            .unwrap();
        for (kind, name) in [
            (ToolKind::Editor, "Example editor"),
            (ToolKind::Terminal, "Example terminal"),
            (ToolKind::Ai, "Example AI"),
        ] {
            save(&store, kind, draft(name, ""), name).unwrap();
        }
        let data = store.read().unwrap();
        let prefs = &data[PREFERENCES];
        assert_eq!(prefs["locale"], "pt");
        assert_eq!(prefs["defaultTerminal"], "warp");
        assert_eq!(prefs["customEditors"][0]["id"], "existing");
        assert_eq!(prefs["customEditors"][1]["name"], "Example editor");
        assert_eq!(prefs["customTerminals"][0]["name"], "Example terminal");
        assert_eq!(prefs["customAiTools"][0]["name"], "Example AI");
        for (key, index) in [
            ("customEditors", 1),
            ("customTerminals", 0),
            ("customAiTools", 0),
        ] {
            assert_eq!(prefs[key][index]["flags"], draft("", "").flags);
        }
        assert_eq!(prefs["customAiTools"][0]["iconPath"], Value::Null);
    }

    #[test]
    fn rejects_incomplete_fields_and_invalid_icons_before_writing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        let store = Store::new(path.clone());

        let missing = save(&store, ToolKind::Editor, draft("", ""), "1");
        assert!(matches!(
            missing,
            Err(SaveError::Missing("customToolNameRequired"))
        ));
        let icon = save(
            &store,
            ToolKind::Editor,
            draft("Editor", "missing.png"),
            "2",
        );
        assert!(matches!(icon, Err(SaveError::InvalidIcon)));
        assert!(!path.exists());
    }

    #[test]
    fn embeds_the_resolved_icon_in_the_record() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("icon.png");
        std::fs::write(&path, include_bytes!("../assets/tray-icon.png")).unwrap();
        let store = Store::new(directory.path().join("config.json"));
        save(
            &store,
            ToolKind::Terminal,
            draft("Terminal", path.to_str().unwrap()),
            "1",
        )
        .unwrap();
        assert!(
            store.read().unwrap()[PREFERENCES]["customTerminals"][0]["iconPath"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[test]
    fn editing_flags_preserves_the_tool_and_existing_selections() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        store
            .update(|data| {
                data.insert(
                    PREFERENCES.into(),
                    json!({
                        "defaultAiTool": "example-cli --new",
                        "customAiTools": [{
                            "id": "existing", "name": "Example AI", "binary": "example-cli",
                            "command": "example-cli --new", "iconPath": "existing.png",
                        }],
                    }),
                );
                data.insert(
                    "projects".into(),
                    json!([
                        {"id": "a", "defaultAiTool": "example-cli --new",
                         "lastOpenedTool": {"type": "aiTool", "command": "example-cli --new"}},
                        {"id": "b"},
                    ]),
                );
            })
            .unwrap();
        let mut edit = draft("Example AI", "");
        edit.original_command = Some("example-cli --new".into());
        edit.flags = "--name \"two words\"".into();
        edit.command = "example-cli".into();
        save(&store, ToolKind::Ai, edit, "unused").unwrap();
        let data = store.read().unwrap();
        let prefs = &data[PREFERENCES];
        assert_eq!(prefs["customAiTools"].as_array().unwrap().len(), 1);
        assert_eq!(prefs["customAiTools"][0]["id"], "existing");
        assert_eq!(prefs["customAiTools"][0]["iconPath"], "existing.png");
        assert_eq!(prefs["customAiTools"][0]["flags"], "--name \"two words\"");
        assert_eq!(prefs["defaultAiTool"], "example-cli");
        assert_eq!(data["projects"][0]["defaultAiTool"], "example-cli");
        assert_eq!(
            data["projects"][0]["lastOpenedTool"]["command"],
            "example-cli"
        );
        assert_eq!(data["projects"][1], json!({"id": "b"}));
    }

    #[test]
    fn invalid_flags_do_not_write_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        let store = Store::new(path.clone());
        let mut draft = draft("Editor", "");
        draft.flags = r#"--name "unfinished"#.into();
        assert!(matches!(
            save(&store, ToolKind::Editor, draft, "1"),
            Err(SaveError::InvalidFlags),
        ));
        assert!(!path.exists());
    }

    #[test]
    fn distinguishes_edit_windows_and_rejects_duplicate_commands() {
        let add = window_label(ToolKind::Editor, None);
        let first = window_label(ToolKind::Editor, Some("one"));
        let second = window_label(ToolKind::Editor, Some("two"));
        assert_ne!(add, first);
        assert_ne!(first, second);
        assert!(matches!(
            ToolKind::from_window(&second),
            Some(ToolKind::Editor)
        ));

        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path().join("config.json"));
        save(&store, ToolKind::Editor, draft("First", ""), "first").unwrap();
        let mut second = draft("Second", "");
        second.command = "another-command".into();
        save(&store, ToolKind::Editor, second, "second").unwrap();
        let mut edit = draft("Changed", "");
        edit.original_command = Some("another-command".into());
        let before = store.read().unwrap();
        assert!(matches!(
            save(&store, ToolKind::Editor, edit, "unused"),
            Err(SaveError::Storage(error)) if error == "duplicateCustomToolCommand",
        ));
        assert_eq!(store.read().unwrap(), before);
    }

    #[test]
    fn renders_shared_translations_without_loading_the_react_bundle() {
        let page = render(ToolKind::Ai, "es", None).into_string();
        assert!(page.contains("Herramienta de IA personalizada"));
        assert!(page.contains("Guardar herramienta de IA personalizada"));
        assert!(page.contains("aria-describedby=\"name-example\""));
        assert!(page.contains("Ejemplo · Claude Code"));
        assert!(!page.contains("placeholder=\"Claude Code\""));
        assert!(!page.contains("_expo"));
    }
}
