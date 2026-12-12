"""Drive the opt-in native macOS performance probe. See docs/performance.md."""
import argparse
from collections import defaultdict
import json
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
    return {name: round(median(values), 3) for name, values in samples.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--appearance", choices=["light", "dark"], default="dark")
    args = parser.parse_args()
    if sys.platform != "darwin" or args.runs < 1:
        parser.error("Use macOS with at least one run")
    directory = Path(tempfile.mkdtemp(prefix="rista-perf-")).resolve()
    binary = shutil.copy2(args.binary, directory / "rista")
    print(f"{platform.platform()} • {directory}", file=sys.stderr)
    for i in range(args.runs):
        for count in (100, 5000):
            metrics = run(binary, directory / f"run-{i+1}-{count}", count, args.appearance)
            print(json.dumps({"run": i+1, "notes": count, **metrics}), flush=True)


if __name__ == "__main__":
    main()
