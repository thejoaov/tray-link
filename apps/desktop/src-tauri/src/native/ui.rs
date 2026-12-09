use objc2::MainThreadMarker;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSFont, NSImage, NSPopUpButton, NSSwitch, NSTextField,
    NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub const ROW: f64 = 46.0;
pub const SIDE: f64 = 24.0;
pub const CONTROL_H: f64 = 24.0;

pub fn place(view: &NSView, x: f64, y: f64, width: f64, height: f64) {
    view.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
}

pub fn label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    bold: bool,
    secondary: bool,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    };
    field.setFont(Some(&font));
    let color = if secondary {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::labelColor()
    };
    field.setTextColor(Some(&color));
    field
}

pub fn wrapping_label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    secondary: bool,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(&NSFont::systemFontOfSize(size)));
    let color = if secondary {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::labelColor()
    };
    field.setTextColor(Some(&color));
    field
}

pub fn card(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSBox> {
    let card = NSBox::new(mtm);
    card.setBoxType(NSBoxType::Custom);
    card.setBorderWidth(1.0);
    card.setCornerRadius(10.0);
    card.setTransparent(false);
    card.setFillColor(&NSColor::underPageBackgroundColor());
    card.setBorderColor(&NSColor::separatorColor());
    card.setFrame(frame);
    card
}

pub fn switch(mtm: MainThreadMarker, on: bool, enabled: bool) -> Retained<NSSwitch> {
    let switch = NSSwitch::new(mtm);
    switch.setState(if on {
        objc2_app_kit::NSControlStateValueOn
    } else {
        objc2_app_kit::NSControlStateValueOff
    });
    switch.setEnabled(enabled);
    switch
}

pub fn button(mtm: MainThreadMarker, title: &str) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setTitle(&NSString::from_str(title));
    button.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
    button.sizeToFit();
    button
}

pub fn icon_button(mtm: MainThreadMarker, symbol: &str, label: &str) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    if let Some(image) = image(mtm, symbol) {
        button.setImage(Some(&image));
    }
    button.setBordered(true);
    button.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
    button.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageOnly);
    button.setTitle(&NSString::from_str(""));
    button.setToolTip(Some(&NSString::from_str(label)));
    let _: () = unsafe { msg_send![&*button, setAccessibilityLabel: &*NSString::from_str(label)] };
    button.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(24.0, 24.0)));
    button
}

pub fn image(_mtm: MainThreadMarker, symbol: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        None,
    )
}

pub fn popup(mtm: MainThreadMarker, items: &[(String, String)], selected: usize) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::new(mtm);
    for (title, _) in items {
        popup.addItemWithTitle(&NSString::from_str(title));
    }
    if !items.is_empty() {
        popup.selectItemAtIndex(selected.min(items.len() - 1) as isize);
    }
    popup.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, CONTROL_H)));
    popup
}

pub fn text_field(
    mtm: MainThreadMarker,
    value: &str,
    placeholder: &str,
) -> Retained<NSTextField> {
    let field = NSTextField::new(mtm);
    field.setStringValue(&NSString::from_str(value));
    if !placeholder.is_empty() {
        field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    }
    field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    field.setTextColor(Some(&NSColor::labelColor()));
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(240.0, 24.0)));
    field
}

pub fn swatch(mtm: MainThreadMarker, hex: &str, selected: bool) -> Retained<NSButton> {
    let button = NSButton::new(mtm);
    button.setBordered(false);
    button.setTitle(&NSString::from_str(""));
    button.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(24.0, 24.0)));
    button.setWantsLayer(true);
    button.setToolTip(Some(&NSString::from_str(hex)));
    let _: () = unsafe { msg_send![&*button, setAccessibilityLabel: &*NSString::from_str(hex)] };
    if let Some(layer) = button.layer() {
        if let Some(color) = ns_color(hex) {
            layer.setBackgroundColor(Some(&color.CGColor()));
        }
        layer.setCornerRadius(12.0);
        layer.setBorderWidth(if selected { 2.0 } else { 0.0 });
        layer.setBorderColor(Some(&NSColor::separatorColor().CGColor()));
    }
    if selected
        && let Some(image) = image(mtm, "checkmark")
    {
        button.setImage(Some(&image));
        button.setContentTintColor(Some(&NSColor::whiteColor()));
    }
    button
}



pub fn ns_color(hex: &str) -> Option<Retained<NSColor>> {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let channel = |shift: u32| ((value >> shift) & 0xFF) as f64 / 255.0;
    Some(NSColor::colorWithRed_green_blue_alpha(
        channel(16),
        channel(8),
        channel(0),
        1.0,
    ))
}

pub fn separator(mtm: MainThreadMarker, parent: &NSView, x: f64, y: f64, width: f64) {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    place(&line, x, y, width, 1.0);
    parent.addSubview(&line);
}
