mod wayland;

use std::{cell::RefCell, ptr, rc::Rc, sync::Mutex};

use gtk::{
    gdk,
    prelude::{Cast, GtkWindowExt, WidgetExt},
};
use tauri::{Manager, WebviewWindow};
use x11::xlib;

#[derive(Clone, Copy)]
enum Material {
    Opaque,
    Tint,
    Blur,
}

pub fn install(popover: &WebviewWindow) -> tauri::Result<()> {
    popover.manage(Mutex::new(Material::Opaque));
    let window = popover.gtk_window()?;
    // Tiling window managers use this hint to keep the tray window floating.
    window.set_type_hint(gdk::WindowTypeHint::Utility);

    let wayland_blur = Rc::new(RefCell::new(None::<wayland::Blur>));
    let mapped_blur = Rc::clone(&wayland_blur);
    let popover = popover.clone();
    window.connect_map(move |window| {
        let mut wayland_blur = mapped_blur.borrow_mut();
        let material = window.window().map_or(Material::Opaque, |native| {
            material(&native, &mut wayland_blur)
        });
        *popover.state::<Mutex<Material>>().lock().unwrap() = material;
        sync_material(&popover);
    });
    window.connect_unmap(move |_| {
        if let Some(blur) = wayland_blur.borrow_mut().as_mut() {
            blur.clear_surface();
        }
    });

    Ok(())
}

pub fn sync_material(window: &WebviewWindow) {
    let Some(material) = window.try_state::<Mutex<Material>>() else {
        return;
    };
    let script = match *material.lock().unwrap() {
        Material::Opaque => "delete document.documentElement.dataset.trayPopoverMaterial;",
        Material::Tint => "document.documentElement.dataset.trayPopoverMaterial = 'linux-tint';",
        Material::Blur => "document.documentElement.dataset.trayPopoverMaterial = 'linux-blur';",
    };
    let _ = window.eval(script);
}

fn material(native: &gdk::Window, wayland_blur: &mut Option<wayland::Blur>) -> Material {
    if !native.screen().is_composited() || native.visual().depth() != 32 {
        return Material::Opaque;
    }

    let display = native.display();
    let blurred = if let Some(x11) = display.downcast_ref::<gdkx11::X11Display>() {
        request_x11_blur(x11, native).unwrap_or(false)
    } else if let Some(display) = display.downcast_ref::<gdkwayland::WaylandDisplay>() {
        if wayland_blur.is_none() {
            *wayland_blur = wayland::Blur::new(display);
        }
        wayland_blur.as_mut().is_some_and(|blur| blur.apply(native))
    } else {
        false
    };
    if blurred {
        Material::Blur
    } else {
        Material::Tint
    }
}

fn request_x11_blur(display: &gdkx11::X11Display, window: &gdk::Window) -> Option<bool> {
    let root = window
        .screen()
        .root_window()?
        .downcast::<gdkx11::X11Window>()
        .ok()?;
    let window = window.downcast_ref::<gdkx11::X11Window>()?;
    // SAFETY: GTK owns this live X11 display, root and client window. GTK calls this on its
    // main thread. The zero-length query reads only the property's type.
    unsafe {
        let display = display.xdisplay();
        let property = xlib::XInternAtom(
            display,
            c"_KDE_NET_WM_BLUR_BEHIND_REGION".as_ptr(),
            xlib::True,
        );
        if property == 0 {
            return Some(false);
        }
        let mut kind = 0;
        let mut format = 0;
        let mut items = 0;
        let mut remaining = 0;
        let mut data = ptr::null_mut();
        let status = xlib::XGetWindowProperty(
            display,
            root.xid(),
            property,
            0,
            0,
            xlib::False,
            xlib::AnyPropertyType as _,
            &mut kind,
            &mut format,
            &mut items,
            &mut remaining,
            &mut data,
        );
        if !data.is_null() {
            xlib::XFree(data.cast());
        }
        let supported = status == xlib::Success as i32 && kind != 0;
        if supported {
            // KWin interprets an empty CARDINAL property as the full window.
            xlib::XChangeProperty(
                display,
                window.xid(),
                property,
                xlib::XA_CARDINAL,
                32,
                xlib::PropModeReplace,
                ptr::null(),
                0,
            );
        } else {
            xlib::XDeleteProperty(display, window.xid(), property);
        }
        Some(supported)
    }
}
