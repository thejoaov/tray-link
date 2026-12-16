use std::{mem::size_of_val, ptr};
use tauri::WebviewWindow;
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
    },
};

pub fn apply_acrylic(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // Keep the opaque page background on Windows versions without this DWM attribute.
    if set_attribute(
        hwnd.0,
        DWMWA_SYSTEMBACKDROP_TYPE,
        DWMSBT_TRANSIENTWINDOW as u32,
    ) {
        set_attribute(hwnd.0, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
        let _ = window.eval(
            "document.documentElement.setAttribute('data-tray-popover-material', 'windows');",
        );
    }
}

fn set_attribute(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) -> bool {
    // SAFETY: The window owns this HWND. Both attributes read one 32-bit value during the call.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            ptr::from_ref(&value).cast(),
            size_of_val(&value) as u32,
        )
    };
    result >= 0
}
