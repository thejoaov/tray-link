#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "macos"))]
use tauri::WindowEvent;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tray_core::storage::{INSTALLED_PROFILE, Store};

mod backup;
mod git_status;
mod icons;
mod links;
#[cfg(target_os = "linux")]
mod linux_popover;
mod local_views;
#[cfg(target_os = "macos")]
mod macos_inputs;
#[cfg(target_os = "macos")]
mod macos_popover;
mod popover;
mod project_removal;
mod remote_projects;
mod settings;
#[cfg(any(target_os = "macos", windows))]
mod system_ui;
mod tool_forms;
mod tray;
#[cfg(windows)]
mod windows_popover;

const POPOVER: &str = "popover";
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
    let builder = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(local_views::Documents::default())
        .manage(project_removal::PendingRemoval::default())
        .manage(backup::PendingBackup::default());
    #[cfg(target_os = "linux")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        popover::popover_view,
        popover::popover_action,
        popover::resize_popover,
        settings::settings_view,
        settings::settings_action,
        tool_forms::choose_tool_icon,
        tool_forms::cancel_custom_tool,
        tool_forms::save_custom_tool,
        project_removal::confirm_project_removal,
        project_removal::cancel_project_removal,
        git_status::project_git_status,
        remote_projects::save_remote_project,
        remote_projects::cancel_remote_project,
        backup::export_library_backup,
        backup::preview_library_backup,
        backup::choose_library_folder,
        backup::restore_library_backup,
        backup::close_library_backup,
    ]);
    #[cfg(any(target_os = "macos", windows))]
    let builder =
        builder
            .manage(system_ui::State::default())
            .invoke_handler(tauri::generate_handler![
                popover::popover_view,
                popover::popover_action,
                popover::resize_popover,
                git_status::project_git_status,
                popover::open_project_actions,
            ]);
    builder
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
            #[cfg(any(target_os = "macos", windows))]
            if settings::updates::configured(app.handle()) {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            #[cfg(windows)]
            if let Err(error) = settings::cli::refresh_owned(app.handle(), &app.state::<Store>()) {
                eprintln!("Could not refresh the installed tlink command: {error}");
            }
            app.handle().plugin(
                tauri_plugin_autostart::Builder::new()
                    .app_name(app.config().identifier.clone())
                    .arg("--autostart")
                    .build(),
            )?;
            #[cfg(target_os = "macos")]
            {
                let regular =
                    cfg!(debug_assertions) && std::env::var_os("TRAY_LINK_PREVIEW_OPEN").is_some();
                app.set_activation_policy(if regular {
                    tauri::ActivationPolicy::Regular
                } else {
                    tauri::ActivationPolicy::Accessory
                });
            }

            local_views::register(app.handle(), POPOVER, popover::document())?;
            let url = WebviewUrl::App("index.html?view=popover".into());
            let builder = WebviewWindowBuilder::new(app, POPOVER, url)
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
            #[cfg(target_os = "macos")]
            let builder = builder
                .transparent(true)
                .initialization_script(MACOS_POPOVER_STYLE)
                .on_page_load(|window, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Finished {
                        macos_popover::content_loaded(window.app_handle());
                    }
                });
            #[cfg(windows)]
            let builder = builder
                .transparent(true)
                // The undecorated shadow reserves a non-client frame that shows up white.
                .shadow(false)
                .on_page_load(|window, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Finished {
                        windows_popover::apply_acrylic(&window);
                    }
                });
            #[cfg(target_os = "linux")]
            let builder = builder.transparent(true).on_page_load(|window, payload| {
                if payload.event() == tauri::webview::PageLoadEvent::Finished {
                    linux_popover::sync_material(&window);
                }
            });
            let popover = builder.build()?;

            #[cfg(target_os = "linux")]
            linux_popover::install(&popover)?;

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
            #[cfg(any(target_os = "macos", windows))]
            system_ui::install(app.handle())?;
            #[cfg(debug_assertions)]
            if std::env::var("TRAY_LINK_PREVIEW_OPEN").as_deref() == Ok("settings") {
                settings::open(app.handle(), 640.0, 700.0)?;
                if let Ok(id) = std::env::var("TRAY_LINK_PREVIEW_REMOVE") {
                    project_removal::request(app.handle(), &id)?;
                }
                if let Ok(id) = std::env::var("TRAY_LINK_PREVIEW_REMOVE_THREAD") {
                    let handle = app.handle().clone();
                    std::thread::spawn(move || {
                        if let Err(error) = project_removal::request(&handle, &id) {
                            eprintln!("Background removal failed: {error}");
                        }
                    });
                }
                if std::env::var_os("TRAY_LINK_PREVIEW_REMOTE").is_some() {
                    remote_projects::open(app.handle())?;
                }
                if std::env::var_os("TRAY_LINK_PREVIEW_BACKUP").is_some() {
                    backup::open(app.handle(), &app.state::<Store>())?;
                }
            }
            links::install(app.handle())?;
            #[cfg(any(target_os = "macos", windows))]
            if settings::updates::configured(app.handle()) {
                settings::updates::start(app.handle());
            }
            Ok(())
        })
        .run(tauri::generate_context!())
}

fn is_local_renderer(url: &tauri::Url) -> bool {
    matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    )
}
