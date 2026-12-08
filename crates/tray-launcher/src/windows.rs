use std::env;
use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::{parse_flags, tool_flags};

const CREATE_NO_WINDOW: u32 = 0x08000000;

enum Terminal {
    WindowsTerminal,
    Cmd,
    PowerShell,
}

fn terminal_kind(terminal: &str) -> Option<Terminal> {
    let name = Path::new(terminal)
        .file_name()?
        .to_str()?
        .to_ascii_lowercase();
    match name.as_str() {
        "wt" | "wt.exe" => Some(Terminal::WindowsTerminal),
        "cmd" | "cmd.exe" => Some(Terminal::Cmd),
        "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe" => Some(Terminal::PowerShell),
        _ => None,
    }
}

fn is_unc(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

pub(super) fn open_terminal(path: &Path, terminal: &str, flags: &str) -> Option<bool> {
    let program = terminal.trim().trim_matches('"');
    let kind = terminal_kind(program)?;
    let Some(mut arguments) = parse_flags(flags) else {
        return Some(false);
    };
    if !path.is_absolute() || !path.is_dir() {
        return Some(false);
    }
    Some(match kind {
        Terminal::WindowsTerminal => {
            // Terminal resolves "." from the calling process even when it reuses a window.
            Command::new(program)
                .args(["-d", "."])
                .args(arguments)
                .current_dir(path)
                .spawn()
                .is_ok()
        }
        Terminal::Cmd => {
            if arguments.is_empty() && is_unc(path) {
                // CMD needs a mapped drive for a UNC working directory.
                start_console(
                    path,
                    program,
                    r#"/D /V:OFF /K pushd "%TRAY_LINK_LAUNCH_DIRECTORY%""#,
                )
            } else {
                arguments.insert(0, "/D".into());
                start_console(path, program, &tool_flags::windows_arguments(&arguments))
            }
        }
        Terminal::PowerShell => {
            start_console(path, program, &tool_flags::windows_arguments(&arguments))
        }
    })
}

pub(super) fn open_terminal_with_command(
    path: &Path,
    terminal: &str,
    tool: &str,
    arguments: Vec<String>,
) -> bool {
    let tool = if arguments.is_empty() {
        tool.to_owned()
    } else {
        tool_flags::windows_command(tool, arguments)
    };
    let terminal = terminal.trim().trim_matches('"');
    match terminal_kind(terminal) {
        Some(Terminal::WindowsTerminal) => Command::new(terminal)
            .args(["-d", ".", "cmd.exe", "/D", "/V:OFF", "/K", &tool])
            .current_dir(path)
            .spawn()
            .is_ok(),
        Some(Terminal::PowerShell) => start_console(
            path,
            terminal,
            &tool_flags::windows_arguments(&[
                "-NoProfile".into(),
                "-NoExit".into(),
                "-Command".into(),
                tool,
            ]),
        ),
        _ => start_console(path, "cmd.exe", &format!("/D /V:OFF /K {tool}")),
    }
}

fn start_console(path: &Path, program: &str, arguments: &str) -> bool {
    shell_execute_command(path, program.as_ref(), arguments)
        .status()
        .is_ok_and(|status| status.success())
}

fn shell_execute_command(path: &Path, program: &OsStr, arguments: &str) -> Command {
    // ShellExecute gives the new process its own handles even if tlink has redirected I/O.
    let script = r#"
        $ErrorActionPreference = 'Stop'
        $process = [Diagnostics.ProcessStartInfo]::new()
        $process.FileName = $env:TRAY_LINK_LAUNCH_PROGRAM
        $process.WorkingDirectory = $env:TRAY_LINK_LAUNCH_DIRECTORY
        $process.Arguments = [string]$env:TRAY_LINK_LAUNCH_ARGS
        $process.UseShellExecute = $true
        [Diagnostics.Process]::Start($process) | Out-Null
    "#;
    let mut command = Command::new("powershell.exe");
    command
        .creation_flags(CREATE_NO_WINDOW)
        .env("TRAY_LINK_LAUNCH_PROGRAM", program)
        .env("TRAY_LINK_LAUNCH_DIRECTORY", path)
        .env("TRAY_LINK_LAUNCH_ARGS", arguments)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn t3_desktop_available() -> bool {
    t3_desktop_binary().is_some()
}

fn t3_desktop_binary() -> Option<PathBuf> {
    let command = windows_registry::CLASSES_ROOT
        .open(r"t3code\shell\open\command")
        .ok()?
        .get_string("")
        .ok()?;
    let executable = match command.trim().strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => command.split_whitespace().next()?,
    };
    let path = PathBuf::from(executable);
    (path.is_absolute() && path.is_file()).then_some(path)
}

fn t3_cli() -> Option<PathBuf> {
    // The desktop refreshes this shim at startup, even without a PATH entry.
    let home = env::var_os("T3CODE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".t3")))?;
    let shim = home.join("bin").join("t3.cmd");
    (shim.is_absolute() && shim.is_file()).then_some(shim)
}

enum T3Activation {
    Opened,
    WaitingForDesktop,
    WaitingForRenderer,
    Failed,
}

fn activate_t3(path: &Path, arguments: &[String]) -> T3Activation {
    let Some(program) = t3_cli() else {
        return T3Activation::WaitingForDesktop;
    };
    // With no path argument, the desktop CLI opens its working directory.
    let mut command = Command::new(program);
    command
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(path)
        .arg("app")
        .args(arguments)
        .stdin(Stdio::null());
    if is_unc(path) {
        // A .cmd shim can start in the Windows directory when its cwd is UNC.
        command.arg(path);
    }
    let output = match command.output() {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return T3Activation::WaitingForDesktop;
        }
        Err(_) => return T3Activation::Failed,
    };
    if output.status.success() {
        T3Activation::Opened
    } else if [&output.stdout, &output.stderr].into_iter().any(|stream| {
        let text = String::from_utf8_lossy(stream);
        (text.contains("DesktopAppUnreachableError")
            && ["connect ENOENT", "connect ECONNREFUSED", "connect EBUSY"]
                .iter()
                .any(|error| text.contains(error)))
            || (output.status.code() == Some(127)
                && text.contains("T3 Code has moved or been removed."))
    }) {
        T3Activation::WaitingForDesktop
    } else if [&output.stdout, &output.stderr].into_iter().any(|stream| {
        let text = String::from_utf8_lossy(stream);
        text.contains("(renderer-unavailable)")
            && text.contains("The T3 Code window closed before it opened the project.")
    }) {
        // T3 can replace its first window during startup and reject a queued launch.
        T3Activation::WaitingForRenderer
    } else {
        T3Activation::Failed
    }
}

pub(super) fn open_t3_project(path: &Path, arguments: &[String]) -> bool {
    match activate_t3(path, arguments) {
        T3Activation::Opened => return true,
        T3Activation::Failed => return false,
        T3Activation::WaitingForRenderer => {}
        T3Activation::WaitingForDesktop => {
            let Some(desktop) = t3_desktop_binary() else {
                return false;
            };
            let directory = desktop.parent().unwrap_or(path);
            if !shell_execute_command(directory, desktop.as_os_str(), "")
                .env_remove("ELECTRON_RUN_AS_NODE")
                .status()
                .is_ok_and(|status| status.success())
            {
                return false;
            }
        }
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(350));
        match activate_t3(path, arguments) {
            T3Activation::Opened => return true,
            T3Activation::Failed => return false,
            T3Activation::WaitingForDesktop | T3Activation::WaitingForRenderer => {}
        }
    }
    false
}
