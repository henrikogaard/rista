"""Drive the opt-in native macOS performance probe. See docs/performance.md."""
import argparse
from collections import defaultdict
import json
import math
import os
from pathlib import Path
import platform
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import threading
import time


# Median ceilings for 100 and 5,000 stations, in ms or MiB. See the recorded
# paired measurements and the rounding rule in docs/performance.md.
LIMITS = {
    "startup": (1056, 886),
    "index": (20, 445),
    "peak_mib": (205, 266),
    "steady_mib": (205, 266),
    "live_parse": (7, 7),
    "open_short": (74, 92),
    "open_long": (174, 168),
    "switch_short": (109, 104),
    "switch_long": (140, 135),
    "typing": (118, 107),
    "save": (118, 94),
    "scroll": (118, 115),
    "search_cold": (6, 221),
    "search_warm": (4, 71),
    "search_after_burst": (6, 70),
    "backlinks": (3, 7),
    "switch_during_burst": (106, 114),
    "watcher": (376, 397),
    "external": (350, 413),
    "base_cold": (110, 393),
    "base_warm": (133, 152),
}

# What an interaction may cost in a release build, in ms, at the 95th
# percentile of its repeats: the handling of one key or wheel step, and the
# layout and paint of the frame after it. Eight ms leaves a 120 Hz display
# its frame. These are targets, not measured ceilings.
BUDGETS = {
    "typing_handle_p95": 2,
    "typing_frame_p95": 8,
    "scroll_handle_p95": 2,
    "scroll_frame_p95": 8,
}


BASE = """views:
  - type: table
    name: Latest
    filters: 'status == "odd"'
    order: [file.name, rank, status]
    sort: -rank
    limit: 10
  - type: table
    name: First
    filters: 'status == "even"'
    order: [file.name, rank, file.tags]
    sort: rank
    limit: 10
"""


def station(root, i):
    return root / f"Group{i % 20:02}/N{i:05}.md"


def fixture(home, count, appearance):
    (home / "tmp").mkdir()
    (home / "fixture").write_text(str(count))
    settings = home / "Library/Application Support/no.ogard.rista/settings.json"
    settings.parent.mkdir(parents=True)
    settings.write_text(json.dumps({"view_mode": "live", "appearance": appearance}))
    root = home / "Synthetic"
    root.mkdir()
    for i in range(20):
        station(root, i).parent.mkdir()
    for i in range(count):
        status = "odd" if i % 2 else "even"
        link = "[[Hub]]" if i % 10 == 0 else ""
        marker = "northernneedle" if i % 20 == 0 else "cloudy"
        station(root, i).write_text(
            f"---\ntags: [field]\naliases: [Station {i}]\nrank: {i}\nstatus: {status}\n---\n"
            f"# Station {i}\n\nWeather report {marker}. {link}\n\n- [ ] Check tide {i}\n"
        )
    (root / "Hub.md").write_text("Harbour log\n")
    (root / "Stations.base").write_text(BASE)
    (root / "Long.md").write_text("Morning at the quay.\n\n" + "".join(
        f"## Day {i}\n\n" + "Along the **coast**, waves broke over the rocks at Ålesund. " * 5
        + "\n\n" for i in range(128)
    ))
    return root


def run(binary, home, count, appearance):
    home.mkdir()
    root = fixture(home, count, appearance)
    env = dict(os.environ, HOME=str(home), CFFIXED_USER_HOME=str(home),
               TMPDIR=str(home / "tmp") + "/", RISTA_PERF_NOTES=str(count))
    samples = defaultdict(list)
    done = False
    with (home / "app.log").open("w") as log:
        start = time.monotonic()
        process = subprocess.Popen([binary, root], stdout=subprocess.PIPE, stderr=log,
                                   cwd=home, env=env, text=True)
        print(f"{home} • PID {process.pid}", file=sys.stderr, flush=True)
        timeout = threading.Timer(120, process.kill)
        timeout.start()
        try:
            for line in process.stdout:
                print(line, file=log, end="", flush=True)
                if not line.startswith("PERF "):
                    continue
                _, event, *values = line.split()
                if event == "ready":
                    samples["startup"].append((time.monotonic() - start) * 1000)
                elif event == "burst":
                    for i in range(20):
                        path = station(root, i)
                        path.write_text(path.read_text().replace("[field]", "[burst]")
                                        .replace("[[Hub]]", ""))
                elif event == "edit":
                    (root / "Hub.md").write_text("External change\n")
                elif event == "steady":
                    rss = subprocess.check_output(["ps", "-p", str(process.pid), "-o", "rss="])
                    samples["steady_mib"].append(int(rss) / 1024)
                elif event == "done":
                    done = True
                else:
                    samples[event].append(float(values[0]))
            _, status, usage = os.wait4(process.pid, 0)
            process.returncode = os.waitstatus_to_exitcode(status)
            samples["peak_mib"].append(usage.ru_maxrss / 1024**2)
        finally:
            timeout.cancel()
            if process.poll() is None:
                process.kill()
                process.wait()
    if not done or process.returncode:
        raise RuntimeError(f"Probe failed ({process.returncode}), see {home}/app.log")
    row = {name: round(median(values), 3) for name, values in samples.items()}
    for name, values in samples.items():
        # Work is repeated often enough to say what a slow one costs.
        if name.endswith(("_handle", "_frame")) and len(values) >= 20:
            row[f"{name}_p95"] = round(percentile(values, 95), 3)
    if "startup_frame" in row:
        # Before main: the system loads and checks the executable.
        row["startup_premain"] = round(row["startup"] - row["startup_frame"], 3)
    return row


def percentile(values, percent):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered) * percent / 100) - 1)]


def check_limits(results):
    failures = []
    for size, count in enumerate((100, 5000)):
        rows = [row for row in results if row["notes"] == count]
        if len(rows) < 3:
            raise ValueError(f"Need three or more runs with {count} stations")
        for metric, limits in LIMITS.items():
            values = [row[metric] for row in rows]
            if not all(math.isfinite(v) and v > 0 for v in values):
                raise ValueError(f"Invalid {metric} in {count} stations")
            value = median(values)
            if value > limits[size]:
                failures.append(f"{count} stations, {metric} median {value:g} > {limits[size]:g}")
    if failures:
        raise SystemExit("\n".join(failures))


def check_budgets(results):
    failures = []
    for count in (100, 5000):
        rows = [row for row in results if row["notes"] == count]
        for metric, budget in BUDGETS.items():
            value = median(row[metric] for row in rows)
            if value > budget:
                failures.append(f"{count} stations, {metric} median {value:g} > {budget:g}")
    if failures:
        raise SystemExit("\n".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--appearance", choices=["light", "dark"], default="dark")
    parser.add_argument("--check", action="store_true", help="Apply the documented Mac mini limits")
    parser.add_argument("--budget", action="store_true",
                        help="Apply the interaction budgets. Use a release build")
    args = parser.parse_args()
    if sys.platform != "darwin" or args.runs < 1:
        parser.error("Use macOS with at least one run")
    if args.check and (args.runs < 3 or args.appearance != "dark"):
        parser.error("Use at least three dark runs for the reference comparison")
    results = []
    for i in range(args.runs):
        # The first launch of a copied binary can cost more on macOS. Keep the
        # copy and small-then-large order identical across every repetition.
        directory = Path(tempfile.mkdtemp(prefix="rista-perf-")).resolve()
        binary = shutil.copy2(args.binary, directory / "rista")
        print(f"{platform.platform()} • {directory}", file=sys.stderr)
        for count in (100, 5000):
            metrics = run(binary, directory / f"run-{i + 1}-{count}", count, args.appearance)
            row = {"run": i + 1, "notes": count, **metrics}
            print(json.dumps(row), flush=True)
            results.append(row)
    if args.check:
        check_limits(results)
    if args.budget:
        check_budgets(results)


if __name__ == "__main__":
    main()
