use std::fs;
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};

pub fn data_url(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }

    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" => encode_png(path),
        "ico" => {
            let bytes = read_icon(path)?;
            bytes
                .starts_with(&[0, 0, 1, 0])
                .then(|| format!("data:image/x-icon;base64,{}", STANDARD.encode(bytes)))
        }
        #[cfg(windows)]
        "exe" | "lnk" => windows_icon(path),
        #[cfg(target_os = "macos")]
        "icns" => convert_mac_icon(path),
        #[cfg(target_os = "macos")]
        "app" => {
            let plist = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
            let name = plist
                .as_dictionary()?
                .get("CFBundleIconFile")?
                .as_string()?;
            let name = Path::new(name).file_name()?;
            let mut icon = path.join("Contents/Resources").join(name);
            if icon.extension().is_none() {
                icon.set_extension("icns");
            }
            if icon
                .extension()
                .is_some_and(|value| value.eq_ignore_ascii_case("png"))
            {
                encode_png(&icon)
            } else {
                convert_mac_icon(&icon)
            }
        }
        _ => None,
    }
}

fn read_icon(path: &Path) -> Option<Vec<u8>> {
    const MAX_ICON_BYTES: u64 = 5 * 1024 * 1024;
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ICON_BYTES {
        return None;
    }
    fs::read(path).ok()
}

fn encode_png(path: &Path) -> Option<String> {
    let bytes = read_icon(path)?;
    bytes
        .starts_with(b"\x89PNG\r\n\x1a\n")
        .then(|| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(target_os = "macos")]
fn convert_mac_icon(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let directory = tempfile::tempdir().ok()?;
    let output = directory.path().join("icon.png");
    let converted = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-z", "128", "128"])
        .arg(path)
        .arg("--out")
        .arg(&output)
        .output()
        .ok()?;
    converted
        .status
        .success()
        .then(|| encode_png(&output))
        .flatten()
}

#[cfg(windows)]
fn windows_icon(path: &Path) -> Option<String> {
    let icon = file_icon_provider::get_file_icon(path, 64).ok()?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, icon.width, icon.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&icon.pixels).ok()?;
    writer.finish().ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(target_os = "linux")]
pub fn theme_icon(name: &str) -> Option<String> {
    if name.is_empty() || name.contains(['/', '\\']) || matches!(name, "." | "..") {
        return None;
    }
    let theme = freedesktop_icons::default_theme_gtk().unwrap_or_else(|| "Adwaita".into());
    let path = freedesktop_icons::lookup(name)
        .with_theme(&theme)
        .with_size(48)
        .with_cache()
        .find()?;
    if path.extension().and_then(|extension| extension.to_str()) == Some("svg") {
        return read_icon(&path)
            .map(|bytes| format!("data:image/svg+xml;base64,{}", STANDARD.encode(bytes)));
    }
    data_url(&path)
}
