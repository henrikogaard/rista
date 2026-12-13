"""Rendered Live regression on an isolated macOS test machine.

Run with python3 scripts/dev/live-selection.py SPACE /absolute/path/to/rista
SPACE is a Cua Spaces name. The executable must be on that machine. Use
a 1280 × 801 window at 1× scale with the default interface font. This
uses a fresh profile and note, drives only the process it starts, and keeps
the note, app log and captures for inspection. Requires a dedicated desktop.
"""
import base64
import json
from pathlib import Path
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile
import time

NOTE = """# Field notes

North wind meets the shore.

## Tide table

- First light on the water

A **bold** word, a [local map][map], café é 🐚 and the last line.

The path follows the edge of the fjord before it climbs out of sight. On the other side, a second line wraps across the page with enough words for a careful pointer check.

[map]: https://example.org/map
"""

class Driver:
    def __init__(self, name):
        cua = shutil.which("cua") or "/Applications/Cua Spaces.app/Contents/MacOS/cua"
        self.process = subprocess.Popen([cua, "mcp"], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True)
        self.sequence = 0
        self.request("initialize", protocolVersion="2025-06-18", capabilities={},
                     clientInfo={"name": "rista-ui-test", "version": "1"})
        self.send({"method": "notifications/initialized", "params": {}})
        spaces = json.loads(self.call("list_spaces")[0]["text"])
        self.space, = [s["id"] for s in spaces if s["name"] == name or s["id"] == name]
        self.call("list_tools", space=self.space, name="get_window_state")

    def send(self, request):
        print(json.dumps({"jsonrpc": "2.0", **request}), file=self.process.stdin, flush=True)

    def request(self, method, **params):
        self.sequence += 1
        self.send({"id": self.sequence, "method": method, "params": params})
        for line in self.process.stdout:
            reply = json.loads(line)
            if reply.get("id") == self.sequence:
                if "error" in reply:
                    raise RuntimeError(reply["error"])
                return reply["result"]
        raise RuntimeError("Cua exited")

    def call(self, method, **args):
        response = self.request("tools/call", name=method, arguments=args)
        if response.get("isError"):
            raise RuntimeError([c.get("text", "") for c in response["content"]])
        return response["content"]

    def shell(self, command):
        output = self.call("space_bash", space=self.space, command=command)[0]["text"]
        if not output.endswith("[exit 0]"):
            raise RuntimeError(output)
        return output.removesuffix("[exit 0]").removesuffix("\n")

    def ui(self, tool, **args):
        return self.call("call_tool", space=self.space, tool=tool,
                         arguments={**self.target, **args})

    def open(self, directory, binary):
        pid = self.shell(f"""cd {shlex.quote(directory)} || exit 1
            HOME="$PWD" CFFIXED_USER_HOME="$PWD" TMPDIR="$PWD/tmp/" \\
            nohup {shlex.quote(binary)} "$PWD/Field notes.md" </dev/null >app.log 2>&1 &
            echo $!""")
        self.target = {"pid": int(pid)}
        for _ in range(40):
            time.sleep(0.25)
            data = self.ui("list_windows")[0]["text"]
            window = re.search(r"window_id: (\d+)", data)
            if window:
                self.target["window_id"] = int(window[1])
                time.sleep(1.2)
                self.ui("get_window_state")
                return
        raise RuntimeError(f"Window did not open. Inspect {directory}/app.log")

    def key(self, key, *modifiers):
        self.ui("press_key", key=key, modifiers=list(modifiers))
        time.sleep(0.18)

    def capture(self, path):
        result = self.ui("get_window_state")
        data = next(c["data"] for c in result if c["type"] == "image")
        png = base64.b64decode(data)
        if struct.unpack_from(">II", png, 16) != (1280, 801):
            raise RuntimeError("This test needs a 1280 × 801 window at 1× scale.")
        path.write_bytes(png)

    def click(self, x, y):
        self.ui("click", x=x, y=y, delivery_mode="foreground")
        time.sleep(0.2)

    def check_save(self, directory, expected):
        self.key("s", "cmd")
        data = self.shell(f"base64 < {shlex.quote(directory + '/Field notes.md')}")
        actual = base64.b64decode(data).decode()
        if actual != expected:
            raise AssertionError(f"Expected {expected!r}, saved {actual!r}")


def selection_pixels(path):
    """Count painted selection pixels on three text rows, excluding the caret."""
    with tempfile.TemporaryDirectory() as folder:
        bmp = Path(folder) / "selection.bmp"
        subprocess.run(["sips", "-s", "format", "bmp", str(path), "--out", str(bmp)],
                       check=True, stdout=subprocess.DEVNULL)
        data = bmp.read_bytes()
    offset, = struct.unpack_from("<I", data, 10)
    width, height = struct.unpack_from("<ii", data, 18)
    depth, = struct.unpack_from("<H", data, 28)
    step = depth // 8

    def pixel(x, y):
        row = height - y - 1 if height > 0 else y
        index = offset + (row * width + x) * step
        return data[index:index + 3]

    # Sample the blank top edge of each selected line.
    return [sum(pixel(x, y) != pixel(740, y) for x in range(300, 580))
            for y in (161, 205, 249)]


def run(driver, binary, theme, captures):
    directory = driver.shell("mktemp -d /private/tmp/rista-selection.XXXXXX")
    print(theme, directory, flush=True)
    settings = json.dumps({"appearance": theme, "view_mode": "live", "sidebar_collapsed": True})
    config = "Library/Application Support/no.ogard.rista"
    driver.shell(f"""set -e
        cd {shlex.quote(directory)}
        mkdir -p tmp "{config}"
        printf %s {shlex.quote(settings)} > "{config}/settings.json"
        printf %s {shlex.quote(NOTE)} > "Field notes.md"
    """)
    def capture(name):
        driver.capture(captures / f"{theme}-{name}.png")

    driver.open(directory, binary)
    try:
        driver.click(530, 19)  # Make the test window key before editing.
        capture("opened")
        driver.click(341, 172)
        driver.key("x")
        capture("caret")
        driver.check_save(directory, NOTE.replace("North wind", "North xwind"))
        driver.key("z", "cmd")
        driver.check_save(directory, NOTE)
        driver.key("return")
        driver.check_save(directory, NOTE.replace("North wind", "North \n\nwind"))
        driver.key("backspace")
        driver.check_save(directory, NOTE)
        driver.key("escape")
        driver.ui("drag", from_x=342, from_y=172, to_x=355, to_y=230,
                  delivery_mode="foreground")
        time.sleep(0.3)
        capture("selection")
        driver.click(311, 135)  # Floating toolbar, Bold.
        formatted = NOTE.replace("wind meets the shore.", "**wind meets the shore.**")
        formatted = formatted.replace("Tide table", "**Tide table**").replace("First l", "**First l**")
        capture("bold")
        driver.check_save(directory, formatted)
        driver.key("z", "cmd")
        capture("undo")
        driver.check_save(directory, NOTE)
        driver.key("z", "cmd", "shift")
        capture("redo")
        driver.check_save(directory, formatted)
        # The restored selection survives switching to Source and back.
        driver.key("2", "cmd")
        driver.key("1", "cmd")
        driver.key("x")
        driver.check_save(directory, NOTE.replace(
            "wind meets the shore.\n\n## Tide table\n\n- First l", "**x**"))
        driver.key("z", "cmd")
        driver.check_save(directory, formatted)
    finally:
        driver.key("q", "cmd")

    for first, restored in (("selection", "undo"), ("bold", "redo")):
        before = selection_pixels(captures / f"{theme}-{first}.png")
        after = selection_pixels(captures / f"{theme}-{restored}.png")
        if min(before) < 20 or any(abs(a - b) > 3 for a, b in zip(before, after)):
            raise AssertionError(f"{theme} {first} vs {restored}: {before} vs {after}")
    driver.open(directory, binary)
    try:
        capture("reopened")
        driver.check_save(directory, formatted)
    finally:
        driver.key("q", "cmd")


if __name__ == "__main__":
    if len(sys.argv) != 3 or not Path(sys.argv[2]).is_absolute():
        raise SystemExit(__doc__)
    driver = Driver(sys.argv[1])
    captures = Path(tempfile.mkdtemp(prefix="rista-selection-"))
    print("Captures", captures, flush=True)
    try:
        for theme in ("dark", "light"):
            run(driver, sys.argv[2], theme, captures)
    finally:
        driver.process.stdin.close()
