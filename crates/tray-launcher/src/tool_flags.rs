pub fn parse_flags(text: &str) -> Option<Vec<String>> {
    if text.contains(['\0', '\r', '\n']) {
        return None;
    }
    shlex::split(text)
}

#[cfg(not(windows))]
pub(super) fn shell_command(template: &str, arguments: &[String]) -> String {
    let mut command = template.to_owned();
    for argument in arguments {
        command.push(' ');
        command.push_str(&super::remote::shell_quote(argument));
    }
    command
}

#[cfg(windows)]
pub(super) fn windows_command(
    template: &str,
    mut arguments: Vec<String>,
    target: Option<&std::path::Path>,
) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    if let Some(target) = target {
        arguments.push(target.to_string_lossy().into_owned());
    }
    let arguments = arguments
        .iter()
        .map(|argument| windows_argument(argument))
        .collect::<Vec<_>>()
        .join(" ");
    // cmd expands the argument environment variable after parsing shell
    // operators. Its value can contain quotes, percent signs and metacharacters.
    let command = format!("/D /V:ON /S /C \"{template} !TRAY_LINK_TOOL_ARGUMENTS!\"");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $info=New-Object System.Diagnostics.ProcessStartInfo; \
         $info.FileName=\"$env:SystemRoot\\System32\\cmd.exe\"; \
         $info.Arguments='{}'; \
         $info.UseShellExecute=$false; \
         $info.EnvironmentVariables['TRAY_LINK_TOOL_ARGUMENTS']='{}'; \
         $child=[System.Diagnostics.Process]::Start($info); \
         $child.WaitForExit(); exit $child.ExitCode",
        command.replace('\'', "''"),
        arguments.replace('\'', "''"),
    );
    let encoded = STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    format!("powershell.exe -NoProfile -EncodedCommand {encoded}")
}

#[cfg(any(windows, test))]
fn windows_argument(argument: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for character in argument.chars() {
        if character == '\\' {
            slashes += 1;
            continue;
        }
        if character == '"' {
            quoted.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        quoted.extend(std::iter::repeat_n('\\', slashes));
        slashes = 0;
        quoted.push(character);
    }
    quoted.extend(std::iter::repeat_n('\\', 2 * slashes));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quotes_without_expanding_values() {
        assert_eq!(
            parse_flags(
                r#"--mode=desktop --log-level all --completions="fish" --name "two words" '$HOME'"#
            )
            .unwrap(),
            [
                "--mode=desktop",
                "--log-level",
                "all",
                "--completions=fish",
                "--name",
                "two words",
                "$HOME"
            ],
        );
        assert!(parse_flags(r#"--name "unfinished"#).is_none());
    }

    #[test]
    fn quotes_windows_arguments_with_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(windows_argument(""), "\"\"");
        assert_eq!(windows_argument("two words"), "\"two words\"");
        assert_eq!(windows_argument("a\\\"b\\"), "\"a\\\\\\\"b\\\\\"");
    }

    #[cfg(not(windows))]
    #[test]
    fn forwards_literal_arguments_through_the_shell() {
        use std::process::Command;

        let arguments = vec![
            "two words".into(),
            "$HOME; & |".into(),
            "a'b\\c".into(),
            "".into(),
        ];
        for shell in ["/bin/sh", "/opt/homebrew/bin/fish"] {
            if !std::path::Path::new(shell).is_file() {
                continue;
            }
            let output = Command::new(shell)
                .args(["-c", &shell_command("printf '<%s>'", &arguments)])
                .output()
                .unwrap();
            assert!(output.status.success(), "{shell}");
            assert_eq!(output.stdout, b"<two words><$HOME; & |><a'b\\c><>");
        }
    }
}
