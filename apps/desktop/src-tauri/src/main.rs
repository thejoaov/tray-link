#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "macos"))]
use tauri::WindowEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tray_core::storage::{INSTALLED_PROFILE, Store};

mod commands;
mod icons;
mod links;
mod local_views;
#[cfg(target_os = "macos")]
mod macos_inputs;
#[cfg(target_os = "macos")]
mod macos_popover;
mod popover;
mod project_removal;
mod settings;
mod tool_forms;
mod tray;

const POPOVER: &str = "popover";
const BRIDGE: &str = include_str!("renderer-bridge.js");
#[cfg(target_os = "macos")]
const MACOS_POPOVER_STYLE: &str = r#"
  (() => {
    const enableMaterial = () => document.documentElement.setAttribute('data-tray-popover-material', 'macos');
    if (document.documentElement) enableMaterial();
    else document.addEventListener('DOMContentLoaded', enableMaterial, { once: true });
  })();
"#;

fn main() -> tauri::Result<()> {
    let builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--autostart") && !links::has_link(&args) {
                tray::show_popover(app, None);
            }
        }));
    #[cfg(not(target_os = "macos"))]
    let builder = builder.manage(tray::TrayBounds::default());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(macos_inputs::plugin());
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(links::InitialLink::default())
        .manage(local_views::Documents::default())
        .manage(project_removal::PendingRemoval::default())
        .invoke_handler(tauri::generate_handler![
            commands::invoke_desktop,
            commands::project_list_view,
            popover::popover_view,
            popover::popover_action,
            settings::settings_view,
            settings::settings_action,
            tool_forms::choose_tool_icon,
            tool_forms::save_custom_tool,
            project_removal::confirm_project_removal,
            project_removal::cancel_project_removal,
        ])
        .setup(|app| {
            app.manage(Store::open_preview(
                || {
                    if cfg!(feature = "installed-profile") {
                        app.path()
                            .config_dir()
                            .map(|directory| directory.join(INSTALLED_PROFILE))
                    } else {
                        app.path().app_config_dir()
                    }
                    .map_err(|error| error.to_string())
                },
                true,
            )?);
            #[cfg(target_os = "macos")]
            if settings::updates::configured(app.handle()) {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            app.handle().plugin(
                tauri_plugin_autostart::Builder::new()
                    .app_name(app.config().identifier.clone())
                    .arg("--autostart")
                    .build(),
            )?;
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let reference = reference_renderer("TRAY_LINK_POPOVER");
            if (reference || reference_renderer("TRAY_LINK_SETTINGS"))
                && app.asset_resolver().get("metadata.json".into()).is_none()
            {
                return Err(
                    "Build with tauri.reference.conf.json to open the reference renderer".into(),
                );
            }
            let url = if reference {
                "index.html"
            } else {
                local_views::register(app.handle(), POPOVER, popover::document())?;
                "index.html?view=popover"
            };
            let builder = WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App(url.into()))
                .on_web_resource_request(local_views::responder(app.handle()))
                .on_navigation(is_local_renderer)
                .title("Tray Link")
                .inner_size(380.0, 600.0)
                .decorations(false)
                .resizable(false)
                .fullscreen(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible_on_all_workspaces(true)
                .disable_drag_drop_handler()
                .visible(false);
            let builder = if reference {
                builder.initialization_script(BRIDGE)
            } else {
                builder
            };
            #[cfg(target_os = "macos")]
            let builder = builder
                .transparent(true)
                .initialization_script(MACOS_POPOVER_STYLE)
                .on_page_load(|window, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Finished {
                        macos_popover::content_loaded(window.app_handle());
                    }
                });
            let popover = builder.build()?;

            #[cfg(target_os = "linux")]
            // Tiling window managers use this hint to keep the tray window floating.
            gtk::prelude::GtkWindowExt::set_type_hint(
                &popover.gtk_window()?,
                gtk::gdk::WindowTypeHint::Utility,
            );

            #[cfg(not(target_os = "macos"))]
            {
                let handle = app.handle().clone();
                popover.on_window_event(move |event| match event {
                    WindowEvent::Focused(false) => tray::hide_when_outside_tray(&handle),
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        tray::hide_popover(&handle);
                    }
                    _ => {}
                });
            }
            tray::install(app.handle())?;
            #[cfg(target_os = "macos")]
            macos_popover::install(popover)?;
            links::install(app.handle())?;
            #[cfg(target_os = "macos")]
            settings::updates::check_on_launch(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
}

fn open_window(
    app: &AppHandle,
    module: &str,
    title: &str,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let label = window_label(module)?;
    let window = if let Some(window) = app.get_webview_window(label) {
        window
    } else if let Some(kind) = tool_forms::ToolKind::from_window(label) {
        tool_forms::open(app, label, kind, width, height)?
    } else if label == "settings" && !reference_renderer("TRAY_LINK_SETTINGS") {
        settings::open(app, width, height)?
    } else {
        WebviewWindowBuilder::new(
            app,
            label,
            WebviewUrl::App(format!("index.html?moduleName={module}").into()),
        )
        .initialization_script(BRIDGE)
        .on_web_resource_request(local_views::responder(app))
        .on_navigation(is_local_renderer)
        .title(title)
        .inner_size(width, height)
        .resizable(false)
        .build()
        .map_err(|error| error.to_string())?
    };
    use tauri::Emitter;
    window
        .emit("windowFocused", module)
        .map_err(|error| error.to_string())?;
    window.set_focus().map_err(|error| error.to_string())
}

fn is_local_renderer(url: &tauri::Url) -> bool {
    matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    )
}

fn window_label(module: &str) -> Result<&'static str, String> {
    match module {
        "Settings" => Ok("settings"),
        "CustomEditorWindow" => Ok("custom-editor"),
        "CustomTerminalWindow" => Ok("custom-terminal"),
        "CustomAiToolWindow" => Ok("custom-ai-tool"),
        _ => Err(format!("Unknown Tray Link window: {module}")),
    }
}

fn reference_renderer(variable: &str) -> bool {
    std::env::var_os(variable).is_some_and(|name| name == "reference")
}
