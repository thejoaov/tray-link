use std::{
    ffi::{CStr, CString, c_char},
    sync::{OnceLock, mpsc},
};

use serde_json::Value;
use tauri::AppHandle;

use super::Result;

static EVENTS: OnceLock<mpsc::Sender<String>> = OnceLock::new();

unsafe extern "C" {
    fn tray_link_swift_install(callback: extern "C" fn(*const c_char));
    fn tray_link_swift_receive(message: *const c_char);
}

pub(super) fn install(app: &AppHandle) -> Result {
    let (send, events) = mpsc::channel();
    let handle = app.clone();
    std::thread::Builder::new()
        .name("tray-link-swift-ui".into())
        .spawn(move || {
            for event in events {
                super::receive(handle.clone(), event);
            }
        })
        .map_err(|error| error.to_string())?;
    EVENTS
        .set(send)
        .map_err(|_| "Native UI already installed")?;
    // SAFETY: Swift stores the Rust callback for the lifetime of the application.
    unsafe { tray_link_swift_install(receive) };
    Ok(())
}

pub(super) fn send(_: &AppHandle, message: Value) -> Result {
    let message = CString::new(message.to_string()).map_err(|error| error.to_string())?;
    // SAFETY: The string is valid for the call and Swift copies it before dispatching it.
    unsafe { tray_link_swift_receive(message.as_ptr()) };
    Ok(())
}

extern "C" fn receive(message: *const c_char) {
    let Some(events) = EVENTS.get() else {
        return;
    };
    if message.is_null() {
        return;
    }
    // SAFETY: Swift provides a NUL-terminated UTF-8 string valid for this call.
    let message = unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned();
    let _ = events.send(message);
}
