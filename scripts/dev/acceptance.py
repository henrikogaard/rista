#!/usr/bin/env python3
"""Checks that need a real Mac, a person or a sync provider.

canvas   a 300-card board under a physical trackpad (#274)
finder   the signed app and Finder in a temporary macOS account (#330)
sync     one shared folder seen from two Macs (#407)

canvas and finder are guided. See docs/physical-checks.md.
sync never asks a question, so it can run over SSH. See
docs/external-file-recovery.md. Needs macOS and Python 3.9, nothing else.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import signal
from statistics import median
import subprocess
import sys
import tempfile
import time
import unicodedata
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
RELEASES = "https://github.com/henrikogaard/rista/releases"
SIGNED = ('anchor apple generic and certificate leaf[subject.OU] = "45AD7E7G5G" '
          'and identifier "no.ogard.rista"')
SUPPORT = "Library/Application Support/no.ogard.rista"
LSREGISTER = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/"
              "LaunchServices.framework/Support/lsregister")


def out(*command, **options):
    return subprocess.check_output([str(c) for c in command], text=True, **options).strip()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha256(path):
    return digest(Path(path).read_bytes())


def save_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def ask(text):
    return input(f"\n{text}\n> ").strip()


def yes(answer):
    return answer.lower() in ("y", "yes", "j", "ja")


def processes(name):
    """This user's processes with that executable name or absolute path."""
    rows = (row.split(None, 1) for row in
            out("ps", "-ww", "-U", os.getuid(), "-o", "pid=,comm=").splitlines())
    return [int(row[0]) for row in rows if len(row) == 2
            and (row[1] if "/" in str(name) else os.path.basename(row[1])) == str(name)]


def host():
    return {"mac": out("sysctl", "-n", "hw.model"),
            "chip": out("sysctl", "-n", "machdep.cpu.brand_string"),
            "macos": f"{out('sw_vers', '-productVersion')} ({out('sw_vers', '-buildVersion')})"}


def verify(app):
    """Require the published signature and notarization, and say which build it is."""
    subprocess.run(["codesign", "--verify", "--deep", "--strict", f"-R={SIGNED}", app], check=True)
    subprocess.run(["spctl", "--assess", "--type", "execute", app], check=True)
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    return {"version": info["CFBundleShortVersionString"],
            "executable_sha256": sha256(app / "Contents/MacOS/rista")}


def published(version=None):
    """A published version, the current one by default, and the checksum of its ZIP."""
    base = f"{RELEASES}/download/v{version}" if version else f"{RELEASES}/latest/download"
    sums = dict(reversed(line.split()) for line in out("curl", "-fsSL", f"{base}/SHA256SUMS").splitlines())
    name, = (name for name in sums if name.endswith(".zip"))
    return name[len("Rista-"):-len(".zip")], sums[name]


def install(version, total, directory):
    """Unpack that release into a folder of our own."""
    name = f"Rista-{version}.zip"
    with tempfile.TemporaryDirectory(prefix="rista-download-") as folder:
        archive = Path(folder) / name
        subprocess.run(["curl", "-fsSL", "-o", archive, f"{RELEASES}/download/v{version}/{name}"], check=True)
        if sha256(archive) != total:
            sys.exit(f"{name} does not match SHA256SUMS")
        subprocess.run(["ditto", "-x", "-k", archive, directory], check=True)
    build = verify(directory / "Rista.app")
    if build["version"] != version:
        sys.exit(f"{name} holds version {build['version']}")
    return build


# --- canvas ---------------------------------------------------------------

BOARD_SHA = "712d208004579f64f94f7f414c886dca80f16af75b5ca48e39011d3dd5fb9a5c"
MIN_FPS = 59
LONG_GAP_MS = 50
# After a rest metalperftrace counts no frame for a little over 2 seconds,
# although the board is drawn. The hand moves this long before a gesture counts.
UNMEASURED = 3


def board():
    nodes = [{"id": f"n{i}", "type": "text", "text": f"Card {i}", "x": (i % 20) * 260,
              "y": (i // 20) * 160, "width": 220, "height": 120} for i in range(300)]
    edges = [{"id": f"e{i}", "fromNode": f"n{i-1}", "toNode": f"n{i}", "label": f"e{i}"}
             for i in range(1, 300)]
    return json.dumps({"nodes": nodes, "edges": edges}).encode()


def moved(before, after):
    """Cards whose position changed, and whether everything else is the same."""
    a, b = json.loads(before), json.loads(after)
    changed = [(x, y) for x, y in zip(a["nodes"], b["nodes"]) if x != y]
    same = len(a["nodes"]) == len(b["nodes"]) and {**a, "nodes": 0} == {**b, "nodes": 0} and all(
        {**x, "x": 0, "y": 0} == {**y, "x": 0, "y": 0} for x, y in changed)
    return {"only_one_card_moved": same and len(changed) == 1, "changed": [y["id"] for _, y in changed]}


def moment(text):
    return datetime.strptime(text, "%Y-%m-%dT%H:%M:%S.%fZ").replace(tzinfo=timezone.utc).timestamp()


def frame_rows(overview):
    """The rows in `metalperftrace overview`, about one per second for each layer."""
    rows = []
    for layer in (layer for process in overview for layer in process["Layers"]):
        sizes = [(moment(c["Start Date"]), [c["Width (pixels)"], c["Height (pixels)"]])
                 for c in layer.get("Configuration Timeline", [])]
        for row in layer["Stats Timeline"]:
            glass, at = row["Frame-On-Glass Interval Stats"], moment(row["Start Date"])
            rows.append({"at": at, "seconds": row["Duration MCT Seconds"], "layer": layer["Layer ID"],
                         "frames": row["Presented Frame Stats"]["Frame Count"], "intervals": glass["Count"],
                         "total_ms": glass["Total (ms)"], "max_ms": glass["Max (ms)"],
                         "pixels": max((size for size in sizes if size[0] <= at + 1), default=(0, None))[1]})
    return sorted(rows, key=lambda row: row["at"])


def summarize(rows, start, end):
    """One gesture without its first and last second, which hold the start and the stop."""
    kept = [row for row in rows if row["at"] >= start + 1 and row["at"] + row["seconds"] <= end - 1]
    drawn = {}
    for row in kept:  # A window has one layer. Keep the one that moved.
        drawn[row["layer"]] = drawn.get(row["layer"], 0) + row["frames"]
    kept = [row for row in kept if row["layer"] == max(drawn, key=drawn.get)]
    full = [row for row in kept if row["seconds"] >= 0.5]
    summary = {"wanted_seconds": round(end - start - 2, 1),
               "recorded_seconds": round(sum(row["seconds"] for row in kept), 1)}
    count = sum(row["intervals"] for row in kept)
    if not full or not count:
        return summary
    rates = [row["frames"] / row["seconds"] for row in full]
    # A second with no frame at all has no interval either, so count it as a gap.
    gaps = [max(row["max_ms"], row["seconds"] * 1000 if not row["frames"] else 0) for row in kept]
    return {**summary, "fps_median": round(median(rates), 1), "fps_lowest": round(min(rates), 1),
            "interval_mean_ms": round(sum(row["total_ms"] for row in kept) / count, 2),
            "interval_max_ms": round(max(gaps), 1), "seconds_with_long_gap": sum(g > LONG_GAP_MS for g in gaps),
            "pixels": kept[0]["pixels"]}


def judge(summary):
    """The agreed rule. One long gap can be a lifted finger. The same gap twice is a stall."""
    if "fps_median" not in summary or summary["recorded_seconds"] < 0.75 * summary["wanted_seconds"]:
        return "too little data"
    problems = []
    if summary["fps_median"] < MIN_FPS:
        problems.append(f"median under {MIN_FPS} FPS")
    if summary["seconds_with_long_gap"] > 1:
        problems.append(f"repeated gaps over {LONG_GAP_MS} ms")
    return ", ".join(problems) or "pass"


def frames(start, end, pid, run):
    """Read the statistics macOS keeps for every Metal layer. Nothing is attached to the app."""
    rows = []
    for _ in range(6):
        time.sleep(10)
        with tempfile.TemporaryDirectory(dir=run) as folder:
            # The archive covers every app that drew something. Keep only our rows.
            listing = out("metalperftrace", "collect", "--start", f"@{int(start)}",
                          "--end", f"@{int(end + 5)}", "--json", folder)
            rows = [row for trace in json.loads(listing)["traces"] for row in frame_rows(json.loads(
                out("metalperftrace", "overview", "--json-include-timeline",
                    "--predicate", f"pid == {pid}", trace)))]
        if rows and rows[-1]["at"] + rows[-1]["seconds"] >= end - 1:
            break
    return rows


def fence(home, run):
    """A sandbox profile. Changing HOME moves Rísta's own files, but macOS keeps
    preferences per account whatever HOME says. Refuse every write to the real home,
    to /Applications and to preferences. Without network access the test copy cannot
    fetch an update. The last rule is meant to keep it from registering itself as an
    app for notes. canvas() unregisters it afterwards all the same."""
    return "\n".join([
        "(version 1)", "(allow default)", "(deny user-preference-write)",
        f'(deny file-write* (subpath "{home}") (subpath "/Applications"))',
        f'(allow file-write* (subpath "{run}"))',
        "(deny network-outbound (remote ip))",
        '(deny mach-lookup (global-name "com.apple.lsd.modifydb"))']) + "\n"


def installed_state(home):
    """Hashes of what a run must leave alone. Compared here, never written down."""
    apps = [folder / "Rista.app/Contents" for folder in (Path("/Applications"), home / "Applications")]
    files = [home / "Library/Preferences/no.ogard.rista.plist", *(home / SUPPORT).rglob("*"),
             *(app / name for app in apps for name in ("Info.plist", "MacOS/rista"))]
    return {str(path): sha256(path) for path in files if path.is_file()}


GESTURES = [
    ("Whole board, pan", "Press Command zero. Then pan in circles with two fingers, and keep them "
                         "moving until I say stop."),
    ("Whole board, pinch", "Press Command zero. Do not move the pointer. Pinch in and out, and keep "
                           "moving until I say stop."),
    ("Readable, pan", "Zoom in until you can read the cards. Then pan in circles, and keep moving "
                      "until I say stop."),
    ("Readable, pinch", "Pinch in and out while the cards stay readable, and keep moving until I say stop."),
]
DRAGS = [
    ("Whole board, drag", "Press ⌘0. Drag one card to an empty place and let go."),
    ("Readable, drag", "Zoom in until you can read the cards. Drag a different card and let go."),
]


def gesture(name, text, seconds, voice):
    """One try at a gesture, led by a voice."""
    ask(f"{name}. {text}\nThe first {UNMEASURED} seconds after Go are not measured. Watch them closely: "
        "only you can see a stop or a jump there.\n"
        "Press Return here, click the board and wait for the voice.")
    subprocess.run(["say", *voice, text])
    time.sleep(3)
    subprocess.run(["say", *voice, "Go"])
    time.sleep(UNMEASURED)
    start = time.time()
    time.sleep(seconds)
    end = time.time()
    subprocess.run(["say", *voice, "Stop"])
    seen = ask(f"Did it stop or jump, also in the first {UNMEASURED} seconds? Write no, or what you saw. "
               "Write again if you paused or slipped.") or "no answer"
    return {"name": name, "start": start, "end": end, "seen": seen}


def canvas(args):
    if args.seconds < 10:
        sys.exit("Use at least 10 seconds for each gesture.")
    if not shutil.which("metalperftrace"):
        sys.exit("This macOS has no metalperftrace. Use a Mac with macOS 27.")
    if processes("rista"):
        sys.exit("Quit Rísta first, then run this again.")
    voices = out("say", "-v", "?")
    voice = next((["-v", name] for name in ("Samantha", "Daniel") if name in voices), [])
    home = Path.home().resolve()
    before = installed_state(home)
    run = Path(tempfile.mkdtemp(prefix="rista-canvas-")).resolve()
    for name in ("app", "home", "tmp", "vault"):
        (run / name).mkdir()
    print(f"Evidence in {run}\nFetching the signed release.")
    displays = json.loads(out("system_profiler", "SPDisplaysDataType", "-json"))["SPDisplaysDataType"]
    record = {
        "started": time.strftime("%Y-%m-%d %H:%M"), "host": host(),
        "displays": [f"{d.get('_spdisplays_resolution')}, {d.get('_spdisplays_pixels')} pixels"
                     for group in displays for d in group.get("spdisplays_ndrvs", [])],
        "power": re.search(r"'(.+?)'", out("pmset", "-g", "batt")).group(1),
        "low_power_mode": bool(re.search(r"lowpowermode\s+1", out("pmset", "-g"))),
        "build": install(*published(args.version), run / "app"), "gestures": [], "drags": {}}
    app = run / "app/Rista.app"
    path = run / "vault/big.canvas"
    path.write_bytes(board())
    record["board_sha256"] = sha256(path)
    if record["board_sha256"] != BOARD_SHA:
        sys.exit("The board is not the one agreed in #274.")
    (run / "app.sb").write_text(fence(home, run))
    env = dict(os.environ, HOME=str(run / "home"), CFFIXED_USER_HOME=str(run / "home"),
               TMPDIR=f"{run}/tmp/")
    process = None

    def launch():
        with (run / "app.log").open("a") as log:
            started = subprocess.Popen(["sandbox-exec", "-f", run / "app.sb", app / "Contents/MacOS/rista",
                                        run / "vault", path], env=env, stdout=log, stderr=log, cwd=run)
        time.sleep(4)
        if started.poll() is not None:
            sys.exit(f"Rísta closed at once. See {run}/app.log")
        return started

    def quit_app():
        while process.poll() is None:
            ask("Quit Rísta with ⌘Q, then press Return here.")
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                print("Rísta is still open.")

    try:
        process = launch()
        record["trackpad"] = ask("The board is open. Turn the sound on and leave the window as it is. "
                                 "If Rísta asks about automatic updates, decline.\n"
                                 "Which trackpad is this, built-in or Magic Trackpad?")
        todo = GESTURES
        while todo:
            first = len(record["gestures"])
            for name, text in todo:
                while True:
                    one = gesture(name, text, args.seconds, voice)
                    record["gestures"].append(one)
                    if one["seen"].lower() != "again":
                        break
            fresh = record["gestures"][first:]
            print("Reading the frame statistics. This takes up to a minute.")
            rows = frames(fresh[0]["start"], fresh[-1]["end"], process.pid, run)
            for one in fresh:
                one.update(summarize(rows, one["start"], one["end"]))
                one["rule"] = "repeated on request" if one["seen"].lower() == "again" else judge(one)
            short = [one["name"] for one in fresh if one["rule"] == "too little data"]
            todo = [g for g in GESTURES if g[0] in short]
            if todo and not yes(ask(f"Too few frames were recorded for {', '.join(short)}. "
                                    "Do them again? (yes or no)")):
                break
        saved = path.read_bytes()
        for name, text in DRAGS:
            ask(f"{name}. {text} Press Return here afterwards.")
            for _ in range(20):
                time.sleep(0.5)
                if path.read_bytes() != saved:
                    time.sleep(1)
                    break
            now = path.read_bytes()
            record["drags"][name] = moved(saved, now)
            saved = now
        quit_app()
        process = launch()
        record["reopened"] = ask("The board is open again. Press ⌘0. Are both cards where you left "
                                 "them? (yes or no)")
        record["unchanged_by_reopening"] = path.read_bytes() == saved
        quit_app()
        record["final_sha256"] = sha256(path)
        record["finished"] = True
    finally:
        if process and process.poll() is None:
            process.terminate()
            process.wait()
        # Drop the test copy, so macOS cannot pick it when someone opens a note.
        subprocess.run([LSREGISTER, "-u", app], capture_output=True)
        for name in ("app", "home", "tmp"):
            shutil.rmtree(run / name, ignore_errors=True)
        record["installed_app_and_settings_unchanged"] = installed_state(home) == before
        save_json(run / "result.json", record)
    (run / "result.md").write_text(canvas_markdown(record), encoding="utf-8")
    print(f"\n{canvas_markdown(record)}\nPaste this into #274. It is also in {run}/result.md")


def canvas_problems(record):
    problems = [f"{one['name']}: {one['rule']}" for one in record["gestures"]
                if one["rule"] not in ("pass", "repeated on request")]
    problems += [f"{one['name']}: the person saw “{one['seen']}”" for one in record["gestures"]
                 if one["seen"].lower() not in ("again", "no", "n", "nei")]
    # A gesture that was measured again counts by its last run.
    for name, _ in GESTURES:
        runs = [one for one in record["gestures"] if one["name"] == name]
        if runs and runs[-1]["rule"] != "too little data":
            problems = [p for p in problems if p != f"{name}: too little data"]
    problems += [f"{name}: changed {drag['changed']}" for name, drag in record["drags"].items()
                 if not drag["only_one_card_moved"]]
    if not yes(record["reopened"]) or not record["unchanged_by_reopening"]:
        problems.append("positions after reopening")
    if not record["installed_app_and_settings_unchanged"]:
        problems.append("the installed app or its settings changed during the run")
    return list(dict.fromkeys(problems))


def canvas_markdown(record):
    mac, build, problems = record["host"], record["build"], canvas_problems(record)
    pixels = next((one["pixels"] for one in record["gestures"] if one.get("pixels")), None)
    lines = [
        f"## Physical trackpad check, Rísta {build['version']}", "",
        f"**Result:** {'pass' if not problems else 'look at ' + '; '.join(problems)}", "",
        f"{record['started']}. {mac['mac']}, {mac['chip']}, macOS {mac['macos']}. "
        f"Display {'; '.join(record['displays'])}. Trackpad: {record['trackpad']}. {record['power']}"
        f"{', Low Power Mode' if record['low_power_mode'] else ''}.",
        f"Signed release, executable SHA-256 `{build['executable_sha256']}`. Board of 300 cards and "
        f"299 edges, SHA-256 `{record['board_sha256']}`."
        + (f" Window content {pixels[0]} × {pixels[1]} pixels." if pixels else ""), "",
        "| Gesture | FPS median / lowest second | Interval mean / longest | Seconds with a gap over "
        f"{LONG_GAP_MS} ms | Seen | Rule |", "| --- | --- | --- | --- | --- | --- |"]
    for one in record["gestures"]:
        numbers = (f"{one['fps_median']} / {one['fps_lowest']} | {one['interval_mean_ms']} / "
                   f"{one['interval_max_ms']} ms | {one['seconds_with_long_gap']} of "
                   f"{one['recorded_seconds']:.0f}" if "fps_median" in one else "– | – | –")
        lines.append(f"| {one['name']} | {numbers} | {one['seen']} | {one['rule']} |")
    lines.append("")
    for name, drag in record["drags"].items():
        lines.append(f"- {name}: " + (f"saved, only {drag['changed'][0]} moved" if drag["only_one_card_moved"]
                                      else f"changed {drag['changed']}"))
    lines += [
        f"- Reopened with both cards in place: {record['reopened']}. "
        f"Reopening left the file unchanged: {'yes' if record['unchanged_by_reopening'] else 'no'}",
        f"- Installed app and settings unchanged: "
        f"{'yes' if record['installed_app_and_settings_unchanged'] else 'no'}", "",
        f"The rule is a median of at least {MIN_FPS} FPS in every gesture and at most one second with a "
        f"gap over {LONG_GAP_MS} ms. The numbers come from `metalperftrace`, which macOS records for every "
        "Metal layer, one row per second. No profiler was attached. The first "
        f"{UNMEASURED} seconds of each gesture are not measured, because the tool counts no frames right after "
        "a rest. The first and the last second after that are left out as well. A stall there shows only "
        "under Seen, so these seconds must be watched. A row cannot tell a stall from a "
        "lifted finger, and it gives the longest gap of a second, not how many there were. Whole board "
        "is ⌘0. Readable means the card text was visible, which starts at zoom 0.35. "
        "The app shows no exact zoom."]
    return "\n".join(lines) + "\n"


# --- finder ---------------------------------------------------------------

HANDLER = r"""import AppKit
import UniformTypeIdentifiers
let ws = NSWorkspace.shared
func report() {
    var r: [String: Any] = ["copies": ws.urlsForApplications(withBundleIdentifier: "no.ogard.rista").map(\.path)]
    for ext in ["md", "markdown"] {
        let type = UTType(filenameExtension: ext)!
        r[ext] = [type.identifier, ws.urlForApplication(toOpen: type)?.path ?? "none"]
    }
    r["rista"] = ws.urlForApplication(toOpen: URL(string: "rista://open")!)?.path ?? "none"
    print(String(data: try! JSONSerialization.data(withJSONObject: r, options: [.sortedKeys]), encoding: .utf8)!)
}
if CommandLine.arguments.count > 1 {
    // One type covers both extensions. macOS may ask the user before it answers.
    let app = URL(fileURLWithPath: CommandLine.arguments[1])
    ws.setDefaultApplication(at: app, toOpen: UTType(filenameExtension: "md")!) { error in
        if let error { fputs("\(error)\n", stderr) }
        report()
        exit(0)
    }
    dispatchMain()
} else { report() }
"""


def open_tabs(settings):
    """Every note in the saved session, over all windows."""
    return {tab for session in [settings, *settings.get("window_sessions", [])]
            for tab in session.get("open_tabs", [])}


def finder(args):
    home = Path.home()
    settings = home / SUPPORT / "settings.json"
    run = Path(tempfile.mkdtemp(prefix="rista-finder-")).resolve()
    desk = home / "Rista check"
    tool = Path("/usr/local/bin/rista")
    results = []

    def handlers(*change):
        source = run / "handler.swift"
        source.write_text(HANDLER, encoding="utf-8")
        return json.loads(out("xcrun", "swift", source, *change))

    def pid():
        return next(iter(processes("rista")), None)

    def opened(path):
        for _ in range(20):
            try:
                if str(path) in open_tabs(json.loads(settings.read_text(encoding="utf-8"))):
                    return True
            except (FileNotFoundError, ValueError):
                pass
            time.sleep(1)
        return False

    def note(name, good, detail=""):
        results.append((name, bool(good), detail))
        print("pass " if good else "LOOK ", name, detail)

    if tool.parent.is_dir() and not os.access(tool.parent, os.R_OK | os.X_OK):
        sys.exit(f"Only an administrator can read {tool.parent} on this Mac, so the command-line tool "
                 "would not run in this account. Choose another Mac.")
    before = handlers()
    used = [p for p in (settings.parent, desk, tool) if os.path.lexists(p)] + before["copies"]
    if used:
        sys.exit(f"Use a fresh account on a Mac without Rísta. Found {', '.join(map(str, used))}")
    desk.mkdir()
    notes = {name: desk / name for name in ("Cold.md", "Cold.markdown", "Warm.md", "Warm.markdown")}
    for name, path in notes.items():
        path.write_text(f"# {name}\n", encoding="utf-8")
    version, _ = published(args.version)
    said = ask(f"In Safari, download {RELEASES}/download/v{version}/Rista-{version}.dmg. Open it, drag "
               "Rísta to Applications and open it from there in Finder.\nWhat did macOS ask? Write normal if "
               "it only asked once whether to open an app from the internet. Otherwise write the text.")
    copies = [copy for copy in handlers()["copies"] if not copy.startswith("/Volumes/")]
    note("One installed copy", len(copies) == 1, ", ".join(copies))
    if not copies:
        sys.exit("Rísta is not in Applications.")
    app = Path(copies[0])
    build = verify(app)
    note("Signed and notarized build", build["version"] == version, build["version"])
    quarantine = subprocess.run(["xattr", "-p", "com.apple.quarantine", app], capture_output=True)
    note("First launch of a downloaded app",
         said.lower() == "normal" and quarantine.returncode == 0 and pid(), said)
    installed = handlers()
    after = handlers(app)
    if any(after[kind][1] != str(app) for kind in ("md", "markdown")):
        ask("In Finder, select Cold.md in Rista check, press ⌘I, choose Rísta under Open with and click "
            "Change All. Press Return here afterwards.")
        after = handlers()
    note("Default app for .md and .markdown", all(after[kind][1] == str(app) for kind in ("md", "markdown")),
         f"{before['md'][1]} before Rísta, {installed['md'][1]} after installing, then set by this script")
    subprocess.run(["open", desk], check=True)
    for name in ("Cold.md", "Cold.markdown"):
        ask("Quit Rísta with ⌘Q, then press Return here.")
        note(f"Rísta is closed before {name}", pid() is None)
        ask(f"In Finder, double-click {name} in Rista check. Press Return here when it is open.")
        note(f"Cold open of {name}", pid() and opened(notes[name]))
    running = pid()
    ask("Close every Rísta window with the red button, then press Return here.")
    note("Still running with no window", running and pid() == running)
    note("The Dock brings a window back", yes(ask(
        "Click Rísta in the Dock. Did a window open? (yes or no)")) and pid() == running)
    for name in ("Warm.md", "Warm.markdown"):
        ask(f"In Finder, double-click {name}. Press Return here when it is open.")
        note(f"Open {name} while running", running and pid() == running and opened(notes[name]))
    vault = run / "vault"
    vault.mkdir()
    target = vault / "Link.md"
    target.write_text("start\n")
    link = f"vault={quote(str(vault))}&file=Link.md"
    note("Handler for rista://", after["rista"] == str(app), after["rista"])
    subprocess.run(["open", f"rista://open?{link}"], check=True)
    note("rista://open", opened(target))
    for word, expected in (("Cancel", b"start\n"), ("the button that adds the text", b"start\nadded")):
        subprocess.run(["open", f"rista://append?{link}&text=added"], check=True)
        ask(f"Rísta asks about adding text. Choose {word}, then press Return here.")
        time.sleep(2)
        note(f"rista://append, {word}", target.read_bytes() == expected)
    ask("Choose Rísta > Install Command-Line Tool. An administrator approves it. Press Return here.")
    note("Command-line tool", tool.is_symlink() and tool.resolve() == (app / "Contents/MacOS/rista").resolve()
         and out(tool, "--version") == version)
    mac = host()
    kind = "administrator" if "admin" in out("id", "-Gn").split() else "standard"
    text = [f"## Finder check in a temporary account, Rísta {version}", "",
            f"**Result:** {'pass' if all(good for _, good, _ in results) else 'look at the marked rows'}", "",
            f"{time.strftime('%Y-%m-%d %H:%M')}. {mac['mac']}, {mac['chip']}, macOS {mac['macos']}. Fresh "
            f"{kind} account. Executable SHA-256 `{build['executable_sha256']}`.", "",
            "| Check | Result | Detail |", "| --- | --- | --- |",
            *(f"| {name} | {'pass' if good else 'LOOK'} | {detail.replace(str(home), '~')} |"
              for name, good, detail in results)]
    result = Path("/Users/Shared") / f"rista-finder-{version}.md"
    result.write_text("\n".join(text) + "\n", encoding="utf-8")
    print("\n".join(text), f"\n\nPaste this into #330. It is also in {result}, which outlives the account.")
    print(f"An administrator removes {app} and {tool} before deleting the account. Neither existed before.")


# --- sync -----------------------------------------------------------------

DATALESS = 0x40000000  # SF_DATALESS. Reading such a file downloads it.
NAME = re.compile(r"rista-recovery-[a-z0-9-]+")
MARKER = ".rista-recovery-run"
EDIT = re.compile(r"\b[A-Z]{4,}-[AB](?:-\d+)?\b")  # EDIT-A, REPEAT-B-10
FIXTURE = ROOT / "docs/fixtures/External recovery"
NOTE = "Logbook/Report.md"
PRIVATE = (".rista/", "local-recovery/")
UNFINISHED = re.compile(r"\.(rista-cli-|.+\.rista-compose-).*\.tmp")


def dataless(path):
    return bool(os.lstat(path).st_flags & DATALESS)


def scan(root, drafts=None):
    """Hash every file and find the edit marks, without opening a placeholder."""
    files, marks = {}, {}

    def visit(folder, base, prefix):
        for entry in sorted(os.scandir(folder), key=lambda one: one.name):
            name = prefix + unicodedata.normalize("NFC", os.path.relpath(entry.path, base))
            legacy = re.fullmatch(r"\.(.+)\.icloud", entry.name)
            if legacy:
                files[name[:len(name) - len(entry.name)] + legacy[1]] = "pending"
            elif dataless(entry.path):
                files[name] = "pending"
            elif entry.is_dir(follow_symlinks=False):
                visit(entry.path, base, prefix)
            elif entry.is_file(follow_symlinks=False):
                data = Path(entry.path).read_bytes()
                files[name] = digest(data)
                for mark in set(EDIT.findall(data.decode("utf-8", "replace"))):
                    marks.setdefault(mark, []).append(name)

    visit(root, root, "")
    if drafts and drafts.is_dir():
        visit(drafts, drafts, "local-recovery/")
    return files, marks


def unfinished(files):
    """What Rísta left beside a note when a save was cut off. The guide keeps such files on one Mac."""
    return sorted(name for name in files if not name.startswith(PRIVATE) and UNFINISHED.fullmatch(Path(name).name))


def shared(files):
    # Finder writes .DS_Store on the Mac where someone looks at the folder.
    return {name: value for name, value in files.items() if not name.startswith(PRIVATE)
            and Path(name).name != ".DS_Store" and not UNFINISHED.fullmatch(Path(name).name)}


def visible(places):
    """The files a person can open. Not history, a draft, or a hidden file such as the unfinished copy
    of a save or a provider."""
    return sorted({place for place in places if not place.startswith(PRIVATE) and "/." not in f"/{place}"})


def folder_digest(files):
    return digest(json.dumps(sorted(shared(files).items())).encode())[:12]


def found(snapshot, key):
    """The files a command listed, or None when it failed or never ran."""
    return snapshot[key] if isinstance(snapshot.get(key), list) else None


def compare(a, b, start=None, expect=(), apart=False):
    """Check two snapshots taken on two Macs. Returns the differing files and the checks."""
    left, right = shared(a["files"]), shared(b["files"])
    names = sorted(left.keys() | right.keys())
    rows = [(n, left.get(n, "absent"), right.get(n, "absent")) for n in names if left.get(n) != right.get(n)]
    marks = sorted({*expect, *a["written"], *b["written"]})
    checks = []
    if apart:
        # Proof that both edits were made before either had travelled.
        for one, other in ((a, b), (b, a)):
            own, others = ([m for m in side["written"] if not expect or m in expect] for side in (one, other))
            checks.append((f"{one['client']} has only its own edits", bool(own)
                           and all(visible(one["marks"].get(m, [])) for m in own)
                           and not any(m in one["marks"] for m in others),
                           ", ".join(m if visible(places) else f"{m} only in {', '.join(places)}"
                                     for m, places in sorted(one["marks"].items())) or "none"))
        return rows, checks
    checks.append(("Both Macs hold the same files", not rows, f"{len(rows)} differ"))
    pending = sorted(n for n in names if "pending" in (left.get(n), right.get(n)))
    checks.append(("Everything is downloaded", not pending, ", ".join(pending)))
    left_over = [f"{one['client']}: {name}" for one in (a, b) for name in unfinished(one["files"])]
    if left_over:
        checks.append(("Left by a cut-off save, for information", True, ", ".join(left_over)))
    for mark in marks:
        places = [(one["client"], place) for one in (a, b) for place in one["marks"].get(mark, [])]
        in_folder = visible(place for _, place in places)
        # Text that is only in history, a draft or a hidden file is not lost, but nobody has it back yet.
        elsewhere = ", ".join(sorted({f"{client}: {place}" for client, place in places}))
        checks.append((f"{mark} is in the folder", bool(in_folder), ", ".join(in_folder)
                       or (f"only elsewhere, {elsewhere}" if elsewhere else "LOST")))
    if start:
        known = shared(start["files"])
        for name, value in known.items():
            if not name.endswith((".md", ".markdown")) and name != MARKER:
                ok = value in left.values() and value in right.values()
                checks.append((f"{name} kept its bytes", ok, value[:12]))
        checks.append(("Links still lead to the route", bool(found(a, "backlinks") and found(b, "backlinks"))
                       or start.get("backlinks") == [], "use Update links in Rísta after a move"))
        added = [n for n in names if n not in known]
        checks.append(("New or renamed files, for information", True, ", ".join(added) or "none"))
    for key in ("backlinks", "search"):
        # The sample always holds the searched word. A move can leave the route without backlinks.
        ok = found(a, key) is not None and a[key] == b.get(key) and (key == "backlinks" or bool(a[key]))
        checks.append((f"Same {key} on both", ok,
                       json.dumps(a.get(key)) if a.get(key) == b.get(key)
                       else f"{a.get(key)} and {b.get(key)}"))
    return rows, checks


def compare_markdown(a, b, rows, checks):
    def who(one):
        return (f"- {one['client']}: {one['host']['mac']}, macOS {one['host']['macos']}, Rísta "
                f"{one['build']['version']}, {one['provider']}, `{one['folder']}`, {one['at']}, "
                f"digest `{one['digest']}`, {'online' if one['online'] else 'offline'}")

    lines = [f"### {a['run']}, {a['label']}", "",
             f"**Result:** {'pass' if all(ok for _, ok, _ in checks) else 'look at the marked rows'}", "",
             who(a), who(b), "", "| Check | Result | Detail |", "| --- | --- | --- |",
             *(f"| {name} | {'pass' if ok else 'LOOK'} | {detail} |" for name, ok, detail in checks)]
    if rows:
        lines += ["", f"| File | {a['client']} | {b['client']} |", "| --- | --- | --- |",
                  *(f"| {name} | {x[:12]} | {y[:12]} |" for name, x, y in rows)]
    return "\n".join(lines) + "\n"


def saved_state(before, now, drafts, text):
    """What an interrupted save left. The note must hold the old or the new text, whole."""
    kept = [name for name, data in drafts.items() if text in data]
    whole = now == before or now == before + text
    state = ("new text in the note" if now == before + text else
             "old text in the note, new text in a local draft" if whole and kept else
             "old text in the note, new text lost" if whole else "the note is damaged")
    return {"ok": whole and (now != before or bool(kept)), "state": state, "drafts": kept}


def kill_during_save(pid, folder, start, timeout):
    """Stop a process the moment it stages a draft. Rísta deletes that draft when the save is done."""
    def staged():
        return {path for path in folder.glob("*/*") if re.fullmatch(r"\d+-\d+\.\w+", path.name)}

    before = staged()
    start()
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if staged() - before:
            os.kill(pid, signal.SIGKILL)
            return True
    return False


def provider_name(text):
    """A provider this script knows, or another one with the name the record shall have."""
    if not re.fullmatch(r"\w[\w .-]*", text):
        raise argparse.ArgumentTypeError("use a name such as Syncthing")
    return text.lower() if text.lower() in ("icloud", "dropbox", "local") else text


def provider_root(provider):
    if provider not in ("icloud", "dropbox"):
        sys.exit(f"Name the folder for {provider} with --root. Only icloud and dropbox are found without it.")
    home = Path.home()
    folders = ([home / "Library/Mobile Documents/com~apple~CloudDocs"] if provider == "icloud" else
               [*sorted(home.glob("Library/CloudStorage/Dropbox*")), home / "Dropbox"])
    found = {folder.resolve(): folder for folder in reversed(folders) if folder.is_dir()}
    if len(found) != 1:
        sys.exit(f"Found {len(found)} folders for {provider}. Sign in on this Mac, or pass --root.")
    return next(iter(found))


def online():
    return subprocess.run(["route", "-n", "get", "default"], capture_output=True).returncode == 0


def until(condition, timeout, pause=1.0):
    """Seconds until the condition held, or None."""
    begun = time.monotonic()
    while True:
        try:
            if condition():
                return round(time.monotonic() - begun, 1)
        except FileNotFoundError:  # The provider moved a file while we looked.
            pass
        if time.monotonic() - begun > timeout:
            return None
        time.sleep(pause)


class Run:
    """One disposable shared folder, and this Mac's own files for it."""

    def __init__(self, name, fresh=False):
        if not NAME.fullmatch(name):
            sys.exit("Call the run rista-recovery-…, with small letters, digits and hyphens.")
        self.name = name
        self.local = Path.home() / "rista-recovery-local" / name
        self.home = self.local / "home"
        self.drafts = self.home / SUPPORT / "recovery"
        self.data = {}
        if fresh:
            return
        try:
            self.data = json.loads((self.local / "run.json").read_text(encoding="utf-8"))
        except FileNotFoundError:
            sys.exit(f"Run prepare for {name} on this Mac first.")
        self.vault = Path(self.data["vault"])
        self.app = Path(self.data["app"])
        self.binary = self.app / "Contents/MacOS/rista"

    def owned(self):
        """Only ever change a folder that prepare made for this run."""
        marker = self.vault / MARKER
        return (self.vault.name == self.name and not self.vault.is_symlink()
                and marker.is_file() and marker.read_text().strip() == self.name)

    def path(self, relative):
        relative, root = Path(relative), self.vault.resolve()
        path = root / relative
        if not self.owned():
            sys.exit(f"{self.vault} was not made by this script.")
        if relative.is_absolute() or ".." in relative.parts or path.is_symlink() \
                or root not in [path.parent.resolve(), *path.parent.resolve().parents]:
            sys.exit(f"{relative} is outside the test folder.")
        return path

    def pid(self):
        return self.data.get("pid") if self.data.get("pid") in processes(self.binary) else None

    def env(self, home=None):
        home = str(home or self.home)
        return dict(os.environ, HOME=home, CFFIXED_USER_HOME=home)

    def cli(self, *command, home=None):
        (home or self.home).mkdir(parents=True, exist_ok=True)
        result = subprocess.run([str(c) for c in (self.binary, "--json", *command)], env=self.env(home),
                                capture_output=True, text=True)
        if result.returncode:
            try:
                message = json.loads(result.stderr)["error"]["message"]
            except ValueError:
                message = result.stderr.strip() or f"exit {result.returncode}"
            return {"ok": False, "message": message}
        return {"ok": True, "results": json.loads(result.stdout)["results"]}

    def store(self, **data):
        self.data.update(data)
        save_json(self.local / "run.json", self.data)

    def written(self, *marks):
        self.store(written=[*self.data["written"], *marks])


def own_mark(run, text):
    if not EDIT.fullmatch(text) or not re.search(rf"-{run.data['client']}(-|$)", text):
        sys.exit(f"Use a mark such as EDIT-{run.data['client']}, so the snapshots can follow it.")
    return text


def sync_check(args):
    root = args.root or provider_root(args.provider)
    try:
        os.listdir(root)
        problem = None
    except OSError as error:  # Without Full Disk Access for SSH, macOS answers "Operation not permitted".
        problem = error.strerror
    result = {"host": host(), "provider": args.provider,
              "root": str(root).replace(str(Path.home()), "~"), "problem": problem,
              "desktop_session": Path("/dev/console").owner() == Path.home().owner(),
              "brctl": bool(shutil.which("brctl")), "dropbox_running": bool(processes("Dropbox")),
              "rista_running": processes("rista"), "online": online(),
              "free_gib": shutil.disk_usage(Path.home()).free >> 30,
              "rista_preferences": (Path.home() / "Library/Preferences/no.ogard.rista.plist").is_file()}
    if result["rista_preferences"]:
        result["message"] = ("This account already has Rísta's preferences. macOS keeps them per account, so the "
                             "test copy uses them and can change them, although its profile is separate.")
    return {"ok": not problem and result["desktop_session"], **result}


def prepare(run, args):
    if run.local.exists():
        sys.exit(f"{run.local} exists. Choose a fresh name.")
    if not FIXTURE.is_dir():
        sys.exit("Run this from a Rísta checkout. The sample vault is under docs/fixtures.")
    root = args.root.resolve() if args.root else provider_root(args.provider)
    vault = root / run.name
    # All runs on this Mac share one verified copy of the app, apart from /Applications.
    version, total = published(args.version)
    app = run.local.parent / f"app-{version}/Rista.app"
    if not app.is_dir():
        app.parent.mkdir(parents=True, exist_ok=True)
        install(version, total, app.parent)
    if args.client == "A":
        if os.path.lexists(vault):
            sys.exit(f"{vault} exists. Choose a fresh name.")
        shutil.copytree(FIXTURE, vault, ignore=shutil.ignore_patterns(".DS_Store"))
        (vault / MARKER).write_text(run.name + "\n")
    expected = {**shared(scan(FIXTURE)[0]), MARKER: digest(f"{run.name}\n".encode())}

    def arrived():
        if not vault.is_dir():
            return False
        if dataless(vault):
            fetch(args.provider, vault)
            return False
        files = shared(scan(vault)[0])
        for name in (name for name, value in files.items() if value == "pending"):
            fetch(args.provider, vault / name)
        return files == expected

    waited = until(arrived, args.timeout)
    if waited is None:
        sys.exit(f"The sample did not arrive in {args.timeout} seconds.")
    (run.local / "evidence").mkdir(parents=True)
    (run.local / "tmp").mkdir()
    run.home.mkdir()
    run.store(run=run.name, client=args.client, provider=args.provider, vault=str(vault), app=str(app),
              build=verify(app), host=host(), written=[], pid=None)
    return {"ok": True, "vault": str(vault), "seconds": waited, "build": run.data["build"],
            "digest": folder_digest(scan(vault)[0])}


def fetch(provider, path):
    """Ask for a placeholder's content. Reading one makes other providers fetch it."""
    command = ["brctl", "download"] if provider == "icloud" else ["ls" if path.is_dir() else "cat"]
    try:
        subprocess.run([*command, path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    except subprocess.TimeoutExpired:
        pass


def exclude(run, args):
    if run.data["provider"] != "dropbox":
        sys.exit("This step only knows Dropbox. Leave .rista/ out in the provider's own settings if it has "
                 "any, or record that .rista/ is shared here.")
    state = run.path(".rista")
    state.mkdir(exist_ok=True)
    name = "com.apple.fileprovider.ignore#P" if "CloudStorage" in run.vault.parts else "com.dropbox.ignored"
    subprocess.run(["xattr", "-w", name, "1", state], check=True)
    return {"ok": True, "excluded": ".rista", "attribute": name}


def open_app(run, args):
    note = run.path(args.file)
    if run.pid():
        sys.exit(f"Rísta already runs for this folder, PID {run.pid()}.")
    before = set(processes(run.binary))
    # `open` makes macOS name Rísta, not SSH, when it asks about folder access.
    subprocess.run(["open", "-n", "--env", f"HOME={run.home}", "--env", f"CFFIXED_USER_HOME={run.home}",
                    "--env", f"TMPDIR={run.local}/tmp/", "-a", run.app, "--args", run.vault, note], check=True)
    if until(lambda: set(processes(run.binary)) - before, 30) is None:
        sys.exit("Rísta did not start. Is this user logged in at the screen?")
    run.store(pid=max(set(processes(run.binary)) - before))
    return {"ok": True, "pid": run.data["pid"]}


def snap(run, args):
    if not run.owned():
        sys.exit(f"{run.vault} was not made by this script.")
    files, marks = scan(run.vault, run.drafts)
    record = {**{key: run.data[key] for key in ("run", "client", "provider", "build", "host", "written")},
              "label": args.label, "at": time.strftime("%Y-%m-%d %H:%M:%S"), "online": online(),
              "folder": str(run.vault).replace(str(Path.home()), "~"),
              "digest": folder_digest(files), "files": files, "marks": marks}
    pending = [name for name, value in files.items() if value == "pending"]
    if not pending:
        root = run.vault.resolve()
        route = "Voyage.md" if "Voyage.md" in files else "Logbook/Route.md"
        for key, command in (("backlinks", ("backlinks", route, "--vault", root)),
                             ("search", ("search", root, "signal"))):
            answer = run.cli(*command)
            record[key] = sorted(str(Path(p).relative_to(root)) for p in answer["results"]) \
                if answer["ok"] else {"error": answer["message"]}
    path = run.local / "evidence" / f"{args.label}-{record['client']}.json"
    if path.exists():
        sys.exit(f"{path.name} exists. Use a new label.")
    save_json(path, record)
    return {"ok": True, "file": str(path), "digest": record["digest"], "pending": pending,
            "online": record["online"], "marks": marks}


def open_note(run, file):
    """Rísta writes a note that is not open straight to the file. Then no editor and no draft take part."""
    pid = run.pid()
    if not pid:
        sys.exit("Rísta is not running for this folder. Use open first.")
    try:
        subprocess.run([run.binary, "open", run.vault, file], env=run.env(), capture_output=True, text=True,
                       timeout=30, check=True)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        sys.exit(f"{file} has to be open in Rísta for this step, and it did not open. Open it in the window "
                 f"and try again. {error.stderr or ''}".strip())
    return pid


def edit(run, args):
    note, text = run.path(args.file), f"\n{own_mark(run, args.text)}\n"
    if dataless(note):
        sys.exit("The note is not downloaded.")
    if args.how == "app":
        # The CLI hands the text to the running editor, which saves it.
        open_note(run, args.file)
        answer = run.cli("append", run.vault, args.file, text)
        if not answer["ok"]:
            return answer
    elif args.how == "append":
        with note.open("ab") as stream:
            stream.write(text.encode())
    else:
        fresh = note.with_name(f".{note.name}.outside")
        fresh.write_bytes(note.read_bytes() + text.encode())
        os.replace(fresh, note)
    run.written(args.text)
    return {"ok": True, "how": args.how, "online": online(), "sha256": sha256(note)[:12]}


def repeat(run, args):
    note, marks = run.path(args.file), [f"{own_mark(run, args.text)}-{i}" for i in range(1, args.count + 1)]
    if dataless(note):
        sys.exit("The note is not downloaded.")
    for mark in marks:
        # A profile of its own makes this an outside writer, also beside an open editor.
        answer = run.cli("append", run.vault, args.file, f"\n{mark}\n", home=run.local / "outside")
        if not answer["ok"]:
            return {**answer, "at": mark}
        run.written(mark)
        time.sleep(args.every)
    return {"ok": True, "appended": len(marks), "sha256": sha256(note)[:12]}


def move(run, args):
    source, target = run.path(args.source), run.path(args.target)
    if os.path.lexists(target):
        sys.exit(f"{args.target} exists.")
    target.parent.mkdir(parents=True, exist_ok=True)
    os.rename(source, target)
    return {"ok": True, "from": args.source, "to": args.target}


def wait(run, args):
    def held():
        files, marks = scan(run.vault)
        return ((not args.mark or visible(marks.get(args.mark, [])))
                and (not args.digest or folder_digest(files) == args.digest)
                and (not args.file or files.get(args.file, "pending") != "pending")
                and (not args.gone or args.gone not in files))

    if not (args.mark or args.digest or args.file or args.gone):
        sys.exit("Say what to wait for: --mark, --digest, --file or --gone.")
    waited = until(held, args.timeout)
    files, marks = scan(run.vault)
    places = marks.get(args.mark, [])
    return {"ok": waited is not None, "seconds": waited, "digest": folder_digest(files),
            **({"elsewhere": places} if places and not visible(places) else {})}


def evict(run, args):
    path = run.path(args.file)
    if run.data["provider"] != "icloud":
        sys.exit("In Finder, choose the provider's own command for an online-only file. Then use snap.")
    answer = subprocess.run(["brctl", "evict", path], capture_output=True, text=True)
    waited = until(lambda: dataless(path), args.timeout)
    if waited is None:
        return {"ok": False, "message": (answer.stdout + answer.stderr).strip()
                or "Still on this Mac. Use Remove Download in Finder."}
    refused = run.cli("append", run.vault, args.file, "\nEVICTED\n", home=run.local / "outside")
    return {"ok": not refused["ok"] and dataless(path), "seconds": waited,
            "append_refused": not refused["ok"], "message": refused.get("message"),
            "still_a_placeholder": dataless(path)}


def download(run, args):
    path = run.path(args.file)
    fetch(run.data["provider"], path)
    waited = until(lambda: not dataless(path), args.timeout)
    return {"ok": waited is not None, "seconds": waited,
            "sha256": sha256(path)[:12] if waited is not None else None}


def interrupt(run, args):
    note, text = run.path(args.file), f"\n{own_mark(run, args.text)}\n"
    pid = open_note(run, args.file)
    before = note.read_bytes()
    stopped = kill_during_save(pid, run.drafts, lambda: subprocess.Popen(
        [run.binary, "append", run.vault, args.file, text], env=run.env(),
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL), args.timeout)
    run.written(args.text)
    if not stopped:
        return {"ok": False, "message": "The save finished before it could be stopped. Try a new mark."}
    time.sleep(1)
    run.store(pid=None)
    drafts = {path.name: path.read_bytes() for path in run.drafts.glob("*/*") if path.is_file()}
    left = [p.name for p in note.parent.iterdir() if p.name.startswith(".") and p.name.endswith(".tmp")]
    return {**saved_state(before, note.read_bytes(), drafts, text.encode()), "temporary_files": left}


def pause(run, args):
    if run.data["provider"] != "dropbox":
        sys.exit("This step only knows Dropbox. iCloud Drive cannot be paused, so turn the network off on "
                 "this Mac. Stop another provider's app yourself.")
    if args.step == "resume":
        subprocess.run(["open", "-g", "-a", "Dropbox"], check=True)
        running = until(lambda: processes("Dropbox"), 30) is not None
        run.store(paused=not running)
        return {"ok": running, "syncing": running}
    run.store(paused=True)
    for pid in processes("Dropbox"):
        os.kill(pid, signal.SIGTERM)
    time.sleep(5)
    return {"ok": not processes("Dropbox"), "syncing": bool(processes("Dropbox"))}


def clean(run, args):
    if run.pid():
        sys.exit("Quit Rísta first.")
    if not list((run.local / "evidence").glob("*.json")):
        sys.exit("There is no snapshot of this run. Nothing was removed.")
    if run.data.get("paused"):
        sys.exit("Dropbox is still stopped for all folders on this Mac. Use resume first.")
    mine = run.owned()
    if mine:
        shutil.rmtree(run.vault, ignore_errors=True)  # The provider can be removing it at the same time.
    for name in ("home", "outside", "tmp"):
        shutil.rmtree(run.local / name, ignore_errors=True)
    # Other runs may still use the copy. macOS must not pick it when someone opens a note.
    subprocess.run([LSREGISTER, "-u", run.data["app"]], capture_output=True)
    if not os.path.lexists(run.vault):
        return {"ok": True, "removed": str(run.vault), "kept": str(run.local)}
    # After clean on the other Mac the provider has removed the marker, and nothing says whose folder this is.
    left = sorted(os.listdir(run.vault)) if run.vault.is_dir() else []
    why = "could not be removed whole" if mine else "does not hold this run's marker, so it was not touched"
    return {"ok": False, "kept": str(run.local), "left": left,
            "message": f"The test profile on this Mac is gone. The shared folder {why}. In it: "
                       f"{', '.join(left) or 'nothing'}. Look at it and remove it yourself."}


def brief(result):
    """What a step found, without the paths and lists that the snapshots hold."""
    words = ["ok" if result["ok"] else "LOOK"]
    for key in ("seconds", "digest", "sha256", "state", "message", "still_a_placeholder", "pending",
                "elsewhere"):
        if result.get(key) not in (None, [], ""):
            value = result[key]
            words.append(f"{key.replace('_', ' ')} {', '.join(value) if isinstance(value, list) else value}")
    if "online" in result:
        words.append("online" if result["online"] else "offline")
    return ", ".join(words)


def sync(args):
    if args.step == "check":
        result = sync_check(args)
    elif args.step == "compare":
        a, b = (json.loads(path.read_text(encoding="utf-8")) for path in (args.a, args.b))
        start = json.loads(args.start.read_text(encoding="utf-8")) if args.start else None
        rows, checks = compare(a, b, start, args.expect, args.apart)
        print(compare_markdown(a, b, rows, checks))
        sys.exit(not all(ok for _, ok, _ in checks))
    elif args.step == "report":
        steps = sorted((json.loads(line) for path in args.logs
                        for line in path.read_text(encoding="utf-8").splitlines()), key=lambda s: s["at"])
        print("| Time | Mac | Step | Result |\n| --- | --- | --- | --- |")
        for one in steps:
            print(f"| {one['at']} | {one['client']} | {one['step']} | {brief(one['result'])} |")
        return
    else:
        run = Run(args.name, fresh=args.step == "prepare")
        if getattr(args, "at", None):
            print(json.dumps(later(run, args.at)))
            return
        result = args.call(run, args)
        words = [args.step, *(str(getattr(args, key)) for key in
                              ("label", "how", "text", "source", "target", "file", "mark", "gone")
                              if getattr(args, key, None))]
        with (run.local / "steps.jsonl").open("a", encoding="utf-8") as log:
            log.write(json.dumps({"at": time.strftime("%Y-%m-%d %H:%M:%S"), "client": run.data["client"],
                                  "step": " ".join(words), "result": result}, ensure_ascii=False) + "\n")
    print(json.dumps(result, ensure_ascii=False))
    sys.exit(not result["ok"])


def later(run, at):
    """Run the same step at a set time, also when the connection that asked for it is gone."""
    delay = at - time.time()
    if delay < 0:
        sys.exit("That time has passed.")
    index = next(i for i, word in enumerate(sys.argv) if word.startswith("--at"))
    rest = sys.argv[1:index] + sys.argv[index + (1 if "=" in sys.argv[index] else 2):]
    command = [sys.executable, str(Path(__file__).resolve()), *rest]
    with (run.local / "later.log").open("a") as log:
        subprocess.Popen(["/bin/sh", "-c", 'sleep "$1"; shift; exec "$@"', "sh", f"{delay:.1f}", *command],
                         stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    return {"ok": True, "scheduled": at, "log": str(run.local / "later.log")}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter,
                                     allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    for name, function in (("canvas", canvas), ("finder", finder)):
        guided = commands.add_parser(name)
        guided.add_argument("--version", help="a published version, the current one by default")
        guided.set_defaults(run=function)
        if name == "canvas":
            guided.add_argument("--seconds", type=int, default=15, help="measured length of each gesture")
    steps = commands.add_parser("sync").add_subparsers(dest="step", required=True)

    def step(name, call=None, file=False, text=False, timeout=None):
        one = steps.add_parser(name, allow_abbrev=False)
        one.set_defaults(run=sync, call=call)
        if call:
            one.add_argument("name", help="rista-recovery-…")
        if call and call is not prepare:
            one.add_argument("--at", type=int, help="run at this Unix time, detached from this shell")
        if text:
            one.add_argument("text", help="a mark such as EDIT-A")
        if file:
            one.add_argument("--file", default=NOTE)
        if timeout:
            one.add_argument("--timeout", type=int, default=timeout)
        return one

    for one in (step("check"), step("prepare", prepare, timeout=900)):
        one.add_argument("--provider", type=provider_name, required=True, metavar="NAME",
                         help="icloud, dropbox, or another one by its name, such as Syncthing. "
                              "local is a rehearsal on one Mac and proves nothing about a provider")
        one.add_argument("--root", type=Path,
                         help="the provider's folder. Only icloud and dropbox are found without it")
    one.add_argument("--client", choices=["A", "B"], required=True)
    one.add_argument("--version", help="a published version, the current one by default")
    step("exclude", exclude)
    step("open", open_app, file=True)
    step("snap", snap).add_argument("--label", required=True)
    step("edit", edit, file=True, text=True).add_argument(
        "--how", choices=["app", "append", "replace"], default="app",
        help="through the open editor, or as an outside writer in place or by replacing the file")
    one = step("repeat", repeat, file=True, text=True)
    one.add_argument("--count", type=int, default=10)
    one.add_argument("--every", type=float, default=1)
    one = step("move", move)
    one.add_argument("source")
    one.add_argument("target")
    one = step("wait", wait, timeout=900)
    for name in ("--mark", "--digest", "--file", "--gone"):
        one.add_argument(name)
    step("evict", evict, file=True, timeout=60)
    step("download", download, file=True, timeout=300)
    step("interrupt", interrupt, file=True, text=True, timeout=20)
    step("pause", pause)
    step("resume", pause)
    step("clean", clean)
    one = step("compare")
    one.add_argument("a", type=Path)
    one.add_argument("b", type=Path)
    one.add_argument("--start", type=Path, help="the snapshot from before the edits")
    one.add_argument("--expect", nargs="*", default=[], help="marks that were typed in the app")
    one.add_argument("--apart", action="store_true", help="check that neither edit had travelled yet")
    step("report").add_argument("logs", type=Path, nargs="+", help="steps.jsonl from each Mac")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Use a Mac")
    args.run(args)


if __name__ == "__main__":
    main()
