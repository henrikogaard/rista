"""Offline automation examples and assertions for docs/cli.md. Use only synthetic vaults."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlencode, urlsplit


NAME = "Río plan.md"
NOTE = "---\nstatus: open\nrank: 3\n---\n# Río\n- [ ] Book ferry ^port\n"
BRIEF = "---\nstatus: draft\nteam: coast\n---\n## {{title}} · <% tp.frontmatter.status %>\n"
DIRTY = "- [ ] Unsaved test\n"
CAPTURE = "Ask Sølvi about 港"


def setup():
    lab = Path(tempfile.mkdtemp(prefix="rista-cli-")).resolve()
    (lab / "Home").mkdir()
    for folder in ["Field Notes", "Other"]:
        vault = lab / folder
        (vault / "templates").mkdir(parents=True)
        (vault / NAME).write_text(NOTE, encoding="utf-8")
        (vault / "Dirty.md").write_text(DIRTY, encoding="utf-8")
        (vault / "templates/Brief.md").write_text(BRIEF, encoding="utf-8")
    print(lab)


def run(*args, stdin=None, status=0):
    proc = subprocess.run([os.environ.get("RISTA", "rista"), "--json", *args],
                          cwd=os.environ["HOME"], input=stdin, capture_output=True,
                          encoding="utf-8", timeout=15)
    assert proc.returncode == status, (args[0], proc.returncode, proc.stderr)
    assert not (proc.stdout if status else proc.stderr), (proc.stdout, proc.stderr)
    data = json.loads(proc.stderr if status else proc.stdout)
    assert data["version"] == 1
    if status:
        assert data["error"]["code"] == ("usage" if status == 2 else "operation")
        assert data["error"]["message"]
        return data["error"]["message"]
    return data["results"]


def alfred(vault):
    # Alfred Script Filter -> Open URL. The browser and network are unnecessary.
    items = []
    for row in run("tasks", vault, "ferry"):
        params = dict(vault=vault, file=row["path"], line=row["line"],
                      action="complete", expect=row["revision"])
        items.append({"title": row["text"], "subtitle": row["path"],
                      "arg": "rista://task?" + urlencode(params)})
    return {"items": items}


def markdown(root):
    return {path.relative_to(root): path.read_bytes() for path in root.rglob("*.md")
            if ".rista" not in path.parts}


def check(vault, other):
    original = markdown(vault)
    assert original == markdown(other)
    assert original[Path(NAME)] == NOTE.encode()
    assert original[Path("templates/Brief.md")] == BRIEF.encode()
    query = "[status:open] [rank>=2]"
    note, = run("query", vault, query)
    assert note["path"] == NAME and note["properties"]["rank"] == 3
    task, = run("tasks", vault, "ferry")
    assert task["path"] == NAME and task["line"] == 6
    item, = alfred(vault)["items"]
    assert item["title"] == "Book ferry ^port"
    url = urlsplit(item["arg"])
    assert (url.scheme, url.netloc) == ("rista", "task")
    assert parse_qs(url.query) == dict(vault=[str(vault)], file=[NAME], line=["6"],
                                      action=["complete"], expect=[task["revision"]])
    expect = ["--expect", task["revision"]]
    run("task", other, NAME, "6", "complete", *expect, status=1)
    run("task", vault, NAME, "6", "2027-02-30", *expect, status=2)
    run("task", vault, "Gone.md", "6", "complete", *expect, status=1)
    run("template", other, NAME, "Brief", "--expect", note["revision"], status=1)
    run("template", vault, NAME, "Missing", "--expect", note["revision"], status=1)
    run("query", vault, "[broken", status=1)
    run("inbox", "", "empty vault", status=2)
    run("open", vault, status=2)
    assert run("tasks", vault, "absent") == []
    assert markdown(vault) == original == markdown(other)

    # Complete the selected row, then re-read before applying the template.
    edit = ["task", vault, task["path"], str(task["line"]), "complete", *expect]
    assert run(*edit) == [str(vault / NAME)]
    run(*edit, status=1)
    run("template", vault, NAME, "Brief", "--expect", note["revision"], status=1)
    done = NOTE.replace("[ ]", "[x]")
    assert (vault / NAME).read_bytes() == done.encode()
    assert alfred(vault) == {"items": []}
    updated, = run("query", vault, query)
    assert run("template", vault, NAME, "Brief", "--expect", updated["revision"]) == [str(vault / NAME)]
    final = done.replace("rank: 3\n", "rank: 3\nteam: coast\n") + "## Río plan · open\n"
    assert (vault / NAME).read_bytes() == final.encode()

    capture, = run("inbox", vault, "-", stdin=CAPTURE)
    path = Path(capture)
    assert path.parent == vault / "Inbox"
    assert path.read_bytes().endswith(("\n---\n" + CAPTURE + "\n").encode())
    assert markdown(other) == original
    assert markdown(vault) == {**original, Path(NAME): final.encode(),
                               path.relative_to(vault): path.read_bytes()}
    print("PASS · query, task, template, inbox, Alfred, failures and vault isolation")


def dirty(vault):
    before = markdown(vault)
    assert before[Path("Dirty.md")] == DIRTY.encode()
    task, = run("tasks", vault, "Unsaved test")
    note, = run("query", vault, "file:Dirty.md")
    print("Keep typing in the open Dirty.md for the next 6 seconds.", flush=True)
    time.sleep(5)
    errors = [
        run("task", vault, "Dirty.md", "1", "complete", "--expect", task["revision"], status=1),
        run("template", vault, "Dirty.md", "Brief", "--expect", note["revision"], status=1),
    ]
    assert all("unsaved" in e or "ulagrede" in e for e in errors), errors
    assert markdown(vault) == before
    print("PASS · both writes refused while typing")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["setup", "alfred", "check", "dirty"])
    parser.add_argument("lab", type=Path, nargs="?")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable Python assertions for these checks.")
    if args.action == "setup":
        setup()
    else:
        if not args.lab or not args.lab.name.startswith("rista-cli-") or not (args.lab / "Home").is_dir():
            parser.error("Supply a fresh lab directory from the setup command.")
        root = args.lab.resolve()
        os.environ.update(HOME=str(root / "Home"), CFFIXED_USER_HOME=str(root / "Home"))
        notes = root / "Field Notes"
        if args.action == "alfred":
            print(json.dumps(alfred(notes), ensure_ascii=False))
        elif args.action == "dirty":
            dirty(notes)
        else:
            check(notes, root / "Other")
