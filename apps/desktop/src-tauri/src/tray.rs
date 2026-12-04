#[cfg(not(target_os = "macos"))]
use std::sync::Mutex;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
#[cfg(not(target_os = "macos"))]
use tauri::tray::MouseButtonState;
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Rect};
#[cfg(not(target_os = "macos"))]
use tauri::{Emitter, LogicalPosition, Manager, Position, Size};
#[cfg(not(target_os = "macos"))]
use tray_core::tray_position::{Rectangle, Size as WindowSize, calculate_tray_position};

#[cfg(not(target_os = "macos"))]
use crate::POPOVER;

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct TrayBounds(Mutex<Option<Rect>>);

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, "settings", "Settings...", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, Some("CmdOrCtrl+Q"))?;

    // AppIndicator exposes menu actions on Linux but does not emit Tauri tray clicks.
    let menu = if cfg!(target_os = "linux") {
        let open = MenuItem::with_id(app, "open", "Open Tray Link", true, None::<&str>)?;
        Menu::with_items(app, &[&open, &settings, &quit])?
    } else {
        Menu::with_items(app, &[&settings, &quit])?
    };

    let bytes = if cfg!(target_os = "macos") {
        include_bytes!("../../../menu-bar/electron/assets/images/tray/iconTemplate.png").as_slice()
    } else {
        include_bytes!("../../../menu-bar/electron/assets/images/tray/icon.png").as_slice()
    };

    let icon = Image::from_bytes(bytes)?;
    let builder = TrayIconBuilder::with_id("tray-link");
    let builder = if cfg!(target_os = "macos") {
        builder.icon_templated(icon)
    } else {
        builder.icon(icon)
    };

    builder
        .tooltip("Tray Link")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_popover(app, None),
            "settings" => {
                if let Err(error) = crate::open_window(app, "Settings", "Settings", 600.0, 640.0) {
                    eprintln!("{error}");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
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
                #[cfg(not(target_os = "macos"))]
                if button_state == MouseButtonState::Up {
                    *app.state::<TrayBounds>().0.lock().unwrap() = Some(rect);
                    if app
                        .get_webview_window(POPOVER)
                        .is_some_and(|window| window.is_visible().unwrap_or(false))
                    {
                        hide_popover(app);
                    } else {
                        show_popover(app, Some(rect));
                    }
                }
            }
        })
        .build(app)?;
    Ok(())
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
    if let Err(error) = window.show().and_then(|_| window.set_focus()) {
        eprintln!("Could not show Tray Link: {error}");
    }
}

#[cfg(target_os = "macos")]
pub fn hide_popover(app: &AppHandle) {
    crate::macos_popover::close(app);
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
