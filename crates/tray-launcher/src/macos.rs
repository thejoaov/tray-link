use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{is_executable, t3};

const T3_BUNDLE_ID: &str = "com.t3tools.t3code";

fn t3_cli() -> Option<PathBuf> {
    // Use the desktop's shim even if a standalone t3 is earlier on PATH.
    let shim = t3::home()?.join("bin/t3");
    (shim.is_absolute() && is_executable(&shim)).then_some(shim)
}

pub fn t3_desktop_available() -> bool {
    t3_cli().is_some()
        || [
            Some(PathBuf::from("/Applications")),
            env::home_dir().map(|home| home.join("Applications")),
        ]
        .into_iter()
        .flatten()
        .any(|directory| {
            ["T3 Code.app", "T3 Code (Beta).app"]
                .iter()
                .any(|app| directory.join(app).is_dir())
        })
}

pub(super) fn open_t3_project(path: &Path, arguments: &[String]) -> bool {
    t3::open_when_ready(
        || {
            let Some(program) = t3_cli() else {
                return t3::Activation::WaitingForDesktop;
            };
            let mut command = Command::new(program);
            command
                .current_dir(path)
                .arg("app")
                .args(arguments)
                .arg(path);
            t3::activate(command)
        },
        || {
            // Launch Services finds the registered bundle, including a renamed or moved app.
            let mut command = Command::new("/usr/bin/open");
            command.args(["-b", T3_BUNDLE_ID]);
            if let Some(home) = env::var_os("T3CODE_HOME").filter(|home| !home.is_empty()) {
                let mut variable = std::ffi::OsString::from("T3CODE_HOME=");
                variable.push(home);
                command.arg("--env").arg(variable);
            }
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        },
    )
}
