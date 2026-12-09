use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSButton, NSControl, NSControlStateValueOn, NSPopUpButton, NSScrollView, NSSwitch,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tray_core::storage::Store;

use super::ui;
use crate::local_views::PREFERENCES;
use crate::popover::view::PRESET_COLORS;
use crate::settings::data;

fn locale(app: &AppHandle) -> &'static str {
    let config = app.state::<Store>().read().unwrap_or_default();
    crate::local_views::locale(config.get(PREFERENCES))
}

fn t(app: &AppHandle, key: &str) -> String {
    crate::settings::view::text(locale(app), key).to_owned()
}

fn sheet_window(mtm: MainThreadMarker, title: &str, width: f64, height: f64) -> Retained<NSWindow> {
    let size = NSSize::new(width, height);
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSWindowStyleMask::Titled,
            objc2_app_kit::NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(title));
    window
}

pub(crate) fn present<T: 'static>(
    app: &AppHandle,
    sheet: &NSWindow,
    controller: Retained<T>,
) {
    activate();
    if let Some(parent) = super::settings::window() {
        parent.beginSheet_completionHandler(sheet, None);
    } else {
        sheet.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        sheet.center();
        sheet.makeKeyAndOrderFront(None);
    }
    SHEETS.with_borrow_mut(|sheets| {
        *sheets = vec![(sheet.retain(), Box::new(controller))];
    });
    let _ = app;
}

pub(crate) fn dismiss(sheet: &NSWindow) {
    if let Some(parent) = super::settings::window() {
        parent.endSheet(sheet);
    }
    sheet.orderOut(None);
}

fn finish(app: &AppHandle, sheet: &NSWindow) {
    dismiss(sheet);
    let _ = super::settings::refresh(app);
}

fn activate() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let application = objc2_app_kit::NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    application.activateIgnoringOtherApps(true);
}

pub(crate) fn alert(app: &AppHandle, message: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    alert.runModal();
    let _ = app;
}

pub(crate) fn notice(app: &AppHandle, message: &str) {
    alert(app, message);
}

fn confirm_with(
    _app: &AppHandle,
    message: &str,
    detail: Option<&str>,
    ok: &str,
    cancel: &str,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    if let Some(detail) = detail {
        alert.setInformativeText(&NSString::from_str(detail));
    }
    alert.setAlertStyle(objc2_app_kit::NSAlertStyle::Critical);
    let button = alert.addButtonWithTitle(&NSString::from_str(ok));
    button.setHasDestructiveAction(true);
    alert.addButtonWithTitle(&NSString::from_str(cancel));
    alert.runModal() == 1000
}

define_class!(
    /// Container whose origin is the top-left corner.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

fn field_row(
    mtm: MainThreadMarker,
    parent: &NSView,
    label: &str,
    field: &NSTextField,
    y: f64,
    width: f64,
) {
    let caption = ui::label(mtm, label, 12.0, true, true);
    ui::place(&caption, 22.0, y, width - 44.0, 16.0);
    parent.addSubview(&caption);
    ui::place(field, 22.0, y + 18.0, width - 44.0, 24.0);
    parent.addSubview(field);
}

fn hint(mtm: MainThreadMarker, parent: &NSView, text: &str, y: f64, width: f64) {
    let label = ui::wrapping_label(mtm, text, 11.0, true);
    ui::place(&label, 22.0, y, width - 44.0, 30.0);
    parent.addSubview(&label);
}

// Tag editor

struct TagIvars {
    app: AppHandle,
    old: String,
    name: Retained<NSTextField>,
    color: RefCell<String>,
    swatches: RefCell<Vec<(String, Retained<NSButton>)>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TagIvars]
    struct TagController;

    impl TagController {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &NSControl) {
            match sender.tag() {
                0 => self.save(),
                1 => {
                    if let Some(sheet) = sender.window() {
                        dismiss(&sheet);
                        let _ = super::settings::refresh(&self.ivars().app);
                    }
                }
                index => self.choose(index as usize - 2),
            }
        }
    }
);

impl TagController {
    fn save(&self) {
        let app = self.ivars().app.clone();
        let name = self.ivars().name.stringValue().to_string();
        let color = self.ivars().color.borrow().clone();
        if name.trim().is_empty() {
            let field = &self.ivars().name;
            if let Some(window) = field.window() {
                window.makeFirstResponder(Some(field));
            }
            return;
        }
        let store = app.state::<Store>();
        if let Err(error) = data::change_tag(&store, &self.ivars().old, Some((&name, &color))) {
            alert(&app, &error);
            return;
        }
        let _ = crate::settings::preferences_changed(&app);
        if let Some(sheet) = self.ivars().name.window() {
            finish(&app, &sheet);
        }
    }

    fn choose(&self, index: usize) {
        let swatches = self.ivars().swatches.borrow();
        let Some((color, _)) = swatches.get(index) else {
            return;
        };
        *self.ivars().color.borrow_mut() = color.clone();
        let selected = self.ivars().color.borrow().clone();
        for (value, button) in swatches.iter() {
            let chosen = value == &selected;
            let image = ui::image(
                MainThreadMarker::new().expect("tag editor runs on the main thread"),
                "checkmark",
            );
            button.setImage(if chosen { image.as_deref() } else { None });
            button.setContentTintColor(Some(&objc2_app_kit::NSColor::whiteColor()));
            if let Some(layer) = button.layer() {
                layer.setBorderWidth(if chosen { 2.0 } else { 0.0 });
                let appearance: Retained<objc2_app_kit::NSAppearance> =
                    unsafe { msg_send![&*button, effectiveAppearance] };
                let dark = appearance.name().to_string().contains("Dark");
                let ring = if dark {
                    objc2_app_kit::NSColor::whiteColor()
                } else {
                    objc2_app_kit::NSColor::blackColor()
                };
                layer.setBorderColor(Some(&ring.CGColor()));
            }
        }
    }
}

pub(crate) fn tag_editor(app: &AppHandle, tag: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if super::settings::window().is_none() {
        return;
    }
    let (name, color) = crate::popover::view::tag_parts(tag);
    let label = t(app, "editTag");
    let sheet = sheet_window(mtm, &label, 380.0, 210.0);
    let content = FlippedView::new(mtm);
    ui::place(&content, 0.0, 0.0, 380.0, 210.0);
    let heading = ui::label(mtm, &label, 15.0, true, false);
    ui::place(&heading, 22.0, 14.0, 336.0, 20.0);
    content.addSubview(&heading);
    sheet.setContentView(Some(&content));

    let field = ui::text_field(mtm, name, "");
    field_row(mtm, &content, &t(app, "tagName"), &field, 44.0, 380.0);

    let mut swatches = Vec::new();
    let current = color.unwrap_or(PRESET_COLORS[0]);
    let mut x = 22.0;
    for hex in PRESET_COLORS {
        let swatch = ui::swatch(mtm, hex, hex == current);
        ui::place(&swatch, x, 118.0, 24.0, 24.0);
        content.addSubview(&swatch);
        swatches.push((hex.to_string(), swatch));
        x += 30.0;
    }

    let controller = {
        let this = TagController::alloc(mtm).set_ivars(TagIvars {
            app: app.clone(),
            old: tag.to_owned(),
            name: field.clone(),
            color: RefCell::new(current.to_string()),
            swatches: RefCell::new(Vec::new()),
        });
        let controller: Retained<TagController> = unsafe { msg_send![super(this), init] };
        *controller.ivars().swatches.borrow_mut() = swatches;
        controller
    };
    for (index, (_, swatch)) in controller.ivars().swatches.borrow().iter().enumerate() {
        unsafe {
            swatch.setTag(index as isize + 2);
            swatch.setTarget(Some(&controller));
            swatch.setAction(Some(sel!(pressed:)));
        }
    }
    let save = ui::button(mtm, &t(app, "save"));
    save.setKeyEquivalent(&NSString::from_str("\r"));
    ui::place(&save, 380.0 - 22.0 - 90.0, 156.0, 90.0, 32.0);
    let cancel = ui::button(mtm, &t(app, "cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    ui::place(&cancel, 380.0 - 22.0 - 90.0 - 8.0 - 90.0, 156.0, 90.0, 32.0);
    for (button, tag) in [(&save, 0isize), (&cancel, 1)] {
        unsafe {
            button.setTag(tag);
            button.setTarget(Some(&controller));
            button.setAction(Some(sel!(pressed:)));
        }
        content.addSubview(button);
    }
    present(app, &sheet, controller);
}

type RetainedSheet = (Retained<NSWindow>, Box<dyn std::any::Any>);

thread_local! {
    static SHEETS: RefCell<Vec<RetainedSheet>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn confirm_remove_tag(app: &AppHandle, tag: &str) {
    let message = t(app, "deleteTagConfirmation");
    let name = crate::popover::view::tag_parts(tag).0.to_owned();
    if !confirm_with(&app, &message, Some(&name), &t(app, "remove"), &t(app, "cancel")) {
        return;
    }
    let store = app.state::<Store>();
    if let Err(error) = data::change_tag(&store, tag, None) {
        alert(app, &error);
        return;
    }
    let _ = crate::settings::preferences_changed(app);
    let _ = super::settings::refresh(app);
}

// Tool editor

struct ToolIvars {
    app: AppHandle,
    kind: crate::tool_forms::ToolKind,
    name: Retained<NSTextField>,
    binary: Retained<NSTextField>,
    command: Retained<NSTextField>,
    flags: Retained<NSTextField>,
    icon: Retained<NSTextField>,
    original: Option<String>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ToolIvars]
    struct ToolController;

    impl ToolController {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &NSControl) {
            match sender.tag() {
                0 => {
                    if let Some(path) = crate::tool_forms::native_pick_icon(&self.ivars().app) {
                        self.ivars().icon.setStringValue(&NSString::from_str(&path));
                    }
                }
                1 => self.save(),
                _ => {
                    if let Some(sheet) = sender.window() {
                        dismiss(&sheet);
                    }
                }
            }
        }
    }
);

impl ToolController {
    fn save(&self) {
        let app = self.ivars().app.clone();
        let draft = crate::tool_forms::ToolDraft::new(
            self.ivars().name.stringValue().to_string(),
            self.ivars().binary.stringValue().to_string(),
            self.ivars().command.stringValue().to_string(),
            self.ivars().icon.stringValue().to_string(),
            self.ivars().flags.stringValue().to_string(),
            self.ivars().original.clone(),
        );
        if let Err(error) = crate::tool_forms::native_save(&app, self.ivars().kind, draft) {
            alert(&app, &error);
            return;
        }
        if let Some(sheet) = self.ivars().name.window() {
            finish(&app, &sheet);
        }
    }
}

pub(crate) fn tool_editor(
    app: &AppHandle,
    kind: crate::tool_forms::ToolKind,
    command: Option<String>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let store = app.state::<Store>();
    let config = store.read().unwrap_or_default();
    let prefs = config.get(PREFERENCES).unwrap_or(&Value::Null);
    let existing = command
        .as_deref()
        .and_then(|command| {
            prefs[kind.custom_key()]
                .as_array()
                .and_then(|list| list.iter().find(|entry| entry["command"] == command))
        })
        .cloned();
    let value = |key: &str| {
        existing
            .as_ref()
            .and_then(|entry| entry[key].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let key = match (kind, existing.is_some()) {
        (crate::tool_forms::ToolKind::Editor, false) => "addCustomEditor",
        (crate::tool_forms::ToolKind::Editor, true) => "editCustomEditor",
        (crate::tool_forms::ToolKind::Terminal, false) => "addCustomTerminal",
        (crate::tool_forms::ToolKind::Terminal, true) => "editCustomTerminal",
        (crate::tool_forms::ToolKind::Ai, false) => "addCustomAiTool",
        (crate::tool_forms::ToolKind::Ai, true) => "editCustomAiTool",
    };
    let title = t(app, key);
    let sheet = sheet_window(mtm, &title, 440.0, 400.0);
    let content = FlippedView::new(mtm);
    ui::place(&content, 0.0, 0.0, 440.0, 400.0);
    let heading = ui::label(mtm, &title, 15.0, true, false);
    ui::place(&heading, 22.0, 14.0, 396.0, 20.0);
    content.addSubview(&heading);
    sheet.setContentView(Some(&content));

    let name = ui::text_field(mtm, &value("name"), &kind.examples()[0]);
    let binary = ui::text_field(mtm, &value("binary"), &kind.examples()[1]);
    let command_field = ui::text_field(mtm, &value("command"), &kind.examples()[2]);
    let flags = ui::text_field(mtm, &value("flags"), "--mode=desktop --log-level all");
    let editing = existing.is_some();
    let has_icon = !value("iconPath").is_empty();
    let icon_placeholder = if editing && has_icon {
        t(app, "keepCustomToolIcon")
    } else {
        kind.examples()[3].to_string()
    };
    let icon = ui::text_field(mtm, "", &icon_placeholder);
    let mut y = 46.0;
    for (label, field) in [
        (t(app, "name"), &name),
        (t(app, "binary"), &binary),
        (t(app, "openCommandTemplate"), &command_field),
    ] {
        field_row(mtm, &content, &label, field, y, 440.0);
        y += 58.0;
    }
    field_row(mtm, &content, &t(app, "toolFlags"), &flags, y, 440.0);
    y += 44.0;
    hint(mtm, &content, &t(app, "toolFlagsHint"), y, 440.0);
    y += 22.0;
    field_row(mtm, &content, &t(app, "appIconSource"), &icon, y, 440.0);
    y += 42.0;
    if editing {
        hint(mtm, &content, &t(app, "keepCustomToolIcon"), y, 440.0);
    }
    y += 6.0;

    let controller = {
        let this = ToolController::alloc(mtm).set_ivars(ToolIvars {
            app: app.clone(),
            kind,
            name: name.clone(),
            binary,
            command: command_field,
            flags,
            icon: icon.clone(),
            original: existing
                .as_ref()
                .and_then(|entry| entry["command"].as_str())
                .map(str::to_owned),
        });
        let controller: Retained<ToolController> = unsafe { msg_send![super(this), init] };
        controller
    };
    let choose = ui::button(mtm, &t(app, "chooseAppIcon"));
    let choose_width = (choose.frame().size.width + 24.0).max(132.0);
    ui::place(&choose, 418.0 - choose_width, y - 36.0, choose_width, 30.0);
    ui::place(&icon, 22.0, y - 34.0, 418.0 - choose_width - 34.0, 24.0);
    unsafe {
        choose.setTag(0);
        choose.setTarget(Some(&controller));
        choose.setAction(Some(sel!(pressed:)));
    }
    content.addSubview(&choose);
    let save = ui::button(mtm, &t(app, "save"));
    save.setKeyEquivalent(&NSString::from_str("\r"));
    ui::place(&save, 440.0 - 22.0 - 90.0, y + 6.0, 90.0, 32.0);
    let cancel = ui::button(mtm, &t(app, "cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    ui::place(&cancel, 440.0 - 22.0 - 90.0 - 8.0 - 90.0, y + 6.0, 90.0, 32.0);
    for (button, tag) in [(&save, 1isize), (&cancel, 2)] {
        unsafe {
            button.setTag(tag);
            button.setTarget(Some(&controller));
            button.setAction(Some(sel!(pressed:)));
        }
        content.addSubview(button);
    }
    present(app, &sheet, controller);
}

// Remote project editor

struct RemoteIvars {
    app: AppHandle,
    name: Retained<NSTextField>,
    transport: Retained<NSPopUpButton>,
    target: Retained<NSTextField>,
    path: Retained<NSTextField>,
    target_caption: Retained<NSTextField>,
    hint: Retained<NSTextField>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RemoteIvars]
    struct RemoteController;

    impl RemoteController {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &NSControl) {
            match sender.tag() {
                0 => self.save(),
                _ => {
                    if let Some(sheet) = sender.window() {
                        dismiss(&sheet);
                    }
                }
            }
        }

        #[unsafe(method(transportChanged:))]
        fn transport_changed(&self, _sender: &NSPopUpButton) {
            let ssh = self.ivars().transport.indexOfSelectedItem() == 0;
            let key = if ssh { "sshTarget" } else { "wslTarget" };
            self.ivars()
                .target_caption
                .setStringValue(&NSString::from_str(&t(&self.ivars().app, key)));
            let hint = if ssh { "sshHint" } else { "wslHint" };
            self.ivars()
                .hint
                .setStringValue(&NSString::from_str(&t(&self.ivars().app, hint)));
            self.ivars().target.setStringValue(&NSString::from_str(""));
        }
    }
);

impl RemoteController {
    fn save(&self) {
        let app = self.ivars().app.clone();
        let transport = if self.ivars().transport.indexOfSelectedItem() == 0 {
            "ssh"
        } else {
            "wsl"
        };
        let draft = crate::remote_projects::Draft::new(
            self.ivars().name.stringValue().to_string(),
            transport.into(),
            self.ivars().target.stringValue().to_string(),
            self.ivars().path.stringValue().to_string(),
        );
        if let Err(error) = crate::remote_projects::native_save(&app, draft) {
            alert(&app, &error);
            return;
        }
        if let Some(sheet) = self.ivars().name.window() {
            finish(&app, &sheet);
        }
    }
}

pub(crate) fn remote_project(app: &AppHandle) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let title = t(app, "addRemoteProject");
    let sheet = sheet_window(mtm, &title, 440.0, 400.0);
    let content = FlippedView::new(mtm);
    ui::place(&content, 0.0, 0.0, 440.0, 400.0);
    let heading = ui::label(mtm, &title, 15.0, true, false);
    ui::place(&heading, 22.0, 14.0, 396.0, 20.0);
    content.addSubview(&heading);
    sheet.setContentView(Some(&content));

    let name = ui::text_field(mtm, "", "");
    let target = ui::text_field(mtm, "", "dev-server");
    let path = ui::text_field(mtm, "", "/home/dev/project");
    let mut transports = vec![("SSH".to_string(), "ssh".to_string())];
    if cfg!(windows) {
        transports.push(("WSL".into(), "wsl".into()));
    }
    let transport = ui::popup(mtm, &transports, 0);
    transport.setFrame(NSRect::new(
        NSPoint::new(22.0, 120.0),
        NSSize::new(396.0, 24.0),
    ));
    content.addSubview(&transport);
    field_row(mtm, &content, &t(app, "remoteProjectName"), &name, 46.0, 440.0);
    let caption = ui::label(mtm, &t(app, "remoteConnection"), 12.0, true, true);
    ui::place(&caption, 22.0, 102.0, 396.0, 16.0);
    content.addSubview(&caption);
    let target_caption = ui::label(mtm, &t(app, "sshTarget"), 12.0, true, true);
    ui::place(&target_caption, 22.0, 156.0, 396.0, 16.0);
    content.addSubview(&target_caption);
    ui::place(&target, 22.0, 174.0, 396.0, 24.0);
    content.addSubview(&target);
    let hint_label = ui::wrapping_label(mtm, &t(app, "sshHint"), 11.0, true);
    ui::place(&hint_label, 22.0, 200.0, 396.0, 30.0);
    content.addSubview(&hint_label);
    field_row(mtm, &content, &t(app, "remoteFolder"), &path, 236.0, 440.0);

    let controller = {
        let this = RemoteController::alloc(mtm).set_ivars(RemoteIvars {
            app: app.clone(),
            name: name.clone(),
            transport: transport.clone(),
            target,
            path,
            target_caption,
            hint: hint_label,
        });
        let controller: Retained<RemoteController> = unsafe { msg_send![super(this), init] };
        controller
    };
    unsafe {
        transport.setTarget(Some(&controller));
        transport.setAction(Some(sel!(transportChanged:)));
    }
    let save = ui::button(mtm, &t(app, "save"));
    save.setKeyEquivalent(&NSString::from_str("\r"));
    ui::place(&save, 440.0 - 22.0 - 90.0, 286.0, 90.0, 32.0);
    let cancel = ui::button(mtm, &t(app, "cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    ui::place(&cancel, 440.0 - 22.0 - 90.0 - 8.0 - 90.0, 286.0, 90.0, 32.0);
    for (button, tag) in [(&save, 0isize), (&cancel, 1)] {
        unsafe {
            button.setTag(tag);
            button.setTarget(Some(&controller));
            button.setAction(Some(sel!(pressed:)));
        }
        content.addSubview(button);
    }
    present(app, &sheet, controller);
}

// Project removal

pub(crate) fn confirm_removal(app: &AppHandle) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some((name, local, default_delete)) = crate::project_removal::pending_summary(app) else {
        return;
    };
    activate();
    let dialog = NSAlert::new(mtm);
    dialog.setMessageText(&NSString::from_str(&t(app, "removeProjectTitle")));
    dialog.setInformativeText(&NSString::from_str(&name));
    dialog.setAlertStyle(objc2_app_kit::NSAlertStyle::Critical);
    let remove = dialog.addButtonWithTitle(&NSString::from_str(&t(app, "remove")));
    remove.setHasDestructiveAction(true);
    dialog.addButtonWithTitle(&NSString::from_str(&t(app, "cancel")));
    let delete = ui::switch(mtm, default_delete, true);
    if local {
        let holder = FlippedView::new(mtm);
        ui::place(&holder, 0.0, 0.0, 260.0, 28.0);
        let label = ui::label(mtm, &t(app, "deleteFilesFromDisk"), 13.0, false, false);
        ui::place(&label, 0.0, 4.0, 190.0, 20.0);
        holder.addSubview(&label);
        ui::place(&delete, 210.0, 2.0, 44.0, 24.0);
        holder.addSubview(&delete);
        dialog.setAccessoryView(Some(&holder));
    }
    let response = dialog.runModal();
    if response != 1000 {
        crate::project_removal::native_cancel(app);
        return;
    }
    let delete_from_disk = local && delete.state() == NSControlStateValueOn;
    if let Err(error) = crate::project_removal::native_confirm(app, delete_from_disk) {
        alert(app, &error);
    }
    let _ = app.emit_to(crate::POPOVER, "popoverDataChanged", ());
}

// Library backup

#[derive(Default)]
struct BackupState {
    token: String,
    filename: String,
    rows: Vec<BackupRow>,
    preferences: bool,
    custom_tools: bool,
    count_text: String,
    summary: String,
}

struct BackupRow {
    id: String,
    name: String,
    remote: bool,
    path: String,
    available: bool,
    duplicate: bool,
    skip: bool,
    replacement: Option<String>,
}

thread_local! {
    static BACKUP: RefCell<BackupState> = RefCell::new(BackupState::default());
    static BACKUP_UI: RefCell<Vec<BackupRowUi>> = const { RefCell::new(Vec::new()) };
}

struct BackupRowUi {
    path: Retained<NSTextField>,
    missing: Retained<NSTextField>,
    _choose: Retained<objc2_app_kit::NSButton>,
    skip: Retained<NSSwitch>,
}

pub(crate) fn backup_restore(app: &AppHandle) {
    if super::settings::window().is_none() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let title = t(app, "restoreLibrary");
    let state = BACKUP.with_borrow(|state| state.token.clone());
    let has_preview = !state.is_empty();
    let height = if has_preview { 600.0 } else { 220.0 };
    let sheet_title = title.clone();
    let sheet = sheet_window(mtm, &title, 560.0, height);
    let content = FlippedView::new(mtm);
    ui::place(&content, 0.0, 0.0, 560.0, height);
    sheet.setContentView(Some(&content));

    let heading = ui::label(mtm, &sheet_title, 15.0, true, false);
    ui::place(&heading, 22.0, 14.0, 516.0, 20.0);
    content.addSubview(&heading);
    let hint = ui::wrapping_label(mtm, &t(app, "backupRestoreHint"), 12.0, true);
    ui::place(&hint, 22.0, 42.0, 516.0, 32.0);
    content.addSubview(&hint);

    let state = BACKUP.with_borrow(|state| BackupState {
        token: state.token.clone(),
        filename: state.filename.clone(),
        rows: state
            .rows
            .iter()
            .map(|row| BackupRow {
                id: row.id.clone(),
                name: row.name.clone(),
                remote: row.remote,
                path: row.path.clone(),
                available: row.available,
                duplicate: row.duplicate,
                skip: row.skip,
                replacement: row.replacement.clone(),
            })
            .collect(),
        preferences: state.preferences,
        custom_tools: state.custom_tools,
        count_text: state.count_text.clone(),
        summary: state.summary.clone(),
    });
    let filename_text = state.filename.as_str();
    let filename = ui::label(mtm, filename_text, 11.0, false, true);
    ui::place(&filename, 22.0, 82.0, 330.0, 16.0);
    content.addSubview(&filename);

    let controller = {
        let this = BackupController::alloc(mtm).set_ivars(BackupIvars {
            app: app.clone(),
            restore: RefCell::new(None),
            preferences: RefCell::new(None),
            custom: RefCell::new(None),
            counts: RefCell::new(None),
        });
        let controller: Retained<BackupController> = unsafe { msg_send![super(this), init] };
        controller
    };

    let choose = ui::button(mtm, &t(app, "chooseBackup"));
    let choose_width = choose.frame().size.width.max(110.0) + 20.0;
    ui::place(&choose, 538.0 - choose_width, 76.0, choose_width, 30.0);
    unsafe {
        choose.setTag(0);
        choose.setTarget(Some(&controller));
        choose.setAction(Some(sel!(pressed:)));
    }
    content.addSubview(&choose);

    let mut switches = Vec::new();
    if has_preview {
        let counts = ui::label(mtm, &state.count_text, 12.0, false, false);
        ui::place(&counts, 22.0, 112.0, 300.0, 16.0);
        content.addSubview(&counts);
        *controller.ivars().counts.borrow_mut() = Some(counts.clone());

        let scroll = NSScrollView::new(mtm);
        ui::place(&scroll, 22.0, 134.0, 516.0, 300.0);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        scroll.setDrawsBackground(true);
        let list = FlippedView::new(mtm);
        let row_height = 58.0;
        ui::place(
            &list,
            0.0,
            0.0,
            516.0,
            (state.rows.len() as f64 * row_height).max(1.0),
        );
        let mut y = 0.0;
        let mut rows_ui = Vec::new();
        for (index, row) in state.rows.iter().enumerate() {
            let number = ui::label(mtm, &format!("{}", index + 1), 11.0, false, true);
            ui::place(&number, 8.0, y + 10.0, 20.0, 14.0);
            list.addSubview(&number);
            let name = ui::label(mtm, &row.name, 12.0, true, false);
            if let Some(cell) = name.cell() {
                cell.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
            }
            ui::place(&name, 30.0, y + 6.0, 232.0, 16.0);
            list.addSubview(&name);
            let path = ui::label(mtm, &row.path, 10.0, false, true);
            if let Some(cell) = path.cell() {
                cell.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
            }
            ui::place(&path, 30.0, y + 24.0, 232.0, 14.0);
            list.addSubview(&path);
            let missing_text = t(app, "backupMissingFolder");
            let duplicate_text = t(app, "backupDuplicate");
            let missing_value = if row.remote || row.available || row.replacement.is_some() {
                if row.duplicate {
                    duplicate_text.as_str()
                } else {
                    ""
                }
            } else {
                missing_text.as_str()
            };
            let missing = ui::label(mtm, missing_value, 10.0, false, true);
            if !missing_value.is_empty() && !row.duplicate {
                missing.setTextColor(Some(&objc2_app_kit::NSColor::systemOrangeColor()));
            }
            ui::place(&missing, 30.0, y + 40.0, 230.0, 14.0);
            list.addSubview(&missing);
            let choose = ui::button(mtm, &t(app, "chooseBackupFolder"));
            ui::place(&choose, 272.0, y + 16.0, 140.0, 28.0);
            unsafe {
                choose.setTag(index as isize + 10);
                choose.setTarget(Some(&controller));
                choose.setAction(Some(sel!(pressed:)));
            }
            choose.setEnabled(!row.remote);
            list.addSubview(&choose);
            let skip = ui::switch(mtm, row.skip, true);
            ui::place(&skip, 466.0, y + 18.0, 44.0, 24.0);
            unsafe {
                skip.setTag(index as isize + 1000);
                skip.setTarget(Some(&controller));
                skip.setAction(Some(sel!(toggled:)));
            }
            list.addSubview(&skip);
            switches.push(skip.clone());
            let skip_label = ui::label(mtm, &t(app, "skipBackupProject"), 10.0, false, true);
            ui::place(&skip_label, 428.0, y + 22.0, 38.0, 14.0);
            list.addSubview(&skip_label);
            if index > 0 {
                ui::separator(mtm, &list, 30.0, y - 0.5, 476.0);
            }
            rows_ui.push(BackupRowUi {
                path,
                missing,
                _choose: choose,
                skip: skip.clone(),
            });
            y += row_height;
        }
        scroll.setDocumentView(Some(&list));
        content.addSubview(&scroll);
        BACKUP_UI.with_borrow_mut(|ui| *ui = rows_ui);
    }

    if !has_preview {
        let restore = ui::button(mtm, &t(app, "restoreLibrary"));
        let buttons_y = height - 52.0;
        ui::place(&restore, 538.0 - 120.0, buttons_y, 120.0, 32.0);
        let cancel = ui::button(mtm, &t(app, "cancel"));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
        ui::place(&cancel, 538.0 - 120.0 - 8.0 - 90.0, buttons_y, 90.0, 32.0);
        for (button, tag) in [(&restore, 1isize), (&cancel, 2)] {
            unsafe {
                button.setTag(tag);
                button.setTarget(Some(&controller));
                button.setAction(Some(sel!(pressed:)));
            }
            content.addSubview(button);
        }
        restore.setEnabled(false);
        present(app, &sheet, controller);
        return;
    }
    let trust = ui::wrapping_label(mtm, &t(app, "backupTrustHint"), 10.0, true);
    ui::place(&trust, 22.0, 512.0, 516.0, 28.0);
    content.addSubview(&trust);
    let preferences = ui::switch(mtm, has_preview, has_preview);
    ui::place(&preferences, 22.0, 448.0, 44.0, 24.0);
    unsafe {
        preferences.setTag(2000);
        preferences.setTarget(Some(&controller));
        preferences.setAction(Some(sel!(toggled:)));
    }
    content.addSubview(&preferences);
    let preferences_label = ui::label(mtm, &t(app, "restorePreferences"), 12.0, false, false);
    ui::place(&preferences_label, 74.0, 450.0, 300.0, 18.0);
    content.addSubview(&preferences_label);

    let custom = ui::switch(mtm, false, has_preview);
    ui::place(&custom, 22.0, 482.0, 44.0, 24.0);
    unsafe {
        custom.setTag(2001);
        custom.setTarget(Some(&controller));
        custom.setAction(Some(sel!(toggled:)));
    }
    content.addSubview(&custom);
    let custom_label = ui::label(mtm, &t(app, "restoreCustomTools"), 12.0, false, false);
    ui::place(&custom_label, 74.0, 484.0, 300.0, 18.0);
    content.addSubview(&custom_label);

    let restore = ui::button(mtm, &t(app, "restoreLibrary"));
    restore.setKeyEquivalent(&NSString::from_str("\r"));
    let buttons_y = height - 52.0;
    ui::place(&restore, 538.0 - 120.0, buttons_y, 120.0, 32.0);
    let cancel = ui::button(mtm, &t(app, "cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    ui::place(&cancel, 538.0 - 120.0 - 8.0 - 90.0, buttons_y, 90.0, 32.0);
    for (button, tag) in [(&restore, 1isize), (&cancel, 2)] {
        unsafe {
            button.setTag(tag);
            button.setTarget(Some(&controller));
            button.setAction(Some(sel!(pressed:)));
        }
        content.addSubview(button);
    }
    restore.setEnabled(
        has_preview
            && tray_core::screen_draft::restore_enabled(true, &rows_json(&state.rows)),
    );
    *controller.ivars().restore.borrow_mut() = Some(restore.clone());
    *controller.ivars().preferences.borrow_mut() = Some(preferences.clone());
    *controller.ivars().custom.borrow_mut() = Some(custom.clone());
    present(app, &sheet, controller);
}

struct BackupIvars {
    app: AppHandle,
    restore: RefCell<Option<Retained<objc2_app_kit::NSButton>>>,
    preferences: RefCell<Option<Retained<NSSwitch>>>,
    custom: RefCell<Option<Retained<NSSwitch>>>,
    counts: RefCell<Option<Retained<NSTextField>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BackupIvars]
    struct BackupController;

    impl BackupController {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &NSControl) {
            let tag = sender.tag();
            match tag {
                0 => self.choose_file(sender),
                1 => self.restore(),
                2 => {
                    crate::backup::native_cancel(&self.ivars().app);
                    BACKUP.with_borrow_mut(|state| *state = BackupState::default());
                    if let Some(sheet) = sender.window() {
                        dismiss(&sheet);
                    }
                }
                _ => {
                    let index = tag as usize - 10;
                    self.choose_folder(index);
                }
            }
        }

        #[unsafe(method(toggled:))]
        fn toggled(&self, sender: &NSSwitch) {
            let tag = sender.tag();
            let on = sender.state() == NSControlStateValueOn;
            if tag == 2000 {
                BACKUP.with_borrow_mut(|state| state.preferences = on);
                if let Some(custom) = self.ivars().custom.borrow().as_ref() {
                    custom.setEnabled(on);
                    if !on {
                        custom.setState(objc2_app_kit::NSControlStateValueOff);
                    }
                }
                if !on {
                    BACKUP.with_borrow_mut(|state| state.custom_tools = false);
                }
            } else if tag == 2001 {
                BACKUP.with_borrow_mut(|state| state.custom_tools = on);
            } else if tag >= 1000 {
                let index = tag as usize - 1000;
                if let Some(row) = BACKUP.with_borrow_mut(|state| {
                    state.rows.get_mut(index).map(|row| {
                        row.skip = on;
                        row.skip
                    })
                }) {
                    let _ = row;
                    let remote = BACKUP.with_borrow(|state| {
                        state.rows.get(index).map(|row| row.remote).unwrap_or(false)
                    });
                    if let Some(row) = BACKUP_UI.with_borrow(|ui| ui.get(index).map(|row| row._choose.clone())) {
                        row.setEnabled(!on && !remote);
                    }
                    self.update_counts();
                    self.update_restore();
                }
            }
        }
    }
);

impl BackupController {
    fn choose_file(&self, sender: &NSControl) {
        let app = self.ivars().app.clone();
        if let Some(sheet) = sender.window() {
            dismiss(&sheet);
        }
        match crate::backup::native_preview(&app) {
            Ok(Some(preview)) => {
                let missing = preview
                    .projects
                    .iter()
                    .filter(|project| !project.available && !project.remote)
                    .count();
                let count = t(&app, "backupPreviewCount")
                    .replace("{total}", &preview.projects.len().to_string())
                    .replace("{missing}", &missing.to_string());
                BACKUP.with_borrow_mut(|state| {
                    state.token = preview.token.clone();
                    state.filename = preview.filename.clone();
                    state.rows = preview
                        .projects
                        .iter()
                        .map(|project| BackupRow {
                            id: project.id.clone(),
                            name: project.name.clone(),
                            remote: project.remote,
                            path: project.path.clone(),
                            available: project.available || project.remote,
                            duplicate: project.duplicate,
                            skip: false,
                            replacement: None,
                        })
                        .collect();
                    state.preferences = true;
                    state.custom_tools = false;
                    state.count_text = count;
                    state.summary = t(&app, "backupSummary");
                });
                backup_restore(&app);
            }
            Ok(None) => backup_restore(&app),
            Err(error) => {
                alert(&app, &error);
                backup_restore(&app);
            }
        }
    }

    fn choose_folder(&self, index: usize) {
        let app = self.ivars().app.clone();
        match crate::backup::native_choose_folder(&app) {
            Ok(Some(folder)) => {
                BACKUP.with_borrow_mut(|state| {
                    if let Some(row) = state.rows.get_mut(index) {
                        row.replacement = Some(folder.path.clone());
                        row.available = true;
                        row.duplicate = folder.duplicate;
                        row.skip = false;
                    }
                });
                let ui = BACKUP_UI.with_borrow(|ui| {
                    ui.get(index).map(|row| {
                        (
                            row.path.clone(),
                            row.missing.clone(),
                            row.skip.clone(),
                        )
                    })
                });
                if let Some((path, missing, skip)) = ui {
                    skip.setState(objc2_app_kit::NSControlStateValueOff);
                    let value = BACKUP.with_borrow(|state| {
                        state
                            .rows
                            .get(index)
                            .map(|row| row.replacement.clone().unwrap_or_else(|| row.path.clone()))
                            .unwrap_or_default()
                    });
                    path.setStringValue(&NSString::from_str(&value));
                    let duplicate = BACKUP.with_borrow(|state| {
                        state.rows.get(index).map(|row| row.duplicate).unwrap_or(false)
                    });
                    let badge = if duplicate {
                        t(&app, "backupDuplicate")
                    } else {
                        String::new()
                    };
                    missing.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
                    missing.setStringValue(&NSString::from_str(&badge));
                }
                self.update_counts();
                self.update_restore();
            }
            Ok(None) => {}
            Err(error) => alert(&app, &error),
        }
    }

    fn update_counts(&self) {
        let text = BACKUP.with_borrow(|state| {
            let values = rows_json(&state.rows);
            let missing = tray_core::screen_draft::backup_unavailable(&values);
            t(&self.ivars().app, "backupPreviewCount")
                .replace("{total}", &state.rows.len().to_string())
                .replace("{missing}", &missing.to_string())
        });
        if let Some(counts) = self.ivars().counts.borrow().as_ref() {
            counts.setStringValue(&NSString::from_str(&text));
        }
    }

    fn update_restore(&self) {
        let enabled = BACKUP.with_borrow(|state| {
            let values = rows_json(&state.rows);
            !state.token.is_empty() && tray_core::screen_draft::restore_enabled(true, &values)
        });
        if let Some(button) = self.ivars().restore.borrow().as_ref() {
            button.setEnabled(enabled);
        }
    }

    fn restore(&self) {
        let app = self.ivars().app.clone();
        let (token, mappings, preferences, custom_tools, summary) = BACKUP.with_borrow(|state| {
            let values = rows_json(&state.rows);
            let mappings = tray_core::screen_draft::backup_mappings(&values)
                .iter()
                .map(|mapping| crate::backup::Mapping {
                    id: mapping["id"].as_str().unwrap_or_default().to_owned(),
                    path: mapping["path"]
                        .as_str()
                        .map(PathBuf::from),
                    skip: mapping["skip"].as_bool() == Some(true),
                })
                .collect::<Vec<_>>();
            (
                state.token.clone(),
                mappings,
                state.preferences,
                state.custom_tools,
                state.summary.clone(),
            )
        });
        match crate::backup::native_restore(&app, token, mappings, preferences, custom_tools) {
            Ok(result) => {
                let message = summary
                    .replace("{added}", &result.added.to_string())
                    .replace("{duplicates}", &result.duplicates.to_string())
                    .replace("{skipped}", &result.skipped.to_string());
                BACKUP.with_borrow_mut(|state| *state = BackupState::default());
                if let Some(sheet) = self
                    .ivars()
                    .preferences
                    .borrow()
                    .as_ref()
                    .and_then(|view| view.window())
                {
                    finish(&app, &sheet);
                }
                alert(&app, &message);
            }
            Err(error) => alert(&app, &error),
        }
    }
}

// Helpers used by settings.

pub(crate) fn export_backup(app: &AppHandle) -> Result<Option<String>, String> {
    crate::backup::native_export(app)
}


fn rows_json(rows: &[BackupRow]) -> Vec<serde_json::Value> {
    rows.iter()
        .map(|row| {
            serde_json::json!({
                "id": row.id,
                "path": row.path,
                "replacement": row.replacement,
                "skip": row.skip,
                "available": row.available,
                "remote": row.remote,
                "duplicate": row.duplicate,
            })
        })
        .collect()
}
