#!/usr/bin/env python3
"""Package a native desktop build or check a binary against a disposable vault."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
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


def save_record(path, record):
    text = json.dumps(record, indent=2, ensure_ascii=False)
    path.write_text(text + "\n", encoding="utf-8")
    print(text)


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
    artifact = directory / f"rista_{record['version']}_{arch}.deb"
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
        (root / "DEBIAN").mkdir()
        (root / "DEBIAN/control").write_text(
            f"Package: rista\nVersion: {record['version']}\nArchitecture: {arch}\n"
            "Maintainer: Rísta contributors <noreply@github.com>\n"
            f"Depends: {deps[len(prefix):]}, libvulkan1, libwayland-client0, xdg-utils\n"
            "Recommends: mesa-vulkan-drivers | vulkan-icd\n"
            "Description: Local-first Markdown editor\n",
            encoding="utf-8",
        )
        subprocess.run(["dpkg-deb", "--build", "--root-owner-group", root, artifact], check=True)
    return artifact


def installer(binary, record, directory):
    require(platform.machine().lower() in ("amd64", "x86_64"), "Use native Windows x64")
    name = f"rista-{record['version']}-windows-x64"
    subprocess.run(["ISCC.exe", f"/DAppVersion={record['version']}", f"/DBinary={binary}",
                    f"/O{directory}", f"/F{name}", ROOT / "windows/rista.iss"], check=True)
    return directory / (name + ".exe")


def package():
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


def smoke(binary, candidate):
    binary = binary.resolve(strict=True)
    record = identity(binary)
    print(json.dumps(record), flush=True)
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
    print(f'Open with "{binary}" open "{vault}" "{NOTE}"')
    for action, extra in [("open", {}), ("append", {"text": "cancel this"})]:
        query = urlencode({"vault": str(vault), "file": NOTE.as_posix(), **extra})
        print(f"rista://{action}?{query}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("package")
    check = commands.add_parser("smoke")
    check.add_argument("binary", type=Path)
    check.add_argument("--candidate", type=Path, help="Compare installed binary with candidate.json")
    args = parser.parse_args()
    require(sys.platform in ("linux", "win32"), "Run on native Windows or Linux")
    if args.command == "package":
        package()
    else:
        smoke(args.binary, args.candidate)


if __name__ == "__main__":
    main()
