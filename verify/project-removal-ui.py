"""Exercise the real Linux WebView with an isolated Tray Link profile."""

import json
import os
from pathlib import Path
import subprocess
import sys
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

if len(sys.argv) != 2:
    sys.exit("Usage: python3 verify/project-removal-ui.py APP_BINARY")
app_path = str(Path(sys.argv[1]).resolve(strict=True))

with tempfile.TemporaryDirectory() as temporary:
    folder = Path(temporary)
    profile = folder / "profile"
    profile.mkdir()
    config = profile / "config.json"
    paths, projects = {}, []
    for i, label in enumerate(["Delete Disk Fixture", "Remove Registration", "Cancel Removal", "Immediate Removal"]):
        project_dir = folder / label
        project_dir.mkdir()
        (project_dir / "fixture.txt").write_text(label)
        paths[label] = project_dir
        projects.append({
            "id": f"smoke-{i}", "name": label, "path": str(project_dir), "position": i,
            "createdAt": "2026-01-01T10:00:00.000Z", "updatedAt": "2026-01-01T10:00:00.000Z",
        })
    projects[0]["isFavorite"] = True
    projects[1]["tag"] = "Fixture team"
    projects[3]["lastOpenedAt"] = "2026-01-02T10:00:00.000Z"
    config.write_text(json.dumps({
        "projects": projects,
        "user-preferences": {"locale": "en", "requireProjectDeletionConfirmation": True, "removeFromDiskByDefault": False},
    }))
    env = dict(os.environ, TRAY_LINK_PREVIEW_CONFIG_DIR=str(profile), WEBKIT_DISABLE_DMABUF_RENDERER="1")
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

        def popover():
            wait_for(lambda: select_window(lambda url: url in ("tauri://localhost/", "tauri://localhost/index.html")))

        def dialog():
            wait_for(lambda: select_window(lambda url: "view=remove-project" in url))

        def names():
            return [item["name"] for item in json.loads(config.read_text())["projects"]]

        def body_has(*labels):
            return connection("POST", "/execute/sync", {
                "script": "return arguments[0].every(label => document.body.innerText.includes(label))",
                "args": [labels],
            })

        popover()
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        wait_for(lambda: body_has("Recents"))
        click('[aria-label="None"]')
        wait_for(lambda: body_has("Favorites", "Fixture team", "Uncategorized"))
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
        connection("POST", search_url + "/clear", {})
        connection("POST", search_url + "/value", {"text": "does-not-match-any-project"})
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 0)
        connection("POST", search_url + "/clear", {})
        wait_for(lambda: len(elements('[aria-label="Remove project"]')) == 4)
        assert names() == list(paths)
        print("PASS search with manual ordering and no groups", flush=True)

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
    finally:
        if root:
            try:
                request("DELETE", root)
            except (OSError, RuntimeError):
                pass
        driver.terminate()
        driver.wait(timeout=5)
