use std::sync::Mutex;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_deep_link::DeepLinkExt;
use tiny_http::{Header, Method, Request, Response, Server};

const SCHEME: &str = "tlink";
const PORTS: [u16; 4] = [35783, 47909, 44171, 50799];
const EXPO_DOMAINS: [&str; 3] = ["expo.dev", "expo.test", "exp.host"];

#[derive(Default)]
pub struct InitialLink(Mutex<Option<String>>);

pub fn install(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            deliver(&handle, url);
        }
    });
    if let Some(urls) = app.deep_link().get_current()? {
        for url in urls {
            deliver(app, url);
        }
    }

    let handle = app.clone();
    std::thread::Builder::new()
        .name("tray-link-expo".into())
        .spawn(move || {
            if let Some(server) = PORTS
                .iter()
                .find_map(|port| Server::http(("127.0.0.1", *port)).ok())
            {
                for request in server.incoming_requests() {
                    respond(&handle, request);
                }
            } else {
                eprintln!("Could not bind the Expo integration to a local port");
            }
        })?;
    Ok(())
}

pub fn initial(app: &AppHandle) -> Option<String> {
    app.state::<InitialLink>().0.lock().ok()?.clone()
}

pub fn has_link(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .any(|argument| Url::parse(argument).is_ok_and(|url| handles_scheme(url.scheme())))
}

fn handles_scheme(scheme: &str) -> bool {
    scheme == SCHEME
        || (cfg!(target_os = "linux") && scheme == "tray-link")
        || (cfg!(target_os = "macos") && scheme == "expomenubar")
}

fn deliver(app: &AppHandle, url: Url) {
    if !handles_scheme(url.scheme()) {
        return;
    }
    if let Ok(mut current) = app.state::<InitialLink>().0.lock() {
        *current = Some(url.as_str().to_owned());
    }
    crate::tray::show_popover(app, None);
    let _ = app.emit("open-url", url.as_str());
}

fn respond(app: &AppHandle, request: Request) {
    let origin = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Origin"));
    let origin = origin.map(|header| header.value.as_str());
    let response = route(
        request.method(),
        request.url(),
        origin,
        app.package_info().version.to_string(),
    );
    let (status, body) = match response {
        Ok(Route::Status(data)) => (200, data),
        Ok(Route::Open(url)) => {
            deliver(app, url);
            (200, json!({ "ok": true }))
        }
        Err(status) => (status, Value::Null),
    };
    let mut response = Response::from_string(body.to_string()).with_status_code(status);
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json") {
        response.add_header(header);
    }
    if status == 200
        && let Some(origin) = origin
        && let Ok(header) = Header::from_bytes("Access-Control-Allow-Origin", origin)
    {
        response.add_header(header);
    }
    let _ = request.respond(response);
}

#[derive(Debug)]
enum Route {
    Status(Value),
    Open(Url),
}

fn route(
    method: &Method,
    target: &str,
    origin: Option<&str>,
    version: String,
) -> Result<Route, u16> {
    let origin = origin
        .and_then(|value| Url::parse(value).ok())
        .ok_or(403_u16)?;
    if !matches!(origin.scheme(), "http" | "https") || !direct_expo_host(&origin) {
        return Err(403);
    }
    if method != &Method::Get {
        return Err(404);
    }
    let uri = Url::parse(&format!("http://localhost{target}")).map_err(|_| 400_u16)?;
    match uri.path() {
        "/tlink/status" => Ok(Route::Status(json!({ "ok": true, "version": version }))),
        "/tlink/open" => {
            let (_, value) = uri
                .query_pairs()
                .find(|(key, _)| key == "url")
                .ok_or(400_u16)?;
            let url = Url::parse(&value).map_err(|_| 400_u16)?;
            normalize_expo_link(&url).map(Route::Open).ok_or(400)
        }
        _ => Err(404),
    }
}

fn direct_expo_host(url: &Url) -> bool {
    url.host_str().is_some_and(allowed_domain)
}

fn allowed_domain(host: &str) -> bool {
    EXPO_DOMAINS.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

fn normalize_expo_link(url: &Url) -> Option<Url> {
    if !matches!(url.scheme(), "https" | "exp" | SCHEME) {
        return None;
    }

    let routed_host = url.host_str().is_none_or(|host| !host.contains('.'));
    let expo_route = routed_host
        && (url
            .query_pairs()
            .find(|(key, _)| key == "url")
            .and_then(|(_, value)| Url::parse(&value).ok())
            .is_some_and(|inner| {
                matches!(inner.scheme(), "https" | "exp") && direct_expo_host(&inner)
            })
            || url
                .path_segments()
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .nth(1)
                .is_some_and(allowed_domain));
    if !direct_expo_host(url) && !expo_route {
        return None;
    }
    let (_, rest) = url.as_str().split_once(':')?;
    Url::parse(&format!("{SCHEME}:{rest}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_native_package_schemes_available() {
        let for_args = |url: &str| has_link(&["tray-link-desktop".into(), url.into()]);
        assert!(for_args("tlink://exp.host/demo"));
        assert_eq!(
            for_args("tray-link://exp.host/demo"),
            cfg!(target_os = "linux")
        );
        assert_eq!(
            for_args("expomenubar://exp.host/demo"),
            cfg!(target_os = "macos")
        );
        assert!(!for_args("file:///tmp/build.apk"));
    }

    #[test]
    fn preserves_the_expo_route_and_query_when_delivering_the_link() {
        let path = "/tlink/open?url=exp%3A%2F%2Fjobs.exp.host%2Fdemo%3Fproject%3Dtest%2520app";
        let result = route(&Method::Get, path, Some("https://expo.dev"), "2.3.0".into()).unwrap();
        let Route::Open(url) = result else {
            panic!("Expected the Expo link");
        };
        assert_eq!(
            url.as_str(),
            "tlink://jobs.exp.host/demo?project=test%20app"
        );

        let route_url = Url::parse("tlink://update?url=https%3A%2F%2Fu.expo.dev%2Ftest").unwrap();
        assert_eq!(normalize_expo_link(&route_url), Some(route_url));
    }

    #[test]
    fn serves_status_and_rejects_external_origins_and_non_expo_links() {
        let version = "2.3.0";
        let Route::Status(data) = route(
            &Method::Get,
            "/tlink/status",
            Some("https://exp.host"),
            version.into(),
        )
        .unwrap() else {
            panic!("Expected status");
        };
        assert_eq!(data, json!({"ok":true,"version":version}));
        assert_eq!(
            route(
                &Method::Get,
                "/tlink/status",
                Some("https://notexpo.dev"),
                version.into()
            )
            .unwrap_err(),
            403
        );
        assert_eq!(
            route(
                &Method::Get,
                "/tlink/open?url=https%3A%2F%2Funrelated.example%2Fdemo",
                Some("https://expo.dev"),
                version.into(),
            )
            .unwrap_err(),
            400
        );
    }
}
