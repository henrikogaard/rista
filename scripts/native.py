#!/usr/bin/env python3
"""Package a native desktop build or check a binary against a disposable vault."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlencode

ROOT = Path(__file__).resolve().parents[1]
NOTE = Path("Fjord", "東京", "Ære + 100%.md")
FERRY = Path("Logbook", "The last ferry.md")


def output(*command, cwd=ROOT):
    return subprocess.check_output(command, cwd=cwd, encoding="utf-8").strip()


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for part in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(part)
    return digest.hexdigest()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def identity(binary):
    return {
        "commit": output("git", "rev-parse", "HEAD"),
        "system": platform.platform(),
        "machine": platform.machine(),
        "binary": binary.name,
        "sha256": sha256(binary),
        "version": output(binary, "--version"),
    }


def runner():
    """The hosted image that ran a check, or a local machine."""
    image = [os.environ[key] for key in ("ImageOS", "ImageVersion") if os.environ.get(key)]
    return " ".join(image) or "local"


def save_record(path, record):
    text = json.dumps(record, indent=2, ensure_ascii=False)
    path.write_text(text + "\n", encoding="utf-8")
    print(text)


def pe_tables(path):
    """Open a Windows executable: its bytes, a number reader, the place of its
    header and data directories, and a map from addresses to the file."""
    data = path.read_bytes()

    def number(start, size=4):
        return int.from_bytes(data[start:start + size], "little")

    header = number(0x3C)
    require(data[:2] == b"MZ" and data[header:header + 4] == b"PE\0\0",
            f"{path} is not a Windows executable")
    optional = header + 24
    directories = optional + {0x10B: 96, 0x20B: 112}[number(optional, 2)]
    first = optional + number(header + 20, 2)
    sections = [(number(at + 12), number(at + 16), number(at + 20))
                for at in range(first, first + 40 * number(header + 6, 2), 40)]

    def offset(address):
        for start, size, raw in sections:
            if start <= address < start + size:
                return raw + address - start
        raise SystemExit(f"{path} has an entry outside its sections")

    return data, number, header, directories, offset


def pe_imports(path):
    """Read the machine type and every linked DLL, including delayed ones."""
    data, number, header, directories, offset = pe_tables(path)
    names = []
    # Import and delay-import tables: index, entry size and name field.
    for index, size, field in ((1, 20, 12), (13, 32, 4)):
        address = number(directories + 8 * index)
        entry = offset(address) if address else None
        while entry is not None and number(entry + field):
            name = offset(number(entry + field))
            names.append(data[name:data.index(b"\0", name)].decode("ascii"))
            entry += size
    return number(header + 4, 2), sorted(names, key=str.lower)


def pe_resources(path):
    """Read every resource, keyed by type, name and language."""
    data, number, _, directories, offset = pe_tables(path)
    address = number(directories + 8 * 2)
    root = offset(address) if address else None
    found = {}

    def walk(table, key):
        entries = number(table + 12, 2) + number(table + 14, 2)
        for entry in range(table + 16, table + 16 + 8 * entries, 8):
            here, target = key + (number(entry),), number(entry + 4)
            if target >> 31:
                walk(root + (target & 0x7FFFFFFF), here)
            else:
                start = offset(number(root + target))
                found[here] = data[start:start + number(root + target + 4)]

    if root is not None:
        walk(root, ())
    return found


def runtime(binary):
    """A clean Windows has no Visual C++ runtime, and the installer brings none."""
    machine, imports = pe_imports(binary)
    print(f"{binary} imports {', '.join(imports)}", flush=True)
    require(machine == 0x8664, f"{binary} is not an x64 executable")
    needed = [name for name in imports
              if re.match(r"(vcruntime|msvcp|msvcr|concrt|vccorlib|vcomp)\d|ucrtbased", name, re.I)]
    require(not needed, f"{binary} needs the Visual C++ runtime: {', '.join(needed)}")
    # build.rs embeds the icon and the name. GPUI embeds the manifest.
    resources = {key[:2]: data for key, data in pe_resources(binary).items()}
    for kind, what in ((14, "icon"), (16, "version details"), (24, "manifest")):
        require((kind, 1) in resources, f"{binary} has no {what}")
    require("Rísta".encode("utf-16-le") in resources[16, 1], f"{binary} does not say it is Rísta")


def package_name(record, name):
    # A file from an unmerged revision keeps saying so after it is copied.
    return name + ("-unmerged" if "unmerged" in record else "")


def stage_linux(root, binary):
    for source, target, mode in [
        (binary, "usr/bin/rista", 0o755),
        (ROOT / "linux/no.ogard.rista.desktop", "usr/share/applications/no.ogard.rista.desktop", 0o644),
        (ROOT / "public/icon.svg", "usr/share/icons/hicolor/scalable/apps/no.ogard.rista.svg", 0o644),
        (ROOT / "LICENSE", "usr/share/doc/rista/copyright", 0o644),
    ]:
        destination = root / target
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
        destination.chmod(mode)


def deb(binary, record, directory):
    arch = output("dpkg", "--print-architecture")
    require({"x86_64": "amd64", "aarch64": "arm64"}.get(platform.machine()) == arch,
            "Use a native amd64 or arm64 Debian/Ubuntu system")
    artifact = directory / (package_name(record, f"rista_{record['version']}_{arch}") + ".deb")
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        root = work / "package"
        stage_linux(root, binary)
        subprocess.run(["desktop-file-validate", root / "usr/share/applications/no.ogard.rista.desktop"],
                       check=True)
        (work / "debian").mkdir()
        (work / "debian/control").write_text(
            "Source: rista\n\nPackage: rista\nArchitecture: any\nDepends: ${shlibs:Depends}\n",
            encoding="utf-8",
        )
        deps = output("dpkg-shlibdeps", "-O", "-e" + str(root / "usr/bin/rista"), cwd=work)
        prefix = "shlibs:Depends="
        require(deps.startswith(prefix) and "\n" not in deps, "Could not determine shared libraries")
        # As dpkg-gencontrol counts it: KiB, each file and folder rounded up.
        size = sum((path.stat().st_size + 1023) // 1024 if path.is_file() else 1
                   for path in root.rglob("*"))
        (root / "DEBIAN").mkdir()
        (root / "DEBIAN/control").write_text(
            f"Package: rista\nVersion: {record['version']}\nArchitecture: {arch}\n"
            "Maintainer: Rísta contributors <noreply@github.com>\n"
            f"Installed-Size: {size}\n"
            f"Depends: {deps[len(prefix):]}, libvulkan1, libwayland-client0, xdg-utils\n"
            # The file dialogs come from the desktop's portal.
            "Recommends: mesa-vulkan-drivers | vulkan-icd,"
            " xdg-desktop-portal-gtk | xdg-desktop-portal-backend\n"
            "Description: Local-first Markdown editor (experimental)\n"
            " Unsigned package without automatic updates. Needs a graphical session\n"
            " and a graphics driver with Vulkan or OpenGL ES.\n",
            encoding="utf-8",
        )
        subprocess.run(["dpkg-deb", "--build", "--root-owner-group", root, artifact], check=True)
    return artifact


def installer(binary, record, directory):
    require(platform.machine().lower() in ("amd64", "x86_64"), "Use native Windows x64")
    runtime(binary)
    name = package_name(record, f"rista-{record['version']}-windows-x64")
    subprocess.run(["ISCC.exe", f"/DAppVersion={record['version']}", f"/DBinary={binary}",
                    f"/O{directory}", f"/F{name}", ROOT / "windows/rista.iss"], check=True)
    return directory / (name + ".exe")


def package(unmerged):
    require(not output("git", "status", "--porcelain"), "Use a clean checkout for candidate identity")
    compiler = output("rustc", "-vV")
    host = next(line.split()[1] for line in compiler.splitlines() if line.startswith("host:"))
    allowed = {"linux": ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"],
               "win32": ["x86_64-pc-windows-msvc"]}
    require(host in allowed[sys.platform], f"Unsupported Rust host {host}")
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version=1", "--no-deps"))
    subprocess.run(["cargo", "build", "--locked", "--release", "--target", host, "--bin", "rista"],
                   cwd=ROOT, check=True)
    binary = Path(metadata["target_directory"]) / host / "release" / (
        "rista.exe" if sys.platform == "win32" else "rista")
    record = identity(binary)
    record["rustc"] = compiler
    record["runner"] = runner()
    if unmerged:
        record["unmerged"] = unmerged
    directory = ROOT / "out/native" / record["commit"] / host
    directory.mkdir(parents=True, exist_ok=True)
    artifact = (deb if sys.platform == "linux" else installer)(binary, record, directory)
    record["package"] = artifact.name
    record["package_sha256"] = sha256(artifact)
    save_record(directory / "candidate.json", record)
    print(artifact)


def fixture(directory):
    vault = directory / "Coast Journal æøå #1"
    shutil.copytree(ROOT / "docs/fixtures/Coast Journal", vault)
    (vault / "Bilder").mkdir()
    shutil.copyfile(ROOT / "public/icon.png", vault / "Bilder/Øya (1).png")
    return vault


def smoke(binary, candidate, saved):
    binary = binary.resolve(strict=True)
    record = identity(binary)
    print(json.dumps(record), flush=True)
    if saved:
        # A failed check still leaves the identity of what was checked.
        saved.parent.mkdir(parents=True, exist_ok=True)
        save_record(saved, {**record, "headless": "failed"})
    if candidate:
        expected = json.loads(candidate.read_text(encoding="utf-8"))
        for key in ("commit", "machine", "version", "sha256"):
            require(record[key] == expected[key], f"Installed {key} differs from candidate")
        record["package_sha256"] = expected["package_sha256"]
    directory = Path(tempfile.mkdtemp(prefix="rista-native-")).resolve()
    print(f"Disposable vault and evidence in {directory}", flush=True)
    vault = fixture(directory)
    note = vault / NOTE
    before = (
        "# Tromsø\r\n\r\n[[Logbook/The last ferry]]\r\n\r\n"
        "![[Bilder/Øya (1).png|80]]\r\n\r\n"
        "![Kart](../../Bilder/%C3%98ya%20%281%29.png)\r\n"
    ).encode()
    after = before + "Blåbær 🌊\r\n".encode()

    def cli(*args, data=None, expect=0):
        result = subprocess.run([binary, *args], input=data, stdout=subprocess.PIPE,
                                timeout=30, cwd=directory)
        require(result.returncode == expect, f"{args[0]} exited {result.returncode}, expected {expect}")
        return [Path(line).resolve() for line in result.stdout.decode().splitlines()]

    cli("new", vault, NOTE)
    cli("append", vault, NOTE, "-", data=before)
    cli("new", vault, NOTE, expect=1)
    require(note.read_bytes() == before, "Duplicate creation replaced the note")
    cli("append", vault, NOTE, "-", data=after[len(before):])
    require(note.read_bytes() == after, "Append changed the original bytes")
    history = vault / ".rista/history" / NOTE.with_suffix("")
    require(any(p.read_bytes() == before for p in history.glob("*.md")), "Missing previous version")
    require(cli("search", vault, "path:Fjord/東京 Blåbær") == [note], "Missing search result")
    require(cli("links", NOTE, "--vault", vault) == [vault / FERRY], "Missing wiki target")
    require(note in cli("backlinks", FERRY, "--vault", vault), "Missing backlink")
    (directory / "before.md").write_bytes(after)
    record["headless"] = "passed"
    save_record(directory / "smoke.json", record)
    if saved:
        shutil.copyfile(directory / "smoke.json", saved)
    print(f'Open with "{binary}" open "{vault}" "{NOTE}"')
    for action, extra in [("open", {}), ("append", {"text": "cancel this"})]:
        query = urlencode({"vault": str(vault), "file": NOTE.as_posix(), **extra})
        print(f"rista://{action}?{query}")


def report(directory):
    """Join the smoke record and test log. Missing evidence stays visible."""
    checked, log = directory / "smoke.json", directory / "tests.log"
    record = {"commit": output("git", "rev-parse", "HEAD"), "headless": "not run"}
    if checked.exists():
        record = json.loads(checked.read_text(encoding="utf-8"))
    record["head"] = os.environ.get("HEAD_SHA") or record["commit"]
    record["runner"] = runner()
    record["rustc"] = output("rustc", "-vV")
    text = log.read_text(encoding="utf-8", errors="replace") if log.exists() else ""
    runs = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", text, re.M)
    record["tests"] = {key: sum(int(run[index]) for run in runs)
                       for index, key in enumerate(("passed", "failed", "ignored"))} if runs else "not run"
    record["failed_tests"] = sorted(set(re.findall(r"^test (.+) \.\.\. FAILED$", text, re.M)))
    directory.mkdir(parents=True, exist_ok=True)
    save_record(directory / "native-check.json", record)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        rows = {**record, "rustc": record["rustc"].splitlines()[0]}
        failed = rows.pop("failed_tests")
        if runs:
            rows["tests"] = ", ".join(f"{count} {result}" for result, count in record["tests"].items())
        with open(summary, "a", encoding="utf-8") as stream:
            stream.write("| Check | Result |\n| --- | --- |\n")
            stream.writelines(f"| {key} | `{value}` |\n" for key, value in rows.items())
            stream.writelines(f"\n- Failed: `{name}`" for name in failed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    build = commands.add_parser("package", help="Build and package this commit")
    build.add_argument("--unmerged", metavar="SOURCE", help="Mark the package as built from an unmerged revision")
    check = commands.add_parser("smoke", help="Run the CLI against a disposable vault")
    check.add_argument("binary", type=Path)
    check.add_argument("--candidate", type=Path, help="Compare installed binary with candidate.json")
    check.add_argument("--record", type=Path, help="Also save the result here, even after a failure")
    linked = commands.add_parser("runtime", help="Check that rista.exe needs no Visual C++ runtime")
    linked.add_argument("binary", type=Path)
    join = commands.add_parser("report", help="Join smoke.json and tests.log in a folder")
    join.add_argument("directory", type=Path)
    args = parser.parse_args()
    if args.command == "runtime":
        return runtime(args.binary)
    require(sys.platform in ("linux", "win32"), "Run on native Windows or Linux")
    if args.command == "package":
        package(args.unmerged)
    elif args.command == "report":
        report(args.directory)
    else:
        smoke(args.binary, args.candidate, args.record)


if __name__ == "__main__":
    main()
