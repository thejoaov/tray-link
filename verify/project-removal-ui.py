"""Exercise the real Linux WebView with an isolated Tray Link profile."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import urllib.error
import urllib.request


def wait_for(action):
    for _ in range(80):
        value = action()
        if value:
            return value
        time.sleep(0.15)
    raise AssertionError("Timed out waiting for " + repr(action))


def request(method, endpoint, body=None):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(
        "http://127.0.0.1:4444" + endpoint,
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req, timeout=15) as response:
            return json.load(response)["value"]
    except urllib.error.HTTPError as error:
        raise RuntimeError(error.read().decode()) from error


ELEMENT = "element-6066-11e4-a52e-4f735466cecf"

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("app_binary", type=Path)
profiles = parser.add_mutually_exclusive_group()
profiles.add_argument("--upgrade-cli", type=Path)
profiles.add_argument("--installed-cli", type=Path)
args = parser.parse_args()
app_path = str(args.app_binary.resolve(strict=True))
cli_option = args.upgrade_cli or args.installed_cli
cli = cli_option.resolve(strict=True) if cli_option else None

with tempfile.TemporaryDirectory() as temporary:
    folder = Path(temporary)
    profile = folder / "profile"
    profile.mkdir()
    config = profile / "config.json"
    paths, projects = {}, []
    for i, label in enumerate(["Delete Disk Fixture", "Remove Registration", "Cancel Removal", "Immediate Removal"]):
        parent = folder / ("long-project-directory-" * 8) if i < 2 else folder
        project_dir = parent / label
        project_dir.mkdir(parents=True)
        (project_dir / "fixture.txt").write_text(label)
        paths[label] = project_dir
        projects.append({
            "id": f"smoke-{i}", "name": label, "path": str(project_dir), "position": i,
            "createdAt": "2026-01-01T10:00:00.000Z", "updatedAt": "2026-01-01T10:00:00.000Z",
        })
    projects[0]["isFavorite"] = True
    projects[1]["tag"] = "Fixture team"
    projects[3]["lastOpenedAt"] = "2026-01-02T10:00:00.000Z"
    editor = folder / "fixture-editor"
    editor.write_text('#!/bin/sh\nprintf "%s" "$1" > "$1/launch.txt"\n')
    editor.chmod(0o700)
    failing_editor = folder / "failing-editor"
    failing_editor.write_text('#!/bin/sh\nexit 1\n')
    failing_editor.chmod(0o700)
    initial = {
        "projects": projects,
        "user-preferences": {
            "locale": "en", "requireProjectDeletionConfirmation": True, "removeFromDiskByDefault": False,
            "showProjectPositions": False,
            "customEditors": [
                {"id": "fixture", "name": "Fixture editor", "command": str(editor), "binary": str(editor)},
                {"id": "failing", "name": "Failing editor", "command": str(failing_editor), "binary": str(failing_editor)},
            ],
            "defaultEditor": str(editor),
        },
    }
    env = dict(os.environ, WEBKIT_DISABLE_DMABUF_RENDERER="1")
    env.pop("TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR", None)
    if cli:
        # Use the normal Linux configuration paths inside an isolated XDG profile.
        env.pop("TRAY_LINK_PREVIEW_CONFIG_DIR", None)
        env["XDG_CONFIG_HOME"] = str(profile)
        previous = profile / "TrayLink" / "config.json"
        previous.parent.mkdir()
        preview_config = profile / "com.traylink.rust-preview" / "config.json"
        config = previous if args.installed_cli else preview_config
        initial["future-preference"] = {"kept": True}
        source_bytes = json.dumps({
            "projects": json.dumps(initial["projects"]),
            "user-preferences": json.dumps(initial["user-preferences"]),
            "future-preference": initial["future-preference"],
        }).encode()
        previous.write_bytes(source_bytes)
    else:
        env["TRAY_LINK_PREVIEW_CONFIG_DIR"] = str(profile)
        config.write_text(json.dumps(initial))
    driver = subprocess.Popen(["tauri-driver"], env=env)
    root = None
    try:
        def ready():
            try:
                return request("GET", "/status")
            except OSError:
                return None

        wait_for(ready)
        session = request("POST", "/session", {"capabilities": {"alwaysMatch": {"tauri:options": {"application": app_path}}}})
        root = "/session/" + session["sessionId"]

        def connection(method, endpoint, body=None):
            return request(method, root + endpoint, body)

        def select_window(query):
            for handle in connection("GET", "/window/handles"):
                connection("POST", "/window", {"handle": handle})
                url = connection("GET", "/url")
                if query(url):
                    return handle
            return None

        def elements(css):
            return connection("POST", "/elements", {"using": "css selector", "value": css})

        def click(css, index=0):
            match = wait_for(lambda: (items[index] if len(items := elements(css)) > index else None))
            try:
                connection("POST", "/element/" + match[ELEMENT] + "/click", {})
            except RuntimeError as e:
                if "no such window" not in str(e).lower():
                    raise

        def click_in_menu(css):
            def scroll_to_control():
                return connection("POST", "/execute/sync", {
                    "script": """
                        const control = document.querySelector(arguments[0])
                        if (!control) return false
                        control.scrollIntoView({ block: 'center' })
                        const { x, y, width, height } = control.getBoundingClientRect()
                        return control.contains(document.elementFromPoint(x + width / 2, y + height / 2))
                    """,
                    "args": [css],
                })
            wait_for(scroll_to_control)
            click(css)

        def popover():
            wait_for(lambda: select_window(lambda url: "view=popover" in url))

        def dialog():
            wait_for(lambda: select_window(lambda url: "view=remove-project" in url))

        def project_records():
            records = json.loads(config.read_text())["projects"]
            return json.loads(records) if isinstance(records, str) else records

        def names():
            return [item["name"] for item in project_records()]

        def project(name):
            return next(item for item in project_records() if item["name"] == name)

        def body_has(*labels):
            return connection("POST", "/execute/sync", {
                "script": "return arguments[0].every(label => document.body.innerText.includes(label))",
                "args": [labels],
            })

        def drag_before(source, target):
            handle = elements(f'[data-drag="{source}"]')[0][ELEMENT]
            start = connection("GET", f"/element/{handle}/rect")
            row = elements(f'[data-row="{target}"]')[0][ELEMENT]
            destination = connection("GET", f"/element/{row}/rect")
            x = int(start["x"] + start["width"] / 2)
            connection("POST", "/actions", {"actions": [{
                "type": "pointer", "id": "drag", "parameters": {"pointerType": "mouse"}, "actions": [
                    {"type": "pointerMove", "duration": 0, "x": x, "y": int(start["y"] + start["height"] / 2)},
                    {"type": "pointerDown", "button": 0},
                    {"type": "pointerMove", "duration": 250, "x": x, "y": int(destination["y"] + 18)},
                    {"type": "pause", "duration": 150},
                    {"type": "pointerUp", "button": 0},
                ],
            }]})
            connection("DELETE", "/actions")

        popover()
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        wait_for(lambda: body_has("Recents"))
        if cli:
            assert names() == list(paths)
            cli_list = subprocess.check_output([cli, "list"], env=env, text=True)
            assert all(name in cli_list for name in paths)
            if args.upgrade_cli:
                assert previous.read_bytes() == source_bytes
            else:
                assert not preview_config.exists(), "FAIL the installed app or CLI created a preview profile"
            print("PASS the desktop and the CLI found the existing projects", flush=True)
        click('[data-row="smoke-1"] [aria-label="Mark as favorite"]')
        wait_for(lambda: project("Remove Registration").get("isFavorite") is True)
        click('[data-row="smoke-1"] [aria-label="Remove from favorites"]')
        wait_for(lambda: project("Remove Registration")["isFavorite"] is False)
        click('[data-row="smoke-1"] [aria-label="Open in editor"]')
        launch_record = paths["Remove Registration"] / "launch.txt"
        wait_for(lambda: project("Remove Registration").get("lastOpenedTool", {}).get("command") == str(editor))
        assert launch_record.read_text() == str(paths["Remove Registration"])
        print("PASS favorite changes and editor launch record", flush=True)

        click('[aria-label="None"]')
        wait_for(lambda: body_has("Favorites", "Fixture team", "Uncategorized"))
        click('[data-section="header-tag-Fixture team"]')
        wait_for(lambda: len(elements('[data-row="smoke-1"]')) == 0)
        click('[data-section="header-tag-Fixture team"]')
        wait_for(lambda: bool(elements('[data-row="smoke-1"]')))
        click('[data-row="smoke-1"] [aria-label="More actions"]')
        click('button[data-action="defaults"]')
        click('button[data-action="defaultTool"][data-kind="editor"][data-command$="fixture-editor"]')
        wait_for(lambda: project("Remove Registration").get("defaultEditor") == str(editor))
        click('button[data-action="defaults"]')
        wait_for(lambda: not elements('button[data-action="defaultTool"]'))
        visible_tag_input = '.tag-form:not([hidden]) [name="name"]'
        click_in_menu('[data-local="edit-tag"]')
        click_in_menu(visible_tag_input)
        tag_input = elements(visible_tag_input)[0][ELEMENT]
        connection("POST", f"/element/{tag_input}/clear", {})
        connection("POST", f"/element/{tag_input}/value", {"text": "Discard this draft"})
        assert elements('[data-local="cancel-tag"]'), "FAIL the tag draft lacks a cancel control"
        click_in_menu('[data-local="cancel-tag"]')
        assert project("Remove Registration")["tag"] == "Fixture team"
        click_in_menu('[data-local="edit-tag"]')
        click_in_menu(visible_tag_input)
        tag_input = elements(visible_tag_input)[0][ELEMENT]
        assert connection("GET", f"/element/{tag_input}/property/value") == "Fixture team"
        connection("POST", f"/element/{tag_input}/clear", {})
        connection("POST", f"/element/{tag_input}/value", {"text": "Updated team"})
        click_in_menu('button[data-color="#34C759"]')
        wait_for(lambda: connection("POST", "/execute/sync", {
            "script": "return Boolean(document.querySelector('.project h2')?.textContent?.startsWith('Delete Disk Fixture'));",
            "args": [],
        }))
        assert connection("POST", "/execute/sync", {
            "script": "return document.querySelector('.tag-form:not([hidden]) input[name=name]')?.value;",
            "args": [],
        }) == "Updated team"
        click_in_menu('.tag-form button[type="submit"]')
        wait_for(lambda: project("Remove Registration")["tag"] == "Updated team||#34C759")
        wait_for(lambda: body_has("Updated team"))
        click_in_menu('.tag-remove')
        wait_for(lambda: "tag" not in project("Remove Registration"))
        print("PASS collapsing a tag group, selecting a per-project editor and editing a tag", flush=True)

        click('[aria-label="By Tag"]')
        wait_for(lambda: bool(elements('[aria-label="By Parent Folder"]')))
        click('[aria-label="By Parent Folder"]')
        wait_for(lambda: bool(elements('[aria-label="None"]')))
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        print("PASS recent projects and project grouping", flush=True)

        search = elements('input[placeholder="Search projects"]')[0][ELEMENT]
        search_url = f"/element/{search}"
        connection("POST", search_url + "/value", {"text": "Remove Registration"})
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 1)
        click('#clear-search')
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        connection("POST", search_url + "/value", {"text": "does-not-match-any-project"})
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 0)
        click('#clear-search')
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        assert names() == list(paths)
        print("PASS search with manual ordering and no groups", flush=True)

        drag_before("smoke-1", "smoke-0")
        wait_for(lambda: names()[:2] == ["Remove Registration", "Delete Disk Fixture"])
        wait_for(lambda: elements('[data-drag]')[0][ELEMENT] == elements('[data-drag="smoke-1"]')[0][ELEMENT])
        drag_before("smoke-0", "smoke-1")
        wait_for(lambda: names() == list(paths))
        wait_for(lambda: elements('[data-drag]')[0][ELEMENT] == elements('[data-drag="smoke-0"]')[0][ELEMENT])
        print("PASS pointer reorder and restored order", flush=True)

        # Exercise the macOS display rule in the real WebKit renderer on Linux.
        connection("POST", "/execute/sync", {
            "script": "document.querySelector('#popover').dataset.platform = 'macos'",
            "args": [],
        })
        connection("POST", search_url + "/value", {"text": "Fixture"})
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 1)
        click('#clear-search')

        def path_previews_preserve_ends():
            names = ("Delete Disk Fixture", "Remove Registration")
            return connection("POST", "/execute/sync", {
                "script": """
                    const previews = new Map([...document.querySelectorAll('.project-path')]
                        .map(label => [label.title, label.textContent]))
                    return arguments[0].every(([path, name]) => {
                        const text = previews.get(path)
                        return text?.startsWith('/tmp/') && text.includes('…') && text.endsWith(name)
                    })
                """,
                "args": [[(str(paths[name]), name) for name in names]],
            })

        wait_for(path_previews_preserve_ends)
        connection("POST", "/execute/sync", {
            "script": "document.querySelector('#popover').dataset.platform = 'linux'",
            "args": [],
        })
        print("PASS long macOS-style paths preserve the root, leaf and full tooltip in WebKit", flush=True)

        connection("POST", search_url + "/value", {"text": "Remove Registration"})
        click('[data-row="smoke-1"] [aria-label="More actions"]')

        click('button[data-action="launch"][data-command$="failing-editor"]')

        def invalid_editor_dialog():
            result = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--name", "^Invalid editor$"],
                capture_output=True, text=True,
            )
            return result.stdout.strip()

        error_dialog = wait_for(invalid_editor_dialog)
        subprocess.run(["xdotool", "windowfocus", "--sync", error_dialog, "key", "Escape"], check=True)
        wait_for(lambda: not invalid_editor_dialog())
        assert elements('.context-menu'), "FAIL a failed tool launch closed its menu"
        click('button[data-action="launch"][data-command$="fixture-editor"]')
        wait_for(lambda: not elements('.context-menu'))
        click('#clear-search')
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        print("PASS trying another editor after a failed launch", flush=True)

        click('[aria-label="Remove project"]', 2)
        dialog()
        click("#delete-from-disk")
        assert connection("POST", "/execute/sync", {"script": "return document.getElementById('delete-from-disk').checked", "args": []})
        click("#cancel-removal")
        popover()
        assert "Cancel Removal" in names() and (paths["Cancel Removal"] / "fixture.txt").exists()
        print("PASS cancel after enabling disk deletion", flush=True)

        click('[aria-label="Remove project"]', 1)
        dialog()
        click("#confirm-removal")
        wait_for(lambda: "Remove Registration" not in names())
        popover()
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 3)
        assert (paths["Remove Registration"] / "fixture.txt").exists()
        print("PASS remove registration and refresh while preserving the folder", flush=True)

        click('[aria-label="Remove project"]', 0)
        dialog()
        click("#delete-from-disk")
        click("#confirm-removal")
        wait_for(lambda: "Delete Disk Fixture" not in names())
        assert not paths["Delete Disk Fixture"].exists()
        popover()
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 2)
        print("PASS remove a scratch fixture from the registration and disk", flush=True)

        data = json.loads(config.read_text())
        data["user-preferences"]["requireProjectDeletionConfirmation"] = False
        config.write_text(json.dumps(data))
        click('[aria-label="Remove project"]', 1)
        wait_for(lambda: names() == ["Cancel Removal"])
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 1)
        assert (paths["Immediate Removal"] / "fixture.txt").exists()
        print("PASS direct registration removal with confirmation disabled", flush=True)
        error_log = json.loads(config.read_text()).get("error-log", [])
        assert "project-list:build-view" not in json.dumps(error_log)
        if cli:
            cli_list = subprocess.check_output([cli, "list"], env=env, text=True)
            assert "Cancel Removal" in cli_list
            assert all(name not in cli_list for name in paths if name != "Cancel Removal")
            assert json.loads(config.read_text())["future-preference"] == {"kept": True}
            if args.installed_cli:
                assert not preview_config.exists()
                assert previous.read_bytes() != source_bytes
                print("PASS the desktop and CLI kept using the installed TrayLink profile", flush=True)
            else:
                assert previous.read_bytes() == source_bytes
                print("PASS the CLI observed desktop deletions and the original profile stayed intact", flush=True)
    finally:
        if root:
            try:
                request("DELETE", root)
            except (OSError, RuntimeError):
                pass
        driver.terminate()
        driver.wait(timeout=5)
