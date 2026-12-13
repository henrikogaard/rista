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

## URL actions

The app accepts `rista:` URLs using percent-encoded UTF-8 query values:

```text
rista://open?vault=%2FUsers%2Fyou%2FNotes&file=R%C3%ADo%20plan.md
rista://new?vault=%2FUsers%2Fyou%2FNotes&name=Draft%20notes
rista://daily?vault=%2FUsers%2Fyou%2FNotes
rista://append?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md&text=More%20text
rista://inbox?vault=%2FUsers%2Fyou%2FNotes&text=Call%20R%C3%ADo
rista://search?vault=%2FUsers%2Fyou%2FNotes&query=project%20status
rista://links?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md
rista://backlinks?vault=%2FUsers%2Fyou%2FNotes&file=Draft.md
```

URL fields must be unique and known for the selected action; malformed
percent-encoding, credentials, ports, fragments, and non-local vault paths are
rejected. URL writes (`new`, `daily`, `append`, and `inbox`) require native confirmation
before any file or directory is changed. Cancel is the keyboard default.
Dirty, conflicted, or externally changed open notes are not silently
overwritten.

## Limits and errors

Notes and appended text are limited to 2 MiB. Local IPC requests are limited
to 4 MiB. Link scans are limited to 16 MiB of note content. Invalid paths,
ambiguous wiki links, unreadable notes, unsafe symlink paths, and oversized
input return an error; results are never silently truncated. Read-only
commands use the bytes currently on disk.

The Unix app instance and CLI writers coordinate through a private local
socket and process lock. If a running app cannot confirm a forwarded write,
the CLI reports an error and does not retry the disk write. File writes refuse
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
