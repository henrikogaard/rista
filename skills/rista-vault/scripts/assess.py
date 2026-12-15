"""Read-only structural hints for a local Rísta or Obsidian vault. Python 3.9+."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import stat
import unicodedata


LIMIT = 4 * 1024 * 1024
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})\s*([^\s`~]*)")
PROPERTIES = {"cover", "banner", "status", "tags", "description", "dashboard",
              "cssclass", "cssclasses", "aliases"}


def inspect_note(text):
    signals = set()
    lines = text.splitlines()
    if lines and lines[0].strip() == "---":
        end = next((i for i, line in enumerate(lines[1:], 1)
                    if line.rstrip() in ("---", "...")), None)
        if end is None:
            return {"unclosed_frontmatter"}, 0
        signals.add("frontmatter")
        signals.update(PROPERTIES.intersection(line.partition(":")[0] for line in lines[1:end]
                                               if ":" in line))
        lines = lines[end + 1:]

    fence = None
    tasks = 0
    for line in lines:
        if fence:
            tail = line.strip()
            if len(tail) >= len(fence) and not tail.strip(fence[0]):
                fence = None
            continue
        match = FENCE.match(line)
        if match:
            fence, kind = match.groups()
            if kind.lower() in ("dataview", "dataviewjs", "tasks", "query"):
                signals.add(kind.lower())
            continue
        if re.match(r"^\s*[-*+] \[ \]\s+", line):
            tasks += 1
            signals.add("open_tasks")
        if "[[" in line:
            signals.add("wikilinks")
        if "![[" in line or "![" in line:
            signals.add("embeds")
        if "<%" in line:
            signals.add("template_tags")
        if "`$=" in line or "`=" in line:
            signals.add("inline_query")
    if fence:
        signals.add("unclosed_fence")
    return signals, tasks


def assess(root, paths):
    files, signals = Counter(), Counter()
    examples, names = defaultdict(list), defaultdict(list)
    tasks = 0

    def record(key, path):
        signals[key] += 1
        if paths and len(examples[key]) < 5:
            examples[key].append(path.relative_to(root).as_posix())

    def visit(folder):
        nonlocal tasks
        children = sorted(folder.iterdir(), key=lambda p: p.name)
        notes = []
        for path in children:
            if path.name.startswith("."):
                continue
            try:
                info = path.lstat()
                if getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                    record("skipped", path)
                elif stat.S_ISDIR(info.st_mode):
                    visit(path)
                elif not stat.S_ISREG(info.st_mode):
                    record("skipped", path)
                elif path.suffix.lower() in (".md", ".markdown"):
                    files["markdown"] += 1
                    notes.append(path)
                    key = unicodedata.normalize("NFC", path.stem).casefold()
                    names[key].append(path)
                    if info.st_size > LIMIT:
                        record("skipped", path)
                        continue
                    with path.open("rb") as source:
                        data = source.read(LIMIT + 1)
                    if len(data) > LIMIT:
                        record("skipped", path)
                        continue
                    hints, count = inspect_note(data.decode("utf-8-sig"))
                    tasks += count
                    for key in hints:
                        record(key, path)
                else:
                    ext = path.suffix.lower()
                    files[ext[1:] if ext in (".canvas", ".base") else "other"] += 1
            except (OSError, UnicodeDecodeError):
                record("skipped", path)
        # Only suggest an introduction for folders with multiple direct notes.
        if folder != root and len(notes) >= 2 and not any(
            p.stem.casefold() in ("readme", folder.name.casefold()) for p in notes
        ):
            record("folder_without_intro", folder)

    visit(root)
    for group in names.values():
        if len(group) > 1:
            for path in group:
                record("duplicate_name", path)
    obsidian = root / ".obsidian"
    result = {"obsidian": not obsidian.is_symlink() and obsidian.is_dir(),
              "files": files, "signals": signals, "open_tasks": tasks}
    if paths:
        result["examples"] = examples
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vault", type=Path)
    parser.add_argument("--paths", action="store_true", help="Show up to five relative paths per signal")
    args = parser.parse_args()
    if not args.vault.is_dir() or args.vault.is_symlink():
        parser.error("Choose an existing, fully downloaded folder, not a symlink.")
    print(json.dumps(assess(args.vault, args.paths), indent=2, sort_keys=True))
