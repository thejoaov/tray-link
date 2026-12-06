use std::io::{Read, Seek};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{State, WebviewWindow};
use tray_core::storage::Store;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    branch: String,
    detached: bool,
    changed: bool,
    ahead: Option<u64>,
    behind: Option<u64>,
}

#[tauri::command]
pub async fn project_git_status(
    webview: WebviewWindow,
    store: State<'_, Store>,
    id: String,
) -> Result<Option<GitStatus>, String> {
    if webview.label() != crate::POPOVER {
        return Err("Only the popover can request Git status".into());
    }
    let config = store.read()?;
    let project = crate::popover::data::select_project(&config, &id)?;
    if !project["remote"].is_null() {
        return Ok(None);
    }
    let Some(path) = project["path"]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
    else {
        return Ok(None);
    };
    let path = path.to_owned();
    tauri::async_runtime::spawn_blocking(move || query(&path))
        .await
        .map_err(|error| error.to_string())
}

fn query(path: &Path) -> Option<GitStatus> {
    let binary = tray_launcher::find_binary(if cfg!(windows) { "git.exe" } else { "git" })?;
    let mut output = tempfile::tempfile().ok()?;
    let mut command = Command::new(binary);
    command
        .arg("--no-optional-locks")
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(path)
        .args([
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "--untracked-files=normal",
            "--ignore-submodules=dirty",
            "--no-renames",
            "-z",
        ])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(output.try_clone().ok()?)
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    output.rewind().ok()?;
    let mut bytes = Vec::new();
    output.take(64 * 1024).read_to_end(&mut bytes).ok()?;
    parse(&bytes)
}

fn parse(output: &[u8]) -> Option<GitStatus> {
    let mut branch = None;
    let mut commit = None;
    let mut ahead = None;
    let mut behind = None;
    let mut changed = false;
    for line in output.split(|&byte| byte == 0) {
        if let Some(value) = line.strip_prefix(b"# branch.head ") {
            branch = Some(String::from_utf8_lossy(value));
        } else if let Some(value) = line.strip_prefix(b"# branch.oid ") {
            commit = Some(String::from_utf8_lossy(value));
        } else if let Some(value) = line.strip_prefix(b"# branch.ab ") {
            let value = std::str::from_utf8(value).ok()?;
            if let Some((plus, minus)) = value.split_once(' ') {
                ahead = plus.strip_prefix('+').and_then(|count| count.parse().ok());
                behind = minus.strip_prefix('-').and_then(|count| count.parse().ok());
            }
        } else if matches!(line.first(), Some(b'1' | b'2' | b'u' | b'?')) {
            changed = true;
            break;
        }
    }
    let branch = branch?;
    let detached = branch == "(detached)";
    let branch = if detached {
        commit?.chars().take(8).collect()
    } else {
        branch.into_owned()
    };
    Some(GitStatus {
        branch,
        detached,
        changed,
        ahead,
        behind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_divergence_and_local_changes_from_a_real_repository() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let result = Command::new("git")
                .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        assert!(query(dir.path()).is_none());
        git(&["init", "-b", "main"]);
        git(&["commit", "--allow-empty", "-m", "base"]);
        git(&["branch", "upstream"]);
        git(&["branch", "--set-upstream-to=upstream"]);
        git(&["commit", "--allow-empty", "-m", "local"]);
        git(&["switch", "upstream"]);
        git(&["commit", "--allow-empty", "-m", "upstream"]);
        git(&["switch", "main"]);
        let clean = query(dir.path()).unwrap();
        assert_eq!(
            (
                clean.branch.as_str(),
                clean.ahead,
                clean.behind,
                clean.changed
            ),
            ("main", Some(1), Some(1), false)
        );
        std::fs::write(dir.path().join("draft"), "dirty").unwrap();
        assert!(query(dir.path()).unwrap().changed);
        git(&["switch", "--detach"]);
        let detached = query(dir.path()).unwrap();
        assert!(detached.detached);
        assert_eq!(detached.branch.len(), 8);
        assert_eq!((detached.ahead, detached.behind), (None, None));
    }
}
