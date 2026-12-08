#![cfg(target_os = "macos")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use serde_json::json;

#[test]
fn t3_opens_the_project_through_its_desktop_command() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    let project = root.join("Projeto ação & mac");
    let profile = root.join("profile");
    let t3_home = root.join("t3");
    let shim = t3_home.join("bin/t3");
    let trace = root.join("trace");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir(&profile).unwrap();
    fs::create_dir_all(shim.parent().unwrap()).unwrap();
    fs::write(
        &shim,
        "#!/bin/sh\nprintf '%s\\n' \"$PWD\" \"$@\" > \"$TRAY_LINK_TRACE\"\n",
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    // Fail safely if a regression tries to drive Terminal with AppleScript.
    let osascript = root.join("osascript");
    fs::write(&osascript, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&osascript, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        profile.join("config.json"),
        json!({
            "projects": [{"id": "qa", "name": "Launch test", "path": project}],
            "user-preferences": {
                "defaultTerminal": "open -a Terminal",
                "customAiTools": [{"name": "T3 Code", "command": "t3", "flags": "--log-level debug"}]
            }
        })
        .to_string(),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_tlink-preview"))
        .args(["open", "qa", "--ai", "t3-code"])
        .env("TRAY_LINK_PREVIEW_CONFIG_DIR", &profile)
        .env("T3CODE_HOME", &t3_home)
        .env("TRAY_LINK_TRACE", &trace)
        .env("PATH", &root)
        .output()
        .unwrap();
    let recorded = fs::read_to_string(&trace);
    fs::remove_dir_all(&root).unwrap();

    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("in T3 Code"));
    let recorded = recorded.unwrap();
    let mut args = recorded.lines();
    assert_eq!(args.next(), project.to_str());
    assert_eq!(
        args.collect::<Vec<_>>(),
        ["app", "--log-level", "debug", project.to_str().unwrap()]
    );
}
