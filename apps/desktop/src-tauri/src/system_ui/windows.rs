use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Mutex,
};

use serde_json::Value;
use tauri::{AppHandle, Manager};

use super::Result;

struct Bridge {
    exe: PathBuf,
    child: Mutex<Option<Child>>,
}

pub(super) fn install(app: &AppHandle) -> Result {
    let resource_dir = app
        .path()
        .resource_dir()
        .map_err(|error| error.to_string())?;
    #[cfg(debug_assertions)]
    let helper = std::env::var_os("TRAY_LINK_FLUENT_UI").map(PathBuf::from);
    #[cfg(not(debug_assertions))]
    let helper: Option<PathBuf> = None;
    let exe = helper.unwrap_or_else(|| resource_dir.join("windows-ui").join("TrayLink.Fluent.exe"));
    if !exe.is_file() {
        return Err(format!(
            "The WinUI desktop interface is missing: {}",
            exe.display()
        ));
    }
    app.manage(Bridge {
        exe,
        child: Mutex::new(None),
    });
    Ok(())
}

pub(super) fn send(app: &AppHandle, message: Value) -> Result {
    let bridge = app
        .try_state::<Bridge>()
        .ok_or("Native interface is not initialized")?;
    let mut process = bridge.child.lock().map_err(|error| error.to_string())?;
    if process
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(Some(_))))
    {
        *process = None;
    }
    // Background refreshes need no UI process until someone opens a window.
    if process.is_none() && !matches!(message["kind"].as_str(), Some("show" | "toggle")) {
        return Ok(());
    }
    if process.is_none() {
        *process = Some(start(app, &bridge.exe)?);
    }
    let stdin = process
        .as_mut()
        .and_then(|child| child.stdin.as_mut())
        .ok_or("Missing WinUI input")?;
    writeln!(stdin, "{message}").map_err(|error| error.to_string())
}

fn start(app: &AppHandle, exe: &std::path::Path) -> Result<Child> {
    use std::os::windows::process::CommandExt;
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .map_err(|error| error.to_string())?;
    let stdout = child.stdout.take().ok_or("Missing WinUI output")?;
    let handle = app.clone();
    std::thread::Builder::new()
        .name("tray-link-fluent-ui".into())
        .spawn(move || {
            for message in BufReader::new(stdout).lines() {
                match message {
                    Ok(message) => super::receive(handle.clone(), message),
                    Err(_) => break,
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(child)
}
