#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
mod macos;
pub mod remote;
#[cfg(any(windows, target_os = "macos"))]
mod t3;
mod tool_flags;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos::open_t3_project;
#[cfg(target_os = "macos")]
pub use macos::t3_desktop_available;
pub use tool_flags::parse_flags;
#[cfg(windows)]
use windows::open_t3_project;
#[cfg(windows)]
pub use windows::t3_desktop_available;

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
        use std::os::windows::process::CommandExt;

        let output = Command::new("where.exe")
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .arg(name)
            .output()
            .ok()?;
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
        binary_directories()
            .into_iter()
            .map(|directory| directory.join(name))
            .find(|path| is_executable(path))
    }
}

pub fn binary_in_path(name: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        find_binary(name).is_some()
    }
    #[cfg(not(target_os = "windows"))]
    {
        env::var_os("PATH").is_some_and(|path| {
            env::split_paths(&path).any(|directory| is_executable(&directory.join(name)))
        })
    }
}

#[cfg(not(target_os = "windows"))]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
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

pub fn open_project(path: &Path, tool: &str, flags: &str, append_project: bool) -> bool {
    path.is_dir() && open_target(path, path, tool, flags, append_project)
}

pub fn open_terminal(path: &Path, terminal: &str, flags: &str) -> bool {
    #[cfg(windows)]
    if let Some(opened) = windows::open_terminal(path, terminal, flags) {
        return opened;
    }
    // Launch Services does not use our process's cwd when it opens a terminal app.
    let append_path = cfg!(target_os = "macos")
        && matches!(terminal.trim(), "open -a Terminal" | "open -a iTerm");
    open_project(path, terminal, flags, append_path)
}

pub fn is_t3_desktop_command(tool: &str) -> bool {
    cfg!(any(windows, target_os = "macos")) && tool.trim().eq_ignore_ascii_case("t3")
}

pub fn open_editor_file(path: &Path, editor: &str, flags: &str) -> bool {
    path.is_file()
        && path
            .parent()
            .is_some_and(|directory| open_target(path, directory, editor, flags, true))
}

fn open_target(path: &Path, directory: &Path, tool: &str, flags: &str, append_path: bool) -> bool {
    if !path.is_absolute() || tool.trim().is_empty() {
        return false;
    }
    let Some(arguments) = parse_flags(flags) else {
        return false;
    };

    // Custom tools use shell commands. Pass the target path separately from that source.
    #[cfg(not(target_os = "windows"))]
    let mut command = {
        #[cfg(target_os = "macos")]
        let app_arguments = tool_flags::macos_app_arguments(tool, &arguments);
        #[cfg(not(target_os = "macos"))]
        let app_arguments = false;
        let script = if app_arguments {
            let target = if append_path { " \"$1\"" } else { "" };
            tool_flags::shell_command(&format!("{tool}{target} --args"), &arguments)
        } else {
            let mut script = tool_flags::shell_command(tool, &arguments);
            if append_path {
                script.push_str(" \"$1\"");
            }
            script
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
        use std::os::windows::process::CommandExt as _;

        let mut command = Command::new("cmd.exe");
        if arguments.is_empty() {
            let script = if append_path {
                format!("{tool} \"%TRAY_LINK_PROJECT%\"")
            } else {
                tool.to_owned()
            };
            command.env("TRAY_LINK_PROJECT", path);
            command.args(["/D", "/V:OFF", "/C", &script]);
        } else {
            let mut arguments = arguments;
            if append_path {
                arguments.push(path.to_string_lossy().into_owned());
            }
            command.env(
                "TRAY_LINK_TOOL_ARGUMENTS",
                tool_flags::windows_arguments(&arguments),
            );
            command
                .args(["/D", "/V:ON", "/S", "/C"])
                .raw_arg(tool_flags::windows_script(tool));
        }
        command
    };

    command
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.status().is_ok_and(|status| status.success())
}

pub fn open_terminal_with_command(path: &Path, terminal: &str, tool: &str, flags: &str) -> bool {
    if !path.is_absolute() || !path.is_dir() || tool.trim().is_empty() {
        return false;
    }

    let Some(arguments) = parse_flags(flags) else {
        return false;
    };
    #[cfg(any(windows, target_os = "macos"))]
    if is_t3_desktop_command(tool) {
        return open_t3_project(path, &arguments);
    }
    #[cfg(windows)]
    return windows::open_terminal_with_command(path, terminal, tool, arguments);
    #[cfg(not(windows))]
    open_unix_terminal_with_command(path, terminal, tool, &arguments)
}

#[cfg(not(windows))]
fn open_unix_terminal_with_command(
    path: &Path,
    terminal: &str,
    tool: &str,
    arguments: &[String],
) -> bool {
    let normalized = terminal.trim().to_lowercase();
    let tool = {
        #[cfg(target_os = "macos")]
        let template =
            tool_flags::macos_app_arguments(tool, arguments).then(|| format!("{tool} --args"));
        #[cfg(target_os = "macos")]
        let tool = template.as_deref().unwrap_or(tool);
        tool_flags::shell_command(tool, arguments)
    };
    let tool = tool.as_str();
    let mut command = if cfg!(target_os = "macos") && normalized.contains("iterm") {
        let script = format!(
            "tell application \"iTerm\" to activate\ntell application \"iTerm\" to tell current window to create tab with default profile\ntell application \"iTerm\" to tell current session of current window to write text {}",
            applescript_string(&shell_session(path, tool))
        );
        command_with_args("osascript", &["-e", &script])
    } else if cfg!(target_os = "macos") && normalized.contains("terminal") {
        let script = format!(
            "tell application \"Terminal\" to activate\ntell application \"Terminal\" to do script {}",
            applescript_string(&shell_session(path, tool))
        );
        command_with_args("osascript", &["-e", &script])
    } else if cfg!(target_os = "macos") && normalized.contains("ghostty") {
        command_with_args(
            "open",
            &[
                "-a",
                "Ghostty",
                "--args",
                "-e",
                "bash",
                "-lc",
                &shell_session(path, tool),
            ],
        )
    } else if cfg!(target_os = "macos") && normalized.contains("warp") {
        command_with_args(
            "open",
            &[
                "-a",
                "Warp",
                "--args",
                "-e",
                "bash",
                "-lc",
                &shell_session(path, tool),
            ],
        )
    } else if normalized.contains("gnome-terminal") {
        let directory = format!("--working-directory={}", path.display());
        let script = format!("{tool}; exec bash");
        command_with_args(
            "gnome-terminal",
            &[&directory, "--", "bash", "-lc", &script],
        )
    } else if normalized.contains("ghostty") {
        let directory = format!("--working-directory={}", path.display());
        command_with_args("ghostty", &[&directory, "-e", "bash", "-lc", tool])
    } else if normalized.contains("warp") {
        command_with_args(
            "warp-terminal",
            &["--cwd", &path.to_string_lossy(), "-e", "bash", "-lc", tool],
        )
    } else {
        return open_project(path, tool, "", false);
    };

    command
        .current_dir(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.status().is_ok_and(|status| status.success())
}

#[cfg(not(windows))]
fn command_with_args(program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    command
}

#[cfg(not(windows))]
fn shell_session(path: &Path, tool: &str) -> String {
    format!(
        "cd {} && {tool}",
        remote::shell_quote(&path.to_string_lossy())
    )
}

#[cfg(not(windows))]
fn applescript_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}
