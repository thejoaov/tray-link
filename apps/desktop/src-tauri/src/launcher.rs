#[cfg(not(target_os = "windows"))]
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn find_binary(name: &str) -> Option<PathBuf> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        let output = Command::new("where.exe").arg(name).output().ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::fs::PermissionsExt;

        binary_directories()
            .into_iter()
            .map(|directory| directory.join(name))
            .find(|path| {
                path.metadata().is_ok_and(|metadata| {
                    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
                })
            })
    }
}

#[cfg(not(target_os = "windows"))]
fn binary_directories() -> Vec<PathBuf> {
    let mut directories = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(home) = env::home_dir() {
        directories.extend(
            [".local/bin", ".cursor/bin", ".npm-global/bin", ".cargo/bin"]
                .map(|relative| home.join(relative)),
        );
    }
    if let Some(path) = env::var_os("PATH") {
        directories.extend(env::split_paths(&path));
    }
    directories
}

pub fn open_project(path: &Path, tool: &str, append_project: bool) -> bool {
    if !path.is_absolute() || !path.is_dir() || tool.trim().is_empty() {
        return false;
    }

    // Custom tools use shell command strings. Pass the project path separately from that source.
    #[cfg(not(target_os = "windows"))]
    let mut command = {
        let script = if append_project {
            format!("{tool} \"$1\"")
        } else {
            tool.to_owned()
        };
        let mut command = Command::new("/bin/sh");
        if let Ok(search_path) = env::join_paths(binary_directories()) {
            command.env("PATH", search_path);
        }
        command.args(["-c", &script, "tray-link"]).arg(path);
        command
    };

    #[cfg(target_os = "windows")]
    let mut command = {
        let script = if append_project {
            format!("{tool} \"%TRAY_LINK_PROJECT%\"")
        } else {
            tool.to_owned()
        };
        let mut command = Command::new("cmd.exe");
        command.env("TRAY_LINK_PROJECT", path);
        command.args(["/D", "/V:OFF", "/C", &script]);
        command
    };

    command
        .current_dir(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.status().is_ok_and(|status| status.success())
}
