use std::path::PathBuf;

use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSDragOperation, NSDraggingDestination, NSDraggingInfo, NSEvent,
    NSPasteboard, NSPasteboardTypeFileURL, NSStatusBarButton, NSView,
};
use objc2_foundation::{NSArray, NSNotificationCenter, NSString, NSURL};
use tauri::{
    AppHandle, RunEvent, Wry,
    plugin::{Builder, TauriPlugin},
};

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("macos-inputs")
        .on_event(|app, event| match event {
            RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } => crate::macos_popover::show(app),
            RunEvent::Opened { urls, .. } => {
                open_files(
                    app,
                    urls.iter()
                        .filter_map(|url| url.to_file_path().ok())
                        .collect(),
                );
            }
            _ => {}
        })
        .build()
}

pub fn install_drop_target(app: &AppHandle, button: &NSStatusBarButton) {
    // tray-icon installs the view that handles the status button's mouse events last.
    // The child handles drags and forwards clicks to that same parent.
    let Some(target) = button.subviews().lastObject() else {
        eprintln!("Could not find the Tray Link status item's pointer view");
        return;
    };
    let mtm = MainThreadMarker::from(button);
    let view = mtm.alloc::<FileDropView>().set_ivars(DropTarget {
        app: app.clone(),
        pointer_view: Weak::new(&target),
    });
    // Initialize the NSView superclass with the status item's bounds.
    let view: Retained<FileDropView> =
        unsafe { msg_send![super(view), initWithFrame: target.bounds()] };
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    // NSPasteboardTypeFileURL is AppKit's immutable file URL type constant.
    view.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
    target.addSubview(&view);
}

struct DropTarget {
    app: AppHandle,
    pointer_view: Weak<NSView>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[name = "TrayLinkStatusFileDropView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = DropTarget]
    struct FileDropView;

    unsafe impl NSObjectProtocol for FileDropView {}

    impl FileDropView {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.mouseDown(event);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.mouseUp(event);
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.rightMouseDown(event);
            }
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.rightMouseUp(event);
            }
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.otherMouseDown(event);
            }
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            if let Some(target) = self.ivars().pointer_view.load() {
                target.otherMouseUp(event);
            }
        }
    }

    unsafe impl NSDraggingDestination for FileDropView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            if accepted_drop(&paths_from_pasteboard(&sender.draggingPasteboard())) {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            }
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            accepted_drop(&paths_from_pasteboard(&sender.draggingPasteboard()))
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let paths = paths_from_pasteboard(&sender.draggingPasteboard());
            if accepted_drop(&paths) {
                open_files(&self.ivars().app, paths);
                true
            } else {
                false
            }
        }
    }
);

fn paths_from_pasteboard(pasteboard: &NSPasteboard) -> Vec<PathBuf> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    // NSURL implements NSPasteboardReading, and no reading options are supplied.
    let Some(objects) = (unsafe { pasteboard.readObjectsForClasses_options(&classes, None) })
    else {
        return Vec::new();
    };
    objects
        .iter()
        .map(|object| {
            let url = object.downcast::<NSURL>().ok()?;
            if !url.isFileURL() {
                return None;
            }
            url.path().map(|path| PathBuf::from(path.to_string()))
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

fn accepted_drop(paths: &[PathBuf]) -> bool {
    !paths.is_empty()
        && paths.iter().all(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "apk" | "ipa" | "app" | "gz"
                    )
                })
        })
}

fn open_files(app: &AppHandle, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    crate::macos_popover::show(app);
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("TrayLink_OnOpenFile");
    for path in paths {
        let path = NSString::from_str(&path.to_string_lossy());
        // The native app's file-open notification carries the path as an NSString.
        unsafe { center.postNotificationName_object(&name, Some(&path)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_app_kit::NSPasteboardWriting;

    #[test]
    fn accepts_native_app_artifacts_only_as_a_complete_drop() {
        let artifacts =
            ["demo.APK", "build.iPa", "Tray Link.app", "release.tar.gz"].map(PathBuf::from);
        assert!(accepted_drop(&artifacts));
        assert!(!accepted_drop(&[]));
        assert!(!accepted_drop(&[
            artifacts[0].clone(),
            PathBuf::from("notes.txt")
        ]));
    }

    #[test]
    fn reads_multiple_native_file_urls_and_preserves_file_identity() {
        let directory = tempfile::tempdir().unwrap();
        let files = [
            directory.path().join("Olá 100%.ipa"),
            directory.path().join("Tray Link.app"),
        ];
        std::fs::write(&files[0], []).unwrap();
        std::fs::create_dir(&files[1]).unwrap();
        let urls = files
            .each_ref()
            .map(|file| NSURL::fileURLWithPath(&NSString::from_str(file.to_str().unwrap())));
        let writing = urls
            .iter()
            .map(|url| ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&**url))
            .collect::<Vec<_>>();
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        assert!(pasteboard.writeObjects(&NSArray::from_slice(&writing)));
        let received = paths_from_pasteboard(&pasteboard);
        pasteboard.clearContents();
        let canonical_paths = |items: &[PathBuf]| {
            items
                .iter()
                .map(|path| path.canonicalize().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(canonical_paths(&received), canonical_paths(&files));
    }
}
