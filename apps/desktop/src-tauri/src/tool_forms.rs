use std::borrow::Cow;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use maud::{DOCTYPE, Markup, html};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tray_core::storage::Store;

const FORM_QUERY: &str = "view=custom-tool";
const PREFERENCES: &str = "user-preferences";
const ICON_EXTENSIONS: &[&str] = &[
    "app", "exe", "appimage", "desktop", "png", "ico", "icns", "apk", "ipa", "tar", "gzip",
];

static TRANSLATIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../menu-bar/src/services/translations/tool-forms.json"
    ))
    .expect("tool form translations must be valid JSON")
});

#[derive(Clone, Copy)]
pub enum ToolKind {
    Editor,
    Terminal,
    Ai,
}

impl ToolKind {
    pub fn from_window(label: &str) -> Option<Self> {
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
                invalid: "invalidEditor",
                examples: ["Cursor", "cursor", "cursor", "/Applications/Cursor.app"],
            },
            Self::Terminal => FormFields {
                key: "customTerminals",
                title: "addCustomTerminal",
                heading: "customTerminal",
                save: "saveCustomTerminal",
                invalid: "invalidTerminal",
                examples: ["Warp", "warp", "open -a Warp", "/Applications/Warp.app"],
            },
            Self::Ai => FormFields {
                key: "customAiTools",
                title: "addCustomAiTool",
                heading: "customAiTool",
                save: "saveCustomAiTool",
                invalid: "invalidAiTool",
                examples: [
                    "Claude Code",
                    "claude",
                    "claude",
                    "/Applications/Claude.app",
                ],
            },
        }
    }
}

struct FormFields {
    key: &'static str,
    title: &'static str,
    heading: &'static str,
    save: &'static str,
    invalid: &'static str,
    examples: [&'static str; 4],
}

pub fn open(
    app: &AppHandle,
    label: &'static str,
    kind: ToolKind,
    width: f64,
    height: f64,
) -> Result<WebviewWindow, String> {
    let locale = locale(&app.state::<Store>());
    let title = text(locale, kind.fields().title);
    let document = render(kind, locale).into_string().into_bytes();
    WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html?{FORM_QUERY}").into()),
    )
    .on_navigation(|url| {
        crate::is_local_renderer(url)
            && matches!(url.path(), "/" | "/index.html")
            && url.query() == Some(FORM_QUERY)
    })
    .on_web_resource_request(move |request, response| {
        let uri = request.uri();
        if matches!(uri.path(), "/" | "/index.html") && uri.query() == Some(FORM_QUERY) {
            *response.body_mut() = Cow::Owned(document.clone());
        }
    })
    .title(title)
    .inner_size(width, height)
    .resizable(false)
    .build()
    .map_err(|error| error.to_string())
}

fn locale(store: &Store) -> &'static str {
    let preferences = store.read().ok();
    let value = preferences
        .as_ref()
        .and_then(|data| data.get(PREFERENCES))
        .and_then(|data| data["locale"].as_str());
    match value {
        Some("pt") => "pt",
        Some("es") => "es",
        _ => "en",
    }
}

fn text(locale: &str, key: &str) -> &'static str {
    TRANSLATIONS[locale][key]
        .as_str()
        .or_else(|| TRANSLATIONS["en"][key].as_str())
        .expect("tool form translation key must exist")
}

fn render(kind: ToolKind, locale: &str) -> Markup {
    let fields = kind.fields();
    html! {
        (DOCTYPE)
        html lang=(locale) {
            head {
                meta charset="UTF-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (text(locale, fields.title)) }
                link rel="stylesheet" href="./global.css";
                link rel="stylesheet" href="./tool-form.css";
                script src="./tool-form.js" defer {}
            }
            body {
                form id="custom-tool" novalidate {
                    h1 { (text(locale, fields.heading)) }
                    @for ((name, label), example) in [
                        ("name", "name"),
                        ("binary", "binary"),
                        ("command", "openCommandTemplate"),
                        ("iconSource", "appIconSource"),
                    ].into_iter().zip(fields.examples) {
                        label for=(name) { (text(locale, label)) }
                        input id=(name) name=(name) type="text" placeholder=(example) autocomplete="off" spellcheck="false";
                    }
                    button id="choose-icon" type="button" { (text(locale, "chooseAppIcon")) }
                    button id="save-tool" type="submit" { (text(locale, fields.save)) }
                    p id="tool-form-error" role="alert" hidden {}
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDraft {
    name: String,
    binary: String,
    command: String,
    icon_source: String,
}

#[derive(Debug)]
enum SaveError {
    Missing(&'static str),
    InvalidIcon,
    Storage(String),
}

fn save(store: &Store, kind: ToolKind, draft: ToolDraft, id: &str) -> Result<(), SaveError> {
    for (value, error) in [
        (&draft.name, "Name is required"),
        (&draft.binary, "Binary is required"),
        (&draft.command, "Command is required"),
    ] {
        if value.is_empty() {
            return Err(SaveError::Missing(error));
        }
    }
    let icon_source = draft.icon_source.trim();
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
            list.push(json!({
                "id": id,
                "name": draft.name,
                "binary": draft.binary,
                "command": draft.command,
                "iconPath": icon,
            }));
            Ok(())
        })
        .map_err(SaveError::Storage)
}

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

#[tauri::command]
pub async fn save_custom_tool(webview: WebviewWindow, draft: ToolDraft) -> Result<(), String> {
    let kind = ToolKind::from_window(webview.label()).ok_or("Not a custom tool window")?;
    let app = webview.app_handle();
    let store = app.state::<Store>();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    if let Err(error) = save(&store, kind, draft, &now.as_millis().to_string()) {
        let locale = locale(&store);
        let message = match error {
            SaveError::Missing(field) => field.to_owned(),
            SaveError::InvalidIcon => text(locale, "invalidAppIcon").to_owned(),
            SaveError::Storage(error) => error,
        };
        webview
            .dialog()
            .message(message)
            .title(text(locale, kind.fields().invalid))
            .parent(&webview)
            .blocking_show();
        return Ok(());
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

    fn draft(name: &str, icon_source: &str) -> ToolDraft {
        ToolDraft {
            name: name.into(),
            binary: "example-cli".into(),
            command: "example-cli --new".into(),
            icon_source: icon_source.into(),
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
            Err(SaveError::Missing("Name is required"))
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
        std::fs::write(
            &path,
            include_bytes!("../../../menu-bar/electron/assets/images/tray/icon.png"),
        )
        .unwrap();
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
    fn renders_shared_translations_without_loading_the_react_bundle() {
        let page = render(ToolKind::Ai, "es").into_string();
        assert!(page.contains("Herramienta de IA personalizada"));
        assert!(page.contains("Guardar herramienta de IA personalizada"));
        assert!(page.contains("placeholder=\"Claude Code\""));
        assert!(!page.contains("_expo"));
    }
}
