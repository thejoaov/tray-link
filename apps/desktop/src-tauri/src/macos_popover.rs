use std::cell::{Cell, RefCell};

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSApplication, NSPopover, NSPopoverBehavior, NSStatusBarButton, NSViewController, NSWindow,
};
use objc2_foundation::{NSRectEdge, NSSize};
use tauri::tray::MouseButtonState;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

thread_local! {
    static NATIVE_POPOVER: RefCell<Option<NativePopover>> = const { RefCell::new(None) };
    static CONTENT_LOADED: Cell<bool> = const { Cell::new(false) };
    static SHOW_PENDING: Cell<bool> = const { Cell::new(false) };
}

struct NativePopover {
    popover: Retained<NSPopover>,
    button: Retained<NSStatusBarButton>,
    was_shown_on_mouse_down: bool,
}

pub fn install(window: WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    let tray = window
        .app_handle()
        .tray_by_id("tray-link")
        .ok_or("Missing tray icon")?;
    tray.with_inner_tray_icon(move |tray| -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("Popover setup must run on the main thread")?;
        let button = tray
            .ns_status_item()
            .and_then(|item| item.button(mtm))
            .ok_or("Missing tray status button")?;
        let host = window.ns_window().map_err(|error| error.to_string())?;
        // This is the NSWindow owned by Tauri, accessed on the AppKit thread.
        let host = unsafe { &*host.cast::<NSWindow>() };
        let content = host.contentView().ok_or("Missing Tauri window content")?;
        let controller = NSViewController::new(mtm);
        let popover = NSPopover::new(mtm);
        // Keep Tauri's webview and its container together so IPC and sizing still work.
        host.setContentView(None);
        controller.setView(&content);
        popover.setContentViewController(Some(&controller));
        popover.setBehavior(NSPopoverBehavior::Transient);
        crate::macos_inputs::install_drop_target(window.app_handle(), &button);
        NATIVE_POPOVER.replace(Some(NativePopover {
            popover,
            button,
            was_shown_on_mouse_down: false,
        }));
        show_pending(window.app_handle());
        Ok(())
    })??;
    Ok(())
}

impl NativePopover {
    fn show(&self, app: &AppHandle) {
        let Some(anchor_window) = self.button.window() else {
            return;
        };
        let application = NSApplication::sharedApplication(MainThreadMarker::from(&*self.button));
        if !application.isActive() {
            // AppKit can dismiss a transient popover as soon as its app loses activation.
            #[allow(deprecated)]
            application.activateIgnoringOtherApps(true);
        }
        self.popover.showRelativeToRect_ofView_preferredEdge(
            self.button.bounds(),
            &self.button,
            NSRectEdge::MinY,
        );
        if let Some(window) = self
            .popover
            .contentViewController()
            .and_then(|controller| controller.view().window())
        {
            window.makeKeyWindow();
        }
        if let (Some(screen), Some(window)) = (
            anchor_window.screen(),
            app.get_webview_window(crate::POPOVER),
        ) {
            let size = screen.frame().size;
            let _ = window.emit(
                "popoverFocused",
                serde_json::json!({
                    "screenSize": { "height": size.height, "width": size.width },
                }),
            );
        }
    }
}

pub fn show(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        NATIVE_POPOVER.with_borrow(|state| {
            if CONTENT_LOADED.get()
                && let Some(state) = state
            {
                state.show(&handle);
            } else {
                // AppKit can ignore an early presentation before the webview is ready.
                SHOW_PENDING.set(true);
            }
        });
    });
}

pub fn content_loaded(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        CONTENT_LOADED.set(true);
        show_pending(&handle);
    });
}

fn show_pending(app: &AppHandle) {
    if CONTENT_LOADED.get() && SHOW_PENDING.replace(false) {
        show(app);
    }
}

pub fn close(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        SHOW_PENDING.set(false);
        NATIVE_POPOVER.with_borrow(|state| {
            if let Some(state) = state {
                state.popover.close();
            }
        });
    });
}

pub fn resize(app: &AppHandle, width: f64, height: f64) -> Result<(), String> {
    app.run_on_main_thread(move || {
        NATIVE_POPOVER.with_borrow(|state| {
            if let Some(state) = state {
                state.popover.setContentSize(NSSize::new(width, height));
            }
        });
    })
    .map_err(|error| error.to_string())
}

pub fn tray_click(app: &AppHandle, button_state: MouseButtonState) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        NATIVE_POPOVER.with_borrow_mut(|state| {
            if let Some(state) = state {
                match button_state {
                    MouseButtonState::Down => {
                        state.was_shown_on_mouse_down = state.popover.isShown()
                    }
                    MouseButtonState::Up => {
                        SHOW_PENDING.set(false);
                        if close_on_mouse_up(
                            &mut state.was_shown_on_mouse_down,
                            state.popover.isShown(),
                        ) {
                            state.popover.close();
                        } else {
                            state.show(&handle);
                        }
                    }
                }
            }
        });
    });
}

fn close_on_mouse_up(was_shown_on_mouse_down: &mut bool, is_shown: bool) -> bool {
    // A transient popover can dismiss before the status item delivers mouse-up.
    std::mem::take(was_shown_on_mouse_down) || is_shown
}

#[cfg(test)]
mod tests {
    use super::close_on_mouse_up;

    #[test]
    fn closing_click_does_not_reopen_a_transient_popover() {
        let mut was_shown = true;
        assert!(close_on_mouse_up(&mut was_shown, false));
        assert!(!close_on_mouse_up(&mut was_shown, false));
        assert!(close_on_mouse_up(&mut was_shown, true));
    }
}
