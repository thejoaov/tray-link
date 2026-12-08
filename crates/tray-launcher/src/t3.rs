use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub(super) fn home() -> Option<PathBuf> {
    env::var_os("T3CODE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".t3")))
}

pub(super) enum Activation {
    Opened,
    WaitingForDesktop,
    WaitingForRenderer,
    Failed,
}

pub(super) fn activate(mut command: Command) -> Activation {
    let output = match command.stdin(Stdio::null()).output() {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Activation::WaitingForDesktop;
        }
        Err(_) => return Activation::Failed,
    };
    if output.status.success() {
        return Activation::Opened;
    }

    let messages = [&output.stdout, &output.stderr].map(|stream| String::from_utf8_lossy(stream));
    if messages.iter().any(|text| {
        (text.contains("DesktopAppUnreachableError")
            && ["connect ENOENT", "connect ECONNREFUSED", "connect EBUSY"]
                .iter()
                .any(|error| text.contains(error)))
            || (output.status.code() == Some(127)
                && text.contains("T3 Code has moved or been removed."))
    }) {
        Activation::WaitingForDesktop
    } else if messages.iter().any(|text| {
        text.contains("(renderer-unavailable)")
            && text.contains("The T3 Code window closed before it opened the project.")
    }) {
        // T3 can replace its first window during startup and reject a queued launch.
        Activation::WaitingForRenderer
    } else {
        Activation::Failed
    }
}

pub(super) fn open_when_ready(
    activate: impl Fn() -> Activation,
    start_desktop: impl FnOnce() -> bool,
) -> bool {
    match activate() {
        Activation::Opened => return true,
        Activation::Failed => return false,
        Activation::WaitingForDesktop if !start_desktop() => return false,
        Activation::WaitingForDesktop | Activation::WaitingForRenderer => {}
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(350));
        match activate() {
            Activation::Opened => return true,
            Activation::Failed => return false,
            Activation::WaitingForDesktop | Activation::WaitingForRenderer => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn starts_the_desktop_once_and_retries_until_the_project_opens() {
        let attempts = Cell::new(0);
        let launches = Cell::new(0);
        let opened = open_when_ready(
            || {
                let attempt = attempts.get();
                attempts.set(attempt + 1);
                match attempt {
                    0 => Activation::WaitingForDesktop,
                    1 => Activation::WaitingForRenderer,
                    _ => Activation::Opened,
                }
            },
            || {
                launches.set(launches.get() + 1);
                true
            },
        );
        assert!(opened);
        assert_eq!(launches.get(), 1);
        assert_eq!(attempts.get(), 3);
    }
}
