# Command-line interface

The `rista` executable supports local vault operations and can open paths in
the desktop app. Headless commands run before the app, updater, or HTTP client
starts. They do not use the network.

## Commands

```sh
rista open ~/Notes [folder/Note.md]
rista new ~/Notes "Río plan" [--template meeting]
rista daily ~/Notes
rista append ~/Notes "Río plan.md" "Follow up tomorrow"
printf '%s' "Exact text" | rista append ~/Notes "Río plan.md" -
cat change.md | rista append ~/Notes "Río plan.md"
rista inbox ~/Notes "Call Río about the plan"
pbpaste | rista inbox ~/Notes
rista search ~/Notes "project status"
rista links "Río plan.md" [--vault ~/Notes]
rista backlinks "Río plan.md" [--vault ~/Notes]
```

`append` adds exactly the supplied UTF-8 bytes: it does not add a bullet or
newline. If its text argument is omitted or is `-`, it reads standard input.
Input larger than 2 MiB is rejected rather than truncated. `new`, `daily`, and
`append` only target `.md` or `.markdown` notes; `.md` is added when the name
has no extension. Creating a note never overwrites an existing path. `daily`
uses the configured daily folder, date format and [template rule](template-workflows.md).
An explicit daily rule takes precedence over `daily.md`. Without a template,
a new daily note starts with a title. `new` uses the exact folder rule unless
`--template` selects a file in the templates folder. The CLI rejects templates
requiring interactive prompts, clipboard, or selection context.

`inbox` creates one new note per capture in `Inbox/` at the vault root,
creating the folder on first use. The note is named
`YYYY-MM-DD HHmm <first words>.md` from the first line of the text, with
characters that are invalid in file names or break wikilinks removed and the
words cut to about 40 characters. An empty first line gives the time alone,
and a taken name gets a ` 2`, ` 3`, … suffix. The note holds a `created:`
frontmatter timestamp (local ISO 8601) followed by the text exactly as given,
plus a newline when the text does not already end with one.
Like `append`, an omitted text argument or `-` reads standard input; empty
text is rejected. The command prints the new note's path, which suits Raycast
script commands or a macOS Shortcuts **Run Shell Script** action. In the app,
**Quick capture** (`⌘⇧I`) writes the same kind of note.
For a system-wide shortcut and the native macOS Share menu, see
[Desktop Capture](desktop-capture.md).

`search` prints matching filesystem paths using the vault's existing search
behavior, which may include non-Markdown files. `links` prints resolved local
Markdown targets, and `backlinks` prints source paths that link to the requested note.
An explicit wikilink path must match its folder. Only bare names can fall back
to a basename or alias. Relative wikilinks and Markdown paths resolve from the
referring note. Results reflect the saved files on disk. `links` and `backlinks` use the current directory as the vault when
`--vault` is omitted. Remote URLs are never fetched. Hidden folders and
symlinks are excluded from note scans. Link indexing is bounded to 16 MiB of
note content.

`--help` lists the commands and `--version` prints the application version.
Bare paths and multiple paths retain the legacy behavior of opening them in
the app. Use `rista -- open` to open a path whose name is also a command.

Open a downloaded [web clip](web-clipper.md) with
`rista ~/Downloads/your-file.ristaclip`. This brings up the review dialog in
the running app or restores your session first. The command hands off a
local file path. You choose the vault and confirm the write in the dialog.

## Automation contract

Use `rista --json <command> …` for any headless command. Put the flag first.
Paths and arguments are local. Quote paths with spaces, pass UTF-8 text,
and use an absolute vault path in launchers. Relative vault paths start in
the caller's working directory. The active window never selects a vault.
Only `links` and `backlinks` have an implicit vault. An explicitly empty
vault path is rejected. Pass `.` to select the current directory.

| Commands | Effect | JSON results |
| --- | --- | --- |
| `search`, `links`, `backlinks` | Read saved files | Absolute path strings |
| `query` | Read matching Markdown notes | Objects with `path`, `revision`, `properties`, `tags` |
| `tasks` | Read open Markdown checkboxes | Objects with `path`, `line`, `revision`, `text`, `due`, `priority`, `repeat`, `reminder` |
| `new`, `daily`, `append`, `inbox`, `task`, `template` | Write without prompting, or reuse an existing daily note | One absolute path string in the array |
| `open`, bare paths, URLs | Launch or activate the app | No JSON mode |

On success, exit status **0** and one UTF-8 JSON object on stdout, such as
`{"version":1,"results":[]}` for no matches. On failure stdout is empty.
Read one object on stderr, for example
`{"version":1,"error":{"code":"usage","message":"…"}}`.
Status **2** (`usage`) means invalid arguments, including a bad line,
plan or missing revision. Status **1** (`operation`) means the command
could not run, including an invalid search expression, missing file, stale
revision, editor conflict or IPC error. Messages follow the app language.
Branch on the status and code. Without `--json`, output stays line-oriented.

### Query notes and edit a saved result

```sh
rista --json query ~/Notes '[status:open] [rank>=2]'
rista --json tasks ~/Notes ferry
rista task ~/Notes "Río plan.md" 6 '2027-01-08 high weekly 09:00' --expect "$task_revision"
rista task ~/Notes "Río plan.md" 6 complete --expect "$fresh_task_revision"
rista template ~/Notes "Río plan.md" Brief --expect "$note_revision"
```

`query` uses [advanced search](advanced-search.md), including property
comparisons, paths, tags and plain text. Results include the parsed
frontmatter as a JSON object and combined inline and frontmatter tags.
`tasks` accepts an optional case-insensitive substring of the path or task
text. Both scan `.md` and `.markdown` files in vault-relative path order.
Tasks within a file follow source order. These scans include template files.
The text output shows matching paths and revisions, plus line and text for
tasks. Use JSON to preserve embedded whitespace and read the other fields.

Copy the exact vault-relative `path` including extension and the opaque
`revision` from one result. For `task`, also pass its 1-based `line`.
A task revision covers that line, the whole saved note, its path and vault.
A template needs a note revision from `query`. Read again after each edit,
move or app upgrade. On a mismatch check the new result before retrying.
Neither edit creates a missing note, follows a note symlink or accepts an
absolute target or a parent traversal. Both save the previous bytes in
local history when changing a note.

* `task` uses the [agenda](task-agenda.md) rules. An ordinary `complete`
  checks the box. A repeating task advances to its next date and stays open.
  A quoted plan sets the complete date, priority, repeat and reminder suffix.
  `clear` removes the suffix. Dates use `YYYY-MM-DD` and times use local
  `HH:MM`. Missing dates and reminders are JSON null. Default priority
  is `normal` and default repeat is `once`. The text includes the suffix
  and any block anchor. Find completed tasks by file with `search` and
  `task-done`.
* `template` expands a file under this vault's configured templates folder.
  It reads `tp.frontmatter` from the destination, adds missing keys while
  keeping existing values and comments, and inserts the body at the end on
  a new line. Check YAML and template tags if merging fails. Use
  `new --template` for creation. Scripts in Markdown never run.

## Runnable local examples

Run from a checkout with Python 3 and a matching Unix build. These examples
use synthetic files and an isolated settings folder. Use a fresh shell for
each pass. The helper leaves the lab in the temporary directory for inspection.

```sh
export RISTA="$PWD/target/debug/rista"
demo=scripts/dev/cli-automation.py
lab=$(python3 "$demo" setup)
export HOME="$lab/Home" CFFIXED_USER_HOME="$lab/Home"
vault="$lab/Field Notes"
```

**Local script.** Select one open project, complete its ferry task, then
read the new note revision and apply the Brief template. The helper's
`check` function also runs the launcher and Alfred examples below and
asserts JSON, exit codes, exact Markdown, stale and missing targets,
malformed input and isolation from the identical note in `Other`.

```sh
python3 "$demo" check "$lab"
```

**Shortcuts or launcher.** Pass text to a **Run Shell Script** action as
standard input. Use absolute executable and vault paths in the action.
The final command accepts the entire input as one capture.

```sh
printf '%s' 'Ask Sølvi about 港' | "$RISTA" --json inbox "$vault" -
```

**Alfred Script Filter.** In a fresh lab, emit Alfred's local `items` JSON.
The [sample adapter](../scripts/dev/cli-automation.py) uses Python's
`urlencode` to build a confirmation URL for each matching task. Connect the
selected item's `arg` to **Open URL** with the scheme registered, or pass the
URL directly to the matching binary for an isolated test. No account, network
or Alfred installation is needed to inspect the JSON.

```sh
python3 "$demo" alfred "$lab"
url=$(python3 "$demo" alfred "$lab" | python3 -c 'import json,sys; print(json.load(sys.stdin)["items"][0]["arg"])')
"$RISTA" "$url"
```

The app asks before completing the task. Cancel to leave the box open.
Confirm to check it and refresh the editor. A reused URL fails the revision
check. Run this example in a separate fresh lab from `check`, since
both use the same open checkbox.

### Repeat with the app running

Start with another fresh lab and the same environment as above. Run the
first line and wait for the note to appear before opening the other vault.

```sh
"$RISTA" open "$vault" "Río plan.md" >"$lab/app.log" 2>&1 &
"$RISTA" open "$lab/Other" "Río plan.md"
python3 "$demo" check "$lab"
"$RISTA" open "$vault" Dirty.md
python3 "$demo" dirty "$lab"
```

For the last command, immediately type continuously at the end of
`Dirty.md` for six seconds so autosave stays pending. Expect both writes
to fail, the editor to retain the typed text and the saved bytes to remain
unchanged during the check. After the typing pause, only your changes
should autosave. In the first vault, check the ferry box and the new
`team: coast` property. The other vault should still show an open checkbox.
For URL checks in each appearance, use Tab to reach the actions, verify the
destination and action labels, and test both cancellation and confirmation.

## URL actions

The app accepts `rista:` URLs using percent-encoded UTF-8 query values:

```text
rista://open?vault=%2FUsers%2Fyou%2FNotes&file=R%C3%ADo%20plan.md
rista://new?vault=%2FUsers%2Fyou%2FNotes&name=Draft%20notes
rista://daily?vault=%2FUsers%2Fyou%2FNotes
rista://append?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md&text=More%20text
rista://inbox?vault=%2FUsers%2Fyou%2FNotes&text=Call%20R%C3%ADo
rista://search?vault=%2FUsers%2Fyou%2FNotes&query=project%20status
rista://query?vault=%2FUsers%2Fyou%2FNotes&query=%5Bstatus%3Aopen%5D
rista://tasks?vault=%2FUsers%2Fyou%2FNotes&query=ferry
rista://task?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md&line=6&action=complete&expect=0123456789abcdef
rista://template?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md&template=Brief&expect=0123456789abcdef
rista://links?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md
rista://backlinks?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md
```

Replace each illustrative `expect` with the current revision from `tasks`
or `query`. Those read actions show results in the vault window. URL
handoff does not return the final result of a dialog. Use a headless
command when a script needs the outcome. Keep private text out of URL
histories and process arguments by using stdin for capture.

URL fields must be unique and known for the selected action; malformed
percent-encoding, credentials, ports, fragments, and non-local vault paths are
rejected. URLs require an absolute vault and are limited to 64 KiB.
All URL writes, including `task` and `template`, require native confirmation
before any file or directory is changed. Cancel is the keyboard default.
Dirty, conflicted, or externally changed open notes are not silently
overwritten. Text that an `append` link adds gets the line endings of the note,
where the command line adds its bytes unchanged.

## Limits and errors

Notes and appended text are limited to 2 MiB. Local IPC requests are limited
to 4 MiB. Link scans are limited to 16 MiB of note content. Invalid paths,
ambiguous wiki links, unreadable notes, unsafe symlink paths, and oversized
input return an error; results are never silently truncated. Read-only
commands use the bytes currently on disk.

The Unix app instance and CLI writers coordinate through a private local
socket and process lock for the same settings profile. Use the same profile
and build as the app. If a running app cannot confirm a forwarded write,
the CLI reports an error and does not retry the disk write. Inspect the
destination after a timeout before attempting another write. File writes refuse
dirty or conflicted editor buffers rather than saving or discarding them.

On Windows, the editor and command-line writers take an exclusive lock for
the current settings profile. Quit Rísta before running a write command or
opening a file or URL from another process. A second launch cannot forward
requests to a running window. Use **Open file** or **Open folder** in that
window instead. Read-only commands still read the saved files.

## Install the command

On macOS, use **Rísta → Install Command-Line Tool** in the packaged app. After
native confirmation, Rísta installs a symlink at `/usr/local/bin/rista`
pointing to the executable inside that app. An existing unrelated file or
symlink is never replaced. If system permissions are required, macOS asks for
administrator authorization only after confirmation. Reinstalling is safe when
the destination already points to this app. A stale symlink left after moving
the app is refused; remove it manually before installing again. Development
executables cannot be installed this way.

The Linux candidate installs `/usr/bin/rista`. The Windows candidate installs
`%LOCALAPPDATA%\Programs\Rista\rista.exe` by default and leaves PATH alone.
See [native desktop checks](native-desktop.md) for installation, optional
`rista:` handling and the limits of the available evidence. Test URL
registration separately from invoking the binary with a URL argument.
