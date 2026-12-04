use gtk::prelude::{Cast, GtkWindowExt, WidgetExt};
use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, ToolTip, Tray};
use tauri::{AppHandle, Manager, WebviewWindow, image::Image};

use super::{TRAY_ICON, open_settings, toggle_popover};

pub(super) fn install(app: &AppHandle) -> tauri::Result<()> {
    let image = Image::from_bytes(TRAY_ICON)?;
    let mut argb = image.rgba().to_vec();
    for pixel in argb.chunks_exact_mut(4) {
        pixel.rotate_right(1);
    }

    let tray = LinuxTray {
        app: app.clone(),
        icon: Icon {
            width: image.width() as i32,
            height: image.height() as i32,
            data: argb,
        },
    };
    // The desktop panel may start after an app launched at login.
    match tray.assume_sni_available(true).spawn() {
        Ok(handle) => {
            app.manage(handle);
        }
        Err(error) => eprintln!("Could not register the Tray Link status icon: {error}"),
    }
    Ok(())
}

pub(super) fn present(window: WebviewWindow) {
    let handle = window.clone();
    // D-Bus activation has no GTK input event. Use the server timestamp
    // on X11 so the window manager can honor the focus request.
    if let Err(error) = window.run_on_main_thread(move || match handle.gtk_window() {
        Ok(window) => {
            window.realize();
            if let Some(x11) = window
                .window()
                .and_then(|native| native.downcast::<gdkx11::X11Window>().ok())
            {
                let timestamp = gdkx11::x11_get_server_time(&x11);
                x11.set_user_time(timestamp);
                window.show_all();
                x11.upcast::<gtk::gdk::Window>().focus(timestamp);
            } else {
                window.show_all();
                window.present();
            }
        }
        Err(error) => eprintln!("Could not access the Tray Link GTK window: {error}"),
    }) {
        eprintln!("Could not present Tray Link: {error}");
    }
}

struct LinuxTray {
    app: AppHandle,
    icon: Icon,
}

impl LinuxTray {
    fn on_ui_thread(&self, action: impl FnOnce(&AppHandle) + Send + 'static) {
        let app = self.app.clone();
        if let Err(error) = self.app.run_on_main_thread(move || action(&app)) {
            eprintln!("Could not handle a Tray Link status icon action: {error}");
        }
    }
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        "tray-link".into()
    }

    fn title(&self) -> String {
        "Tray Link".into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.title(),
            ..Default::default()
        }
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.clone()]
    }

    fn activate(&mut self, _: i32, _: i32) {
        self.on_ui_thread(|app| toggle_popover(app, None));
    }

    fn secondary_activate(&mut self, x: i32, y: i32) {
        self.activate(x, y);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Open Tray Link".into(),
                activate: Box::new(|tray: &mut Self| tray.activate(0, 0)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Settings...".into(),
                activate: Box::new(|tray: &mut Self| tray.on_ui_thread(open_settings)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| tray.on_ui_thread(|app| app.exit(0))),
                ..Default::default()
            }
            .into(),
        ]
    }
}
