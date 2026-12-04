use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tauri::AppHandle;
#[cfg(any(target_os = "linux", windows))]
use tauri::Manager;
use tray_core::storage::Store;

use crate::local_views::PREFERENCES;

const RECORD: &str = "rust-cli-install";
const BINARY: &str = if cfg!(windows) { "tlink.exe" } else { "tlink" };

static INSTALL_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub struct Status {
    pub available: bool,
    pub installed: bool,
    pub owned: bool,
}

pub fn status(app: &AppHandle, config: &Map<String, Value>) -> Status {
    let owned = install_path(app).is_ok_and(|path| ownership(&path, config).unwrap_or(false));
    Status {
        available: bundled_binary(app).is_ok(),
        installed: owned || tray_launcher::find_binary("tlink").is_some(),
        owned,
    }
}

pub fn install(app: &AppHandle, store: &Store) -> Result<(), String> {
    let _guard = INSTALL_LOCK.lock().map_err(|error| error.to_string())?;
    let source = bundled_binary(app)?;
    let path = install_path(app)?;
    let config = store.read()?;
    let owned = ownership(&path, &config)?;
    if !owned && fs::symlink_metadata(&path).is_ok() {
        return Err("Another installation manages the tlink command at this location.".into());
    }
    let digest = fingerprint(&source).map_err(|error| error.to_string())?;
    let old_digest = if owned {
        Some(fingerprint(&path).map_err(|error| error.to_string())?)
    } else {
        None
    };
    store.edit(|config| {
        if config
            .get(PREFERENCES)
            .is_some_and(|value| !value.is_object())
        {
            return Err("Invalid preferences".into());
        }
        config.insert(
            RECORD.into(),
            json!({ "digest": digest, "previous": old_digest }),
        );
        Ok(())
    })?;

    if old_digest.as_ref() != Some(&digest) {
        write_binary(&source, &path, owned).map_err(|error| error.to_string())?;
    }
    if fingerprint(&path).map_err(|error| error.to_string())? != digest {
        return Err(
            "The tlink command did not match the bundled executable after installation".into(),
        );
    }
    update_path(&path, true)?;
    store.edit(|config| {
        let preferences = config
            .entry(PREFERENCES)
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Invalid preferences")?;
        preferences.insert("hasInstalledCli".into(), Value::Bool(true));
        config.insert(RECORD.into(), json!({ "digest": digest }));
        Ok(())
    })
}

pub fn uninstall(app: &AppHandle, store: &Store) -> Result<(), String> {
    let _guard = INSTALL_LOCK.lock().map_err(|error| error.to_string())?;
    let path = install_path(app)?;
    let config = store.read()?;
    if !ownership(&path, &config)? {
        return Err("This installation of tlink is managed outside Tray Link.".into());
    }
    update_path(&path, false)?;
    if let Err(error) = remove_binary(&path) {
        if let Err(restore) = update_path(&path, true) {
            return Err(format!(
                "{error}. Restoring the CLI PATH entry failed: {restore}"
            ));
        }
        return Err(error.to_string());
    }
    store.update(|config| {
        config.shift_remove(RECORD);
    })
}

#[cfg(target_os = "linux")]
fn bundled_binary(app: &AppHandle) -> Result<PathBuf, String> {
    if let Ok(directory) = app.path().resource_dir() {
        let path = directory.join("cli").join(BINARY);
        if path.is_file() {
            return Ok(path);
        }
    }
    adjacent_binary()
}

#[cfg(not(target_os = "linux"))]
fn bundled_binary(_: &AppHandle) -> Result<PathBuf, String> {
    adjacent_binary()
}

fn adjacent_binary() -> Result<PathBuf, String> {
    let path = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name(BINARY);
    path.is_file()
        .then_some(path)
        .ok_or_else(|| "This app bundle does not contain tlink".into())
}

#[cfg(unix)]
fn install_path(_: &AppHandle) -> Result<PathBuf, String> {
    Ok(Path::new("/usr/local/bin").join(BINARY))
}

#[cfg(windows)]
fn install_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|path| path.join("cli").join(BINARY))
        .map_err(|error| error.to_string())
}

fn ownership(path: &Path, config: &Map<String, Value>) -> Result<bool, String> {
    let Some(record) = config.get(RECORD) else {
        return Ok(false);
    };
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {
            let digest = fingerprint(path).map_err(|error| error.to_string())?;
            Ok([&record["digest"], &record["previous"]]
                .iter()
                .any(|saved| saved.as_str() == Some(&digest)))
        }
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn fingerprint(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 16384];
    loop {
        let size = file.read(&mut buffer)?;
        if size == 0 {
            return Ok(STANDARD.encode(hasher.finalize()));
        }
        hasher.update(&buffer[..size]);
    }
}

fn copy_binary(source: &Path, path: &Path, replace: bool) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing command directory"))?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    io::copy(&mut File::open(source)?, &mut temporary)?;
    temporary.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    if replace {
        temporary.persist(path).map_err(|error| error.error)?;
    } else {
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error)?;
    }
    Ok(())
}

#[cfg(unix)]
fn write_binary(source: &Path, path: &Path, replace: bool) -> io::Result<()> {
    match copy_binary(source, path, replace) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            if replace {
                privileged("/usr/bin/install", &["-m", "755"], &[source, path])
            } else {
                privileged("/bin/cp", &["-n"], &[source, path])
            }
        }
        result => result,
    }
}

#[cfg(unix)]
fn remove_binary(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            privileged("/bin/rm", &[], &[path])
        }
        result => result,
    }
}

#[cfg(target_os = "macos")]
fn privileged(executable: &str, options: &[&str], paths: &[&Path]) -> io::Result<()> {
    let script = r#"
on run arguments
    set commandLine to ""
    repeat with argument in arguments
        set commandLine to commandLine & " " & quoted form of (contents of argument)
    end repeat
    do shell script commandLine with administrator privileges
end run
"#;
    let status = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script, executable])
        .args(options)
        .args(paths)
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("The system did not authorize the CLI change"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn privileged(executable: &str, options: &[&str], paths: &[&Path]) -> io::Result<()> {
    let status = std::process::Command::new("pkexec")
        .arg(executable)
        .args(options)
        .args(paths)
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("The system did not authorize the CLI change"))
}

#[cfg(unix)]
fn update_path(_: &Path, _: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn write_binary(source: &Path, path: &Path, replace: bool) -> io::Result<()> {
    copy_binary(source, path, replace)
}

#[cfg(windows)]
fn remove_binary(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

#[cfg(windows)]
fn update_path(path: &Path, install: bool) -> Result<(), String> {
    let directory = path
        .parent()
        .and_then(Path::to_str)
        .ok_or("Invalid command directory")?;
    let key = windows_registry::CURRENT_USER
        .create("Environment")
        .map_err(|error| error.to_string())?;
    let value = match key.get_string("Path") {
        Ok(value) => value,
        Err(error) if error.code().0 as u32 == 0x8007_0002 => String::new(),
        Err(error) => return Err(error.to_string()),
    };
    let mut entries = value
        .split(';')
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>();
    let original = entries.len();
    entries.retain(|entry| !entry.trim_matches('"').eq_ignore_ascii_case(directory));
    if install {
        entries.insert(0, directory);
    } else if original == entries.len() {
        return Ok(());
    }
    key.set_expand_string("Path", entries.join(";"))
        .map_err(|error| error.to_string())?;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let environment = "Environment\0".encode_utf16().collect::<Vec<_>>();
    // SAFETY: The null-terminated UTF-16 string lives until the synchronous call returns.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            environment.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            std::ptr::null_mut(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_a_managed_binary_after_copy_and_rejects_an_unrelated_replacement() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("bundled").join(BINARY);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "current cli").unwrap();
        let installed = directory.path().join("installed").join(BINARY);
        let config = json!({ RECORD: { "digest": fingerprint(&source).unwrap() } });
        let config = config.as_object().unwrap();

        assert!(!ownership(&installed, config).unwrap());
        copy_binary(&source, &installed, false).unwrap();
        assert!(copy_binary(&source, &installed, false).is_err());
        assert!(ownership(&installed, config).unwrap());
        fs::write(&installed, "replaced by another package manager").unwrap();
        assert!(!ownership(&installed, config).unwrap());
    }
}
