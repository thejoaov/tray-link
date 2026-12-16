#[cfg(not(target_os = "macos"))]
use std::sync::Mutex;
#[cfg(not(target_os = "linux"))]
use tauri::image::Image;
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, MenuItem};
#[cfg(target_os = "windows")]
use tauri::tray::MouseButtonState;
#[cfg(not(target_os = "linux"))]
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Rect};
#[cfg(not(target_os = "macos"))]
use tauri::{Emitter, LogicalPosition, Position, Size};
#[cfg(not(target_os = "macos"))]
use tray_core::tray_position::{Rectangle, Size as WindowSize, calculate_tray_position};

#[cfg(not(target_os = "macos"))]
use crate::POPOVER;

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct TrayBounds(Mutex<Option<Rect>>);

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
const TRAY_ICON: &[u8] = include_bytes!("../assets/tray-template.png");
#[cfg(target_os = "macos")]
const UPDATE_ICON: &[u8] = include_bytes!("../assets/tray-template-update.png");
#[cfg(not(target_os = "macos"))]
const TRAY_ICON: &[u8] = include_bytes!("../assets/tray-icon.png");

#[cfg(target_os = "linux")]
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    linux::install(app)
}

#[cfg(not(target_os = "linux"))]
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let icon = Image::from_bytes(TRAY_ICON)?;
    let builder = TrayIconBuilder::with_id("tray-link");
    let builder = if cfg!(target_os = "macos") {
        builder.icon_templated(icon)
    } else {
        builder.icon(icon)
    };

    #[cfg(target_os = "macos")]
    let language = {
        use crate::local_views::{PREFERENCES, locale};
        use tray_core::storage::Store;

        let config = app.state::<Store>().read().ok();
        locale(config.as_ref().and_then(|data| data.get(PREFERENCES)))
    };

    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(&menu(app, language, None)?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "settings" => open_settings(app),
            "restart-to-update" => {
                if let Err(error) = crate::settings::updates::restart(app) {
                    eprintln!("Could not restart for update: {error}");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        });
    builder
        .tooltip("Tray Link")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            #[cfg(windows)]
            if let TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let anchor = match (rect.position, rect.size) {
                    (Position::Physical(point), Size::Physical(size)) => Some(serde_json::json!({
                        "x": point.x, "y": point.y, "width": size.width, "height": size.height
                    })),
                    _ => None,
                };
                if let Err(error) = crate::system_ui::show_context(tray.app_handle(), anchor) {
                    eprintln!("Could not open the tray menu: {error}");
                }
                return;
            }
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                #[cfg(target_os = "macos")]
                {
                    let _ = rect;
                    crate::macos_popover::tray_click(app, button_state);
                }
                #[cfg(target_os = "windows")]
                if button_state == MouseButtonState::Up {
                    toggle_popover(app, Some(rect));
                }
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn menu(app: &AppHandle, language: &str, restart: Option<bool>) -> tauri::Result<Menu<tauri::Wry>> {
    let t = |key| crate::settings::text(language, key);
    let settings = MenuItem::with_id(
        app,
        "settings",
        format!("{}...", t("settings")),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", t("quit"), true, Some("CmdOrCtrl+Q"))?;
    let menu = Menu::with_items(app, &[&settings])?;
    if let Some(enabled) = restart {
        let item = MenuItem::with_id(
            app,
            "restart-to-update",
            t("restartToUpdate"),
            enabled,
            None::<&str>,
        )?;
        menu.append(&item)?;
    }
    menu.append(&quit)?;
    Ok(menu)
}

#[cfg(any(target_os = "macos", windows))]
pub fn refresh_menu(
    app: &AppHandle,
    language: &str,
    update: &crate::settings::updates::Snapshot,
) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id("tray-link") {
        #[cfg(target_os = "macos")]
        {
            let restart = update.ready_version.as_ref().map(|_| update.can_restart());
            tray.set_menu(Some(menu(app, language, restart)?))?;
        }
        if let Some(version) = &update.ready_version {
            #[cfg(target_os = "macos")]
            tray.set_icon_templated(Some(Image::from_bytes(UPDATE_ICON)?))?;
            #[cfg(windows)]
            tray.set_icon(Some(update_icon(Image::from_bytes(TRAY_ICON)?)))?;
            let ready =
                crate::settings::text(language, "updateReady").replace("{{version}}", version);
            tray.set_tooltip(Some(format!("Tray Link · {ready}")))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn update_icon(icon: Image<'static>) -> Image<'static> {
    const MARK: [&[u8; 11]; 11] = [
        b"  BBBBBBB  ",
        b" BBBBBBBBB ",
        b"BBBBWWWBBBB",
        b"BBBBWWWBBBB",
        b"BBBBWWWBBBB",
        b"BBWWWWWWWBB",
        b"BBBWWWWWBBB",
        b"BBBBWWWBBBB",
        b"BBBBBWBBBBB",
        b" BBBBBBBBB ",
        b"  BBBBBBB  ",
    ];
    let (width, height) = (icon.width() as usize, icon.height() as usize);
    let mut rgba = icon.rgba().to_vec();
    for (row, pixels) in MARK.iter().enumerate() {
        for (column, pixel) in pixels.iter().enumerate() {
            let color = match pixel {
                b'W' => [255, 255, 255, 255],
                b'B' => [32, 84, 167, 255],
                _ => continue,
            };
            let index = ((height - MARK.len() + row) * width + width - pixels.len() + column) * 4;
            rgba[index..index + 4].copy_from_slice(&color);
        }
    }
    Image::new_owned(rgba, icon.width(), icon.height())
}

#[cfg(not(windows))]
fn open_settings(app: &AppHandle) {
    if let Err(error) = crate::settings::open(app, 600.0, 640.0) {
        eprintln!("{error}");
    }
}

#[cfg(not(target_os = "macos"))]
fn toggle_popover(app: &AppHandle, tray_rect: Option<Rect>) {
    if app
        .get_webview_window(POPOVER)
        .is_some_and(|window| window.is_visible().unwrap_or(false))
    {
        hide_popover(app);
    } else {
        show_popover(app, tray_rect);
    }
}

#[cfg(target_os = "macos")]
pub fn show_popover(app: &AppHandle, _: Option<Rect>) {
    crate::macos_popover::show(app);
}

#[cfg(not(target_os = "macos"))]
pub fn show_popover(app: &AppHandle, tray_rect: Option<Rect>) {
    let Some(window) = app.get_webview_window(POPOVER) else {
        return;
    };
    #[cfg(target_os = "windows")]
    let tray_rect = tray_rect.or_else(|| app.tray_by_id("tray-link")?.rect().ok().flatten());
    // A protocol or second-instance launch can open the popover before any tray click.
    if let Some(rect) = tray_rect {
        *app.state::<TrayBounds>().0.lock().unwrap() = Some(rect);
    }
    let anchor = tray_rect
        .and_then(|rect| match rect.position {
            Position::Physical(position) => Some((f64::from(position.x), f64::from(position.y))),
            Position::Logical(_) => None,
        })
        .or_else(|| app.cursor_position().ok().map(|point| (point.x, point.y)));
    let monitor = anchor
        .and_then(|(x, y)| window.monitor_from_point(x, y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    if let (Some(monitor), Ok(size)) = (monitor, window.outer_size()) {
        let scale = monitor.scale_factor();
        let work_area = monitor.work_area();
        let work_position = work_area.position.to_logical::<f64>(scale);
        let work_size = work_area.size.to_logical::<f64>(scale);
        let bounds = tray_rect.unwrap_or_default();
        let tray_position = bounds.position.to_logical::<f64>(scale);
        let tray_size = bounds.size.to_logical::<f64>(scale);
        let size = size.to_logical::<f64>(window.scale_factor().unwrap_or(scale));
        let position = calculate_tray_position(
            Rectangle {
                x: work_position.x,
                y: work_position.y,
                width: work_size.width,
                height: work_size.height,
            },
            Rectangle {
                x: tray_position.x,
                y: tray_position.y,
                width: tray_size.width,
                height: tray_size.height,
            },
            WindowSize {
                width: size.width,
                height: size.height,
            },
            cfg!(target_os = "linux"),
        );
        let screen = monitor.size().to_logical::<f64>(scale);
        let _ = window
            .set_position(LogicalPosition::new(position.x, position.y).to_physical::<i32>(scale));
        let _ = window.emit(
            "popoverFocused",
            serde_json::json!({
                "screenSize": { "height": screen.height, "width": screen.width }
            }),
        );
    }
    #[cfg(target_os = "linux")]
    linux::present(window);
    #[cfg(not(target_os = "linux"))]
    if let Err(error) = window.show().and_then(|_| window.set_focus()) {
        eprintln!("Could not show Tray Link: {error}");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hide_popover(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(POPOVER) {
        let _ = window.hide();
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hide_when_outside_tray(app: &AppHandle) {
    let bounds = *app.state::<TrayBounds>().0.lock().unwrap();
    if let (Some(rect), Ok(cursor)) = (bounds, app.cursor_position())
        && let (Position::Physical(position), Size::Physical(size)) = (rect.position, rect.size)
        && cursor.x >= f64::from(position.x)
        && cursor.x <= f64::from(position.x) + f64::from(size.width)
        && cursor.y >= f64::from(position.y)
        && cursor.y <= f64::from(position.y) + f64::from(size.height)
    {
        return;
    }
    hide_popover(app);
}
