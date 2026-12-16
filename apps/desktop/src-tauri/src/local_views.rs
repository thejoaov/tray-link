use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{LazyLock, Mutex};

use maud::{DOCTYPE, Markup, html};
use serde_json::Value;
use tauri::http::{Request, Response};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

pub const PREFERENCES: &str = "user-preferences";

static TRANSLATIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../translations/desktop-dialogs.json"))
        .expect("desktop dialog translations must be valid JSON")
});

#[derive(Default)]
pub struct Documents(Mutex<HashMap<String, Vec<u8>>>);

type WebResponse = Response<Cow<'static, [u8]>>;

// GTK shares a protocol handler between windows in the same WebKit context.
pub fn responder(
    app: &AppHandle,
) -> impl Fn(Request<Vec<u8>>, &mut WebResponse) + Send + Sync + 'static {
    let app = app.clone();
    move |request, response| {
        let uri = request.uri();
        if !matches!(uri.path(), "/" | "/index.html") {
            return;
        }
        let Some(label) = uri.query().and_then(|query| query.strip_prefix("view=")) else {
            return;
        };
        if let Ok(documents) = app.state::<Documents>().0.lock()
            && let Some(document) = documents.get(label)
        {
            *response.body_mut() = Cow::Owned(document.clone());
        }
    }
}

pub fn locale(preferences: Option<&Value>) -> &'static str {
    match preferences.and_then(|data| data["locale"].as_str()) {
        Some("pt") => "pt",
        Some("es") => "es",
        _ => "en",
    }
}

pub fn text(locale: &str, key: &str) -> &'static str {
    TRANSLATIONS[locale][key]
        .as_str()
        .or_else(|| TRANSLATIONS["en"][key].as_str())
        .expect("desktop dialog translation key must exist")
}

pub fn document(locale: &str, title: &str, css: &str, script: &str, content: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang=(locale) {
            head {
                meta charset="UTF-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) }
                link rel="stylesheet" href="./global.css";
                link rel="stylesheet" href=(css);
                script src=(script) defer {}
            }
            body { (content) }
        }
    }
}

pub fn register(app: &AppHandle, label: &str, document: Markup) -> Result<(), String> {
    let state = app.state::<Documents>();
    let mut documents = state.0.lock().map_err(|error| error.to_string())?;
    let Entry::Vacant(entry) = documents.entry(label.to_owned()) else {
        return Err("Dialog is already open".into());
    };
    entry.insert(document.into_string().into_bytes());
    Ok(())
}

#[allow(dead_code)]
pub fn open(
    app: &AppHandle,
    label: &str,
    title: &str,
    (width, height): (f64, f64),
    minimum_size: Option<(f64, f64)>,
    document: Markup,
) -> Result<WebviewWindow, String> {
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }
    let query = format!("view={label}");
    let url = WebviewUrl::App(format!("index.html?{query}").into());
    register(app, label, document)?;
    let builder = WebviewWindowBuilder::new(app, label, url)
        .on_navigation(move |url| {
            crate::is_local_renderer(url)
                && matches!(url.path(), "/" | "/index.html")
                && url.query() == Some(query.as_str())
        })
        .on_web_resource_request(responder(app))
        .title(title)
        .inner_size(width, height);
    let builder = match minimum_size {
        Some((width, height)) => builder.min_inner_size(width, height),
        None => builder.resizable(false),
    };
    let window = builder.build().map_err(|error| {
        remove_document(app, label);
        error.to_string()
    })?;
    let app = app.clone();
    let label = label.to_owned();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            remove_document(&app, &label);
        }
    });
    Ok(window)
}

#[allow(dead_code)]
fn remove_document(app: &AppHandle, label: &str) {
    if let Ok(mut documents) = app.state::<Documents>().0.lock() {
        documents.remove(label);
    }
}
