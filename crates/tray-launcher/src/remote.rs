use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Ssh,
    Wsl,
}

pub struct Destination<'a> {
    pub transport: Transport,
    pub target: &'a str,
    pub path: &'a str,
}

impl<'a> Destination<'a> {
    pub fn new(transport: &str, target: &'a str, path: &'a str) -> Result<Self, &'static str> {
        let kind = match transport {
            "ssh" => Transport::Ssh,
            "wsl" => Transport::Wsl,
            _ => return Err("invalidRemoteTarget"),
        };
        let starter = |part: &str| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
        };
        let target_ok = match kind {
            Transport::Ssh => {
                let mut parts = target.split('@');
                parts.all(|part| {
                    starter(part)
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
                }) && target.bytes().filter(|&byte| byte == b'@').count() <= 1
            }
            Transport::Wsl => {
                starter(target)
                    && target
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b".-_ ".contains(&byte))
            }
        };
        if !target_ok || target.len() > 255 {
            return Err("invalidRemoteTarget");
        }
        if !path.starts_with('/') || path.chars().any(char::is_control) || path.len() > 4096 {
            return Err("invalidRemotePath");
        }
        Ok(Self {
            transport: kind,
            target,
            path,
        })
    }

    pub fn location(&self) -> String {
        let scheme = match self.transport {
            Transport::Ssh => "ssh",
            Transport::Wsl => "wsl",
        };
        format!("{scheme}://{}{}", self.target, self.path)
    }

    fn terminal_args(&self) -> Vec<String> {
        match self.transport {
            Transport::Ssh => vec![
                "-t".into(),
                "--".into(),
                self.target.into(),
                format!(
                    "sh -c {}",
                    shell_quote(&format!(
                        "cd {} && exec \"${{SHELL:-/bin/sh}}\" -l",
                        shell_quote(self.path)
                    ))
                ),
            ],
            Transport::Wsl => vec![
                "--distribution".into(),
                self.target.into(),
                "--cd".into(),
                self.path.into(),
            ],
        }
    }

    fn folder_uri(&self) -> String {
        let authority = match self.transport {
            Transport::Ssh => "ssh-remote",
            Transport::Wsl => "wsl",
        };
        format!(
            "vscode-remote://{authority}+{}{}",
            uri_part(self.target, false),
            uri_part(self.path, true)
        )
    }

    pub fn open_editor(&self) -> Result<(), &'static str> {
        self.check_platform()?;
        let program = vscode_binary().ok_or("remoteEditorUnavailable")?;
        spawn(Command::new(program).args(["--folder-uri", &self.folder_uri()]))
            .map_err(|_| "remoteEditorUnavailable")
    }

    pub fn open_terminal(&self, preference: &str) -> Result<(), &'static str> {
        self.check_platform()?;
        let program = match self.transport {
            Transport::Ssh if cfg!(windows) => "ssh.exe",
            Transport::Ssh => "ssh",
            Transport::Wsl => "wsl.exe",
        };
        let program = super::find_binary(program).ok_or("remoteClientUnavailable")?;
        let args = self.terminal_args();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = preference;
            spawn(Command::new(program).args(args).creation_flags(0x00000010)) // CREATE_NEW_CONSOLE
                .map_err(|_| "remoteTerminalUnavailable")
        }
        #[cfg(not(windows))]
        {
            let home = std::env::home_dir()
                .filter(|path| path.is_dir())
                .ok_or("remoteTerminalUnavailable")?;
            let script = std::iter::once(program.to_string_lossy().as_ref())
                .chain(args.iter().map(String::as_str))
                .map(shell_quote)
                .collect::<Vec<_>>()
                .join(" ");
            let preferred = preference.to_ascii_lowercase();
            if cfg!(target_os = "macos") {
                let terminal = if ["iterm", "ghostty", "warp"]
                    .iter()
                    .any(|name| preferred.contains(name))
                {
                    preference
                } else {
                    "open -a Terminal"
                };
                if super::open_terminal_with_command(&home, terminal, &script, "")
                    || (terminal != "open -a Terminal"
                        && super::open_terminal_with_command(
                            &home,
                            "open -a Terminal",
                            &script,
                            "",
                        ))
                {
                    return Ok(());
                }
            } else {
                let terminal_options = [
                    ("gnome-terminal", "--"),
                    ("ghostty", "-e"),
                    ("konsole", "-e"),
                    ("xfce4-terminal", "-x"),
                    ("kitty", ""),
                    ("foot", ""),
                    ("alacritty", "-e"),
                    ("x-terminal-emulator", "-e"),
                    ("xterm", "-e"),
                ];
                let available = terminal_options
                    .iter()
                    .filter_map(|(name, separator)| {
                        Some((*name, *separator, super::find_binary(name)?))
                    })
                    .collect::<Vec<_>>();
                let chosen = available
                    .iter()
                    .find(|(name, _, _)| preferred.contains(name))
                    .or_else(|| available.first());
                if let Some((_, separator, terminal)) = chosen {
                    let mut command = Command::new(terminal);
                    if !separator.is_empty() {
                        command.arg(separator);
                    }
                    return spawn(command.arg(program).args(args))
                        .map_err(|_| "remoteTerminalUnavailable");
                }
            }
            Err("remoteTerminalUnavailable")
        }
    }

    fn check_platform(&self) -> Result<(), &'static str> {
        if self.transport == Transport::Wsl && !cfg!(windows) {
            return Err("wslRequiresWindows");
        }
        Ok(())
    }
}

pub(super) fn shell_quote(argument: &str) -> String {
    // Keep the escape sequences outside single quotes so both sh and fish
    // interpret apostrophes and backslashes as literal characters.
    let mut quoted = String::from("'");
    for character in argument.chars() {
        match character {
            '\'' => quoted.push_str("'\"'\"'"),
            '\\' => quoted.push_str("'\\\\'"),
            other => quoted.push(other),
        }
    }
    quoted.push('\'');
    quoted
}

fn uri_part(value: &str, path: bool) -> String {
    let mut escaped = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || path && byte == b'/' {
            escaped.push(char::from(byte));
        } else {
            use std::fmt::Write;
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    escaped
}

fn vscode_binary() -> Option<PathBuf> {
    if cfg!(windows) {
        if let Some(program) = super::find_binary("Code.exe") {
            return Some(program);
        }
        if let Some(program) = super::find_binary("code.cmd")
            .and_then(|cli| Some(cli.parent()?.parent()?.join("Code.exe")))
            .filter(|path| path.is_file())
        {
            return Some(program);
        }
        return [
            ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
            ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
            ("ProgramFiles(x86)", r"Microsoft VS Code\Code.exe"),
        ]
        .into_iter()
        .filter_map(|(variable, relative)| {
            Some(PathBuf::from(std::env::var_os(variable)?).join(relative))
        })
        .find(|program| program.is_file());
    }
    super::find_binary("code").or_else(|| {
        let program =
            PathBuf::from("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code");
        (cfg!(target_os = "macos") && program.is_file()).then_some(program)
    })
}

fn spawn(command: &mut Command) -> std::io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_arguments_preserve_paths_and_reject_option_like_targets() {
        let path = "/projects/José's app #1";
        let ssh = Destination::new("ssh", "user@work", path).unwrap();
        assert_eq!(&ssh.terminal_args()[..3], ["-t", "--", "user@work"]);
        assert!(ssh.terminal_args()[3].starts_with("sh -c "));
        assert_eq!(
            ssh.folder_uri(),
            "vscode-remote://ssh-remote+user%40work/projects/Jos%C3%A9%27s%20app%20%231"
        );
        let wsl = Destination::new("wsl", "Ubuntu Work", path).unwrap();
        assert_eq!(
            wsl.terminal_args(),
            ["--distribution", "Ubuntu Work", "--cd", path]
        );
        assert_eq!(
            wsl.folder_uri(),
            "vscode-remote://wsl+Ubuntu%20Work/projects/Jos%C3%A9%27s%20app%20%231"
        );
        for target in ["-oProxyCommand=x", "host; exit", "user@@host", "host\nnext"] {
            assert!(Destination::new("ssh", target, path).is_err());
        }
        assert!(Destination::new("wsl", "Ubuntu", "relative/path").is_err());
        assert!(Destination::new("wsl", "Ubuntu", "/has\nnewline").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn positional_arguments_round_trip_through_unix_shells() {
        let path = r#"/projects/José's \ app #1 $(example)"#;
        let ssh = Destination::new("ssh", "host", path).unwrap();
        let input = ssh.terminal_args().pop().unwrap();
        for shell in ["/bin/sh", "fish"] {
            let Some(shell) = PathBuf::from(shell)
                .is_absolute()
                .then(|| PathBuf::from(shell))
                .or_else(|| super::super::find_binary(shell))
            else {
                continue;
            };
            for value in [path, input.as_str()] {
                let output = Command::new(&shell)
                    .args(["-c", &format!("printf '%s' {}", shell_quote(value))])
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(output.stdout, value.as_bytes());
            }
        }
    }
}
