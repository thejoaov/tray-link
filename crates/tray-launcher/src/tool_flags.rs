pub fn parse_flags(text: &str) -> Option<Vec<String>> {
    let mut arguments = Vec::new();
    let mut argument = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        match (quote, character) {
            (None, ' ' | '\t') => {
                if started {
                    arguments.push(std::mem::take(&mut argument));
                    started = false;
                }
                continue;
            }
            (_, character) if character.is_control() => return None,
            (None, '"' | '\'') => quote = Some(character),
            (Some(delimiter), character) if delimiter == character => quote = None,
            (Some('"'), '\\') => {
                let mut slashes = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    slashes += 1;
                }
                if chars.next_if_eq(&'"').is_some() {
                    argument.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 0 {
                        quote = None;
                    } else {
                        argument.push('"');
                    }
                } else {
                    argument.extend(std::iter::repeat_n('\\', slashes));
                }
            }
            (None, '\\')
                if chars
                    .peek()
                    .is_some_and(|next| matches!(next, '"' | '\'' | ' ')) =>
            {
                argument.push(chars.next().expect("the escape character was checked"));
            }
            _ => argument.push(character),
        }
        started = true;
    }
    if quote.is_some() {
        return None;
    }
    if started {
        arguments.push(argument);
    }
    Some(arguments)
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

#[cfg(any(windows, test))]
pub(super) fn windows_command(template: &str, arguments: Vec<String>) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let script_args = format!("/D /V:ON /S /C {}", windows_script(template));
    let flags = windows_arguments(&arguments);
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         function Decode($value) {{ [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($value)) }}; \
         $info=New-Object System.Diagnostics.ProcessStartInfo; \
         $info.FileName=\"$env:SystemRoot\\System32\\cmd.exe\"; \
         $info.Arguments=Decode '{}'; \
         $info.UseShellExecute=$false; \
         $info.EnvironmentVariables['TRAY_LINK_TOOL_ARGUMENTS']=Decode '{}'; \
         $child=[System.Diagnostics.Process]::Start($info); \
         $child.WaitForExit(); exit $child.ExitCode",
        STANDARD.encode(script_args),
        STANDARD.encode(flags),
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
pub(super) fn windows_script(template: &str) -> String {
    // Delayed expansion inserts the prepared arguments after cmd parses its operators.
    format!("\"{template} !TRAY_LINK_TOOL_ARGUMENTS!\"")
}

#[cfg(any(windows, test))]
pub(super) fn windows_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| windows_argument(argument))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(target_os = "macos")]
pub(super) fn macos_app_arguments(template: &str, arguments: &[String]) -> bool {
    !arguments.is_empty()
        && !template.contains([';', '&', '|', '<', '>', '\n'])
        && parse_flags(template).is_some_and(|words| {
            matches!(
                words.first().map(String::as_str),
                Some("open" | "/usr/bin/open")
            ) && words
                .iter()
                .any(|word| matches!(word.as_str(), "-a" | "-b"))
                && !words.iter().any(|word| word == "--args")
        })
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
        assert!(parse_flags("--label \u{1b}").is_none());
        assert_eq!(
            parse_flags(r"--color #ff0000 --path C:\dev\project --share \\server\share").unwrap(),
            [
                "--color",
                "#ff0000",
                "--path",
                r"C:\dev\project",
                "--share",
                r"\\server\share"
            ],
        );
    }

    #[test]
    fn keeps_windows_paths_with_quotes_or_trailing_backslashes() {
        assert_eq!(
            parse_flags(r#"--path "C:\My Projects\\" --share "\\server\my share" --name "a\"b""#)
                .unwrap(),
            [
                "--path",
                r"C:\My Projects\",
                "--share",
                r"\\server\my share",
                "--name",
                "a\"b",
            ]
        );
    }

    #[test]
    fn quotes_windows_arguments_with_spaces_quotes_and_trailing_backslashes() {
        assert_eq!(windows_argument(""), "\"\"");
        assert_eq!(windows_argument("two words"), "\"two words\"");
        assert_eq!(windows_argument("a\\\"b\\"), "\"a\\\\\\\"b\\\\\"");
    }

    #[test]
    fn windows_terminal_carries_unicode_values_without_interpolating_them() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};

        let template = "C:\\tools\\O’Connor.exe";
        let flag = "--name=O’Connor & Sons";
        let command = windows_command(template, vec![flag.into()]);
        let encoded = command.split_whitespace().last().unwrap();
        let bytes = STANDARD.decode(encoded).unwrap();
        let words = bytes
            .chunks_exact(2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
            .collect::<Vec<_>>();
        let script = String::from_utf16(&words).unwrap();
        assert!(!script.contains('’'));
        assert!(
            script
                .contains(&STANDARD.encode(format!("/D /V:ON /S /C {}", windows_script(template))))
        );
        assert!(script.contains(&STANDARD.encode(windows_argument(flag))));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn recognizes_open_templates_that_need_app_arguments() {
        let flags = vec!["--mode=desktop".into()];
        assert!(macos_app_arguments("open -a 'Test App'", &flags));
        assert!(!macos_app_arguments("open -a 'Test App' --args", &flags));
        assert!(!macos_app_arguments(
            "open -a 'Test App' && another-command",
            &flags
        ));
        assert!(!macos_app_arguments("open -a 'Test App'", &[]));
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
