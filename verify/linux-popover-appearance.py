"""Check the Linux popover theme and keyboard search in the real WebView."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import urllib.request


def request(method, path, data=None):
    body = json.dumps(data).encode() if data is not None else None
    query = urllib.request.Request(
        f"http://127.0.0.1:4444{path}",
        data=body,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(query, timeout=10) as response:
        return json.load(response)["value"]


def wait_for(check, message):
    for _ in range(80):
        try:
            if result := check():
                return result
        except OSError:
            pass
        time.sleep(0.15)
    raise AssertionError(message)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("app", type=Path)
parser.add_argument("--theme", choices=["light", "dark"], default="light")
parser.add_argument("--capture", type=Path)
args = parser.parse_args()

with tempfile.TemporaryDirectory() as directory:
    scratch = Path(directory)
    profile = scratch / "profile"
    profile.mkdir()
    (profile / "config.json").write_text(json.dumps({
        "projects": [{"id": "demo", "name": "Tray Link Demo", "path": "/tmp/Demo", "position": 0}],
        "user-preferences": {"locale": "en"},
    }))
    env = dict(
        os.environ,
        XDG_CONFIG_HOME=str(scratch),
        TRAY_LINK_PREVIEW_CONFIG_DIR=str(profile),
        WEBKIT_DISABLE_DMABUF_RENDERER="1",
        GTK_THEME="Adwaita:dark" if args.theme == "dark" else "Adwaita",
    )
    driver = subprocess.Popen(["tauri-driver"], env=env)
    session = None
    try:
        wait_for(lambda: request("GET", "/status"), "The WebDriver did not start")
        capabilities = {"alwaysMatch": {"tauri:options": {"application": str(args.app.resolve(strict=True))}}}
        session = request("POST", "/session", {"capabilities": capabilities})["sessionId"]
        root = f"/session/{session}"

        def evaluate(source):
            return request("POST", root + "/execute/sync", {"script": source, "args": []})

        def key(value):
            request("POST", root + "/actions", {"actions": [{
                "type": "key", "id": "keyboard", "actions": [
                    {"type": "keyDown", "value": value},
                    {"type": "keyUp", "value": value},
                ],
            }]})

        wait_for(lambda: evaluate(
            "return document.hasFocus() && document.fonts.status === 'loaded' && "
            "document.querySelector('#project-list').innerText.includes('Tray Link Demo')"
        ), "The popover did not render the project and gain focus")
        style = evaluate("""
            const popover = document.querySelector('#popover')
            const title = getComputedStyle(document.querySelector('#toolbar h1'))
            const input = document.getElementById('project-search')
            return {
                dark: matchMedia('(prefers-color-scheme: dark)').matches,
                background: getComputedStyle(popover).backgroundColor,
                titleFont: title.fontFamily,
                titleFontSynthesis: title.fontSynthesis,
                titleColor: title.color,
                titleOpacity: title.opacity,
                bodyFont: getComputedStyle(popover).fontFamily,
                searchFocused: document.activeElement === input,
                searchOutline: getComputedStyle(input).outlineStyle,
            }
        """)
        print(json.dumps(style, sort_keys=True), flush=True)
        if args.capture:
            window = subprocess.check_output(
                ["xdotool", "search", "--onlyvisible", "--name", "^Tray Link$"], text=True
            ).splitlines()[0]
            dump = subprocess.check_output(["xwd", "-silent", "-id", window])
            subprocess.run(["convert", "xwd:-", str(args.capture)], input=dump, check=True)

        assert not style["searchFocused"], "FAIL opening the Linux popover focused search automatically"
        assert style["searchOutline"] == "none", "FAIL the idle search field displayed an outline"
        assert style["dark"] == (args.theme == "dark"), "FAIL WebKit did not use the requested theme"
        expected_bg, expected_title = {
            "light": ("rgb(234, 236, 236)", "rgb(36, 36, 36)"),
            "dark": ("rgb(37, 41, 40)", "rgb(222, 223, 223)"),
        }[args.theme]
        assert style["background"] == expected_bg, "FAIL the Linux popover background differs from the reference"
        assert "Inter-SemiBold" in style["titleFont"], "FAIL the heading does not use the reference font"
        assert style["titleFontSynthesis"] == "none", "FAIL the heading synthesizes a different weight"
        assert style["titleColor"] == expected_title and style["titleOpacity"] == "0.85"
        assert style["bodyFont"].endswith("Roboto, sans-serif"), "FAIL the font fallback differs from the reference"

        for _ in range(8):
            key("\ue004")  # Tab
            if evaluate("return document.activeElement.id === 'project-search'"):
                break
        else:
            raise AssertionError("FAIL Tab never reached search")
        assert evaluate("return getComputedStyle(document.activeElement).outlineStyle === 'solid'"), (
            "FAIL the keyboard-focused search field lost its focus indicator"
        )
        key("z")
        wait_for(lambda: evaluate(
            "return document.getElementById('project-search').value === 'z' && "
            "!document.querySelector('#project-list').innerText.includes('Tray Link Demo')"
        ), "FAIL entering a query with the keyboard did not filter the projects")
        print(f"PASS {args.theme} Linux popover palette, initial focus and keyboard search")
    finally:
        try:
            if session:
                request("DELETE", f"/session/{session}")
        finally:
            driver.terminate()
            driver.wait(timeout=10)
