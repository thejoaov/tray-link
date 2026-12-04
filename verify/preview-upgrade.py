"""Verify first-run migration through the Rust CLI with disposable profiles."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cli_binary", type=Path)
parser.add_argument("--desktop", type=Path, help="verify desktop-first startup too")
args = parser.parse_args()
cli = args.cli_binary.resolve(strict=True)

with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary)
    source, target, legacy = [root / name for name in ("previous", "current", "legacy")]
    source.mkdir()
    legacy.mkdir()
    project = {"id": "before", "name": "Previous project", "path": str(root / "project"),
               "tag": "Design", "favoritePosition": 2, "isFavorite": True, "position": 4}
    preferences = {"locale": "pt", "defaultEditor": "code", "showRecentProjects": False}
    original = json.dumps({
        "projects": json.dumps([project]),
        "user-preferences": json.dumps(preferences),
        "future": {"key": "keep me"},
    }).encode()
    previous = source / "config.json"
    previous.write_bytes(original)
    legacy_project = {**project, "id": "older", "name": "Older project",
                      "path": str(root / "older-project")}
    (legacy / "config.json").write_text(json.dumps({"projects": [legacy_project]}))
    env = dict(os.environ, TRAY_LINK_PREVIEW_CONFIG_DIR=str(target),
               TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR=str(source),
               TRAY_LINK_PREVIEW_LEGACY_DIR=str(legacy))

    def run(*command, environment=env):
        return subprocess.check_output([cli, *command], env=environment, text=True)

    run("migrate", "--dry-run")
    assert not target.exists(), "FAIL --dry-run initialized the profile"
    assert "Previous project" in run("list"), "FAIL the first CLI run did not adopt the previous profile"
    config = target / "config.json"
    data = json.loads(config.read_text())
    assert json.loads(data["projects"]) == [project]
    assert json.loads(data["user-preferences"]) == preferences
    assert data["future"] == {"key": "keep me"}
    run("remove", "before")
    assert "Previous project" not in run("list"), "FAIL a removed project returned on reopen"
    assert json.loads(config.read_text())["projects"] == []
    assert previous.read_bytes() == original

    racing_env = dict(env, TRAY_LINK_PREVIEW_CONFIG_DIR=str(root / "concurrent"))
    additions = []
    for name in ("First addition", "Second addition"):
        path = root / name
        path.mkdir()
        additions.append(subprocess.Popen([cli, "add", path], env=racing_env,
                                          stdout=subprocess.PIPE, stderr=subprocess.PIPE))
    for process in additions:
        output, error = process.communicate(timeout=15)
        assert process.returncode == 0, error or output
    listing = run("list", environment=racing_env)
    assert all(name in listing for name in ("Previous project", "First addition", "Second addition"))
    assert previous.read_bytes() == original

    if sys.platform.startswith("linux"):
        normal = root / "xdg"
        canonical = normal / "TrayLink" / "config.json"
        canonical.parent.mkdir(parents=True)
        canonical.write_bytes(original)
        normal_env = dict(env, XDG_CONFIG_HOME=str(normal))
        normal_env.pop("TRAY_LINK_PREVIEW_CONFIG_DIR")
        normal_env.pop("TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR")
        assert "Previous project" in run("list", environment=normal_env)
        assert (normal / "com.traylink.rust-preview" / "config.json").is_file()
        assert canonical.read_bytes() == original

    print("PASS CLI first-run data, concurrent additions, original preservation and side-effect-free dry run")

    if args.desktop:
        desktop = args.desktop.resolve(strict=True)
        desktop_profile = root / "desktop-first"
        desktop_env = dict(env, TRAY_LINK_PREVIEW_CONFIG_DIR=str(desktop_profile))
        with (root / "desktop.log").open("w+") as log:
            process = subprocess.Popen([desktop, "--autostart"], env=desktop_env,
                                       stdout=log, stderr=subprocess.STDOUT)
            try:
                desktop_config = desktop_profile / "config.json"
                for _ in range(80):
                    if desktop_config.is_file() or process.poll() is not None:
                        break
                    time.sleep(.15)
                log.seek(0)
                assert process.poll() is None, f"FAIL desktop exited with {process.returncode}\n{log.read()}"
                assert desktop_config.is_file(), f"FAIL desktop did not initialize its profile\n{log.read()}"
                assert json.loads(desktop_config.read_text())["future"] == {"key": "keep me"}
                assert "Previous project" in run("list", environment=desktop_env)
                assert previous.read_bytes() == original
                print("PASS desktop-first startup and the bundled CLI share the imported profile")
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=10)
