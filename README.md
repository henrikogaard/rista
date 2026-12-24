<p align="center">
  <img src="public/icon.svg" width="128" height="128" alt="Rísta app icon" />
</p>

<h1 align="center">Rísta</h1>
<p align="center"><strong>A quiet place for your notes.</strong></p>
<p align="center">Write in Markdown. Link your notes, plan work and publish from a folder you own.</p>
<p align="center">
  <a href="https://github.com/henrikogaard/rista/releases/latest">Download for macOS (Apple Silicon)</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="public/README.md">Screenshots and artwork</a> ·
  <a href="skills/rista-vault/SKILL.md">Agent skill</a> ·
  <a href="LICENSE">MIT license</a>
</p>

---

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/screenshots/live-dark.webp" />
  <img src="public/screenshots/live-light.webp" alt="The last ferry in Live, with a lighthouse cover, linked places and a recording checklist" />
</picture>

<p align="center"><sub>Coast Journal in Live · <a href="docs/fixtures/Coast%20Journal/Logbook/The%20last%20ferry.md">Read the original Markdown</a> · <a href="docs/rendered-checks.md">Try the sample vault</a></sub></p>

Open a folder of notes or start with a blank page. Rísta saves ordinary
Markdown files that you can open in other editors. Your links, tasks and
properties live in those files. Writing works offline without an account.
The desktop app is built in Rust with GPUI.

## Start writing

- Choose **New note** (`⌘N`) and start typing. Press `⌘S` to choose a new
  filename. Rísta adds `.md` if you omit the extension. Until you save, the
  note lives only in this window. Cancel the picker to keep writing. After
  the first save, autosave and session restore work as usual.
- Choose **Create vault…** (`⌘⇧N`) to make a new folder, **Open vault…**
  (`⌘⇧O`) to use an existing folder or select a recent vault. In a vault,
  `⌘N` opens an empty note and `⌘⇧N` makes a subfolder. If Rísta finds
  compatible Obsidian settings, [review or skip the import](docs/vault-settings-import.md).
- Choose **Open file…** (`⌘O`) for one document. You can also open Markdown
  files from Finder.

The shortcuts here are macOS defaults. The welcome screen shows your current
assignments. **Live** is the default on a fresh install.
In a vault, type `[[` to link another note. Use `⌘P` to jump to a page,
`⌘⇧F` to [search the vault](docs/advanced-search.md) or `⌘K` to find a command.

| Mode | macOS | Use it to |
| --- | --- | --- |
| Live | `⌘1` | Edit a block in place while the surrounding note stays rendered. |
| Source | `⌘2` | Edit the full Markdown, including frontmatter and link definitions. |
| Split | `⌘3` | Write in Source beside a rendered preview of the same note. |
| Preview | `⌘4` | Read the rendered page and follow links. |

## Try Coast Journal

Choose **Create example vault…** on the welcome screen. Rísta creates a
copy of [Coast Journal](docs/fixtures/Coast%20Journal) with eleven notes,
a local lighthouse illustration and a table built from the notes.

1. **Write and read.** Open **Logbook → The last ferry** and press `⌘3`.
   Change “three red boathouses” in the source and watch the preview.
   Undo with `⌘Z`, then press `⌘1` to return to Live.
2. **Find a sound.** Search for `halyards` with `⌘⇧F`. Compare the
   [two matching passages](public/screenshots/search-dark.webp) and open
   **Sound map** to find the recording from Skjærhalden.
3. **See what needs work.** Open **Logbook → Index.base**. The Journal
   table shows **The last ferry** as Draft and **Sound map** as Ready.
   Change a note’s status in its properties and see the table update.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/screenshots/split-dark.webp" />
  <img src="public/screenshots/split-light.webp" alt="Split view shows the Markdown for The last ferry beside its rendered cover, headings and links" />
</picture>

## Bring an existing vault

Rísta opens a folder of Markdown directly. To try an Obsidian vault, open a
fully downloaded copy and run **Check vault compatibility** from `⌘K`.
The result opens on the **Maintenance** page. Review unresolved links, queries
and plugin-specific content before choosing which
[settings to import](docs/vault-settings-import.md).

The optional [Rísta Vault skill](skills/rista-vault/SKILL.md) helps an agent
assess a folder, restyle a copy or write new notes. Copy the whole
[`rista-vault` folder](skills/rista-vault) into your agent’s skills directory
(for Codex, `~/.codex/skills/`). For an assessment, try this prompt.

> Use $rista-vault to assess my Obsidian vault without changing any files.
> Show me one folder that would benefit from a native dashboard, which
> queries need review, and a before-and-after example in my writing style.

To try the read-only inventory from this checkout, run the command below.
It finds eleven notes and six open tasks without printing filenames or note text.

```sh
python3 -B skills/rista-vault/scripts/assess.py "docs/fixtures/Coast Journal"
```

For a hands-on example, copy [Harbour](skills/rista-vault/assets/Harbour)
into a test vault. Open the folder to see two pinned notes. Open
**Sessions.base** to see those same notes as a table.

## Why Rísta

- **Your files, always.** Notes are plain `.md` files, properties are YAML
  frontmatter, images sit next to your notes. No database, no lock-in, no account.
- **Native and quiet.** Compact controls, paired light and dark palettes, and no
  visual noise between you and the page.
- **Organised by folders, not by rules.** Every folder is a living page that shows
  what is inside it — subfolders, pinned notes, tasks, and databases.
- **Reviewable agent edits.** Writes requested through ACP are shown as diffs
  for you to accept or reject. Agent tools may also modify files directly.
- **Private by default.** No cloud sync, no telemetry, no sign-in.

## Features

### Write in Markdown, beautifully

- Switch between Live (`⌘1`), Source (`⌘2`), Split (`⌘3`) and Preview
  (`⌘4`). In Split, the preview can follow your place as you write.
- In Live, click where you want to write. Drag or use Shift and the arrow
  keys to select across paragraphs, headings and lists. Option-click to
  edit a link. Fold a heading or a list item from the arrow beside it.
- Write in several places at once in Source: Option-click adds a caret,
  `⌥⌘↑` and `⌥⌘↓` add one on the line above or below, and Escape returns
  to one.
- Embed a note, a picture, a PDF, a [canvas](docs/canvas.md#a-board-in-a-note)
  or a sound with `![[name]]`.
- Cover images, image embeds, callouts, tables, task lists, and note icons such
  as `:LiInbox:` — all from standard Markdown.
- Code blocks in colour for Bash, CSS, HTML, JavaScript, JSON, Python, Rust,
  TOML, TypeScript and YAML, and formulas typeset offline.
- Hover a link to read how the note begins. Press **⌘F** to find and replace
  from the note's header.
- A [heading rail and outline](docs/ARCHITECTURE.md#section-navigation)
  that follow your place in a note. Rest the pointer on the marks to read
  the headings by name. Press **⌘K** and choose **Focus heading rail** to browse by
  keyboard or **Toggle heading rail** to hide or show it.
- Link and image completion with `[[` and `![[`, and gentle warnings for
  links that point nowhere.
- [Build a static site](docs/static-site.md) from selected notes, check links
  in a local preview and export the reviewed pages to a folder.
- [Export the current note](docs/document-export.md) as a PDF on macOS, a
  standalone HTML page or an editable Word document with local images.
  **Export…** in the note’s **…** menu opens one window for these, the local
  web page and the website.
- Tabs that behave like a code editor's: single-click to preview, double-click or
  start typing to keep it open.
- Autosave, session restore, local page history, and a zen mode for focused
  writing. Combine [sentence focus](docs/sentence-focus.md) with typewriter
  scrolling to keep the current sentence in view as you type.
- [Prose assistance](docs/prose-assistance.md) (`⌘;`) offers optional smart
  punctuation, local grammar suggestions and macOS spelling in Live and Source.
- **Quick capture** (`⌘⇧I`) saves a thought as its own note in `Inbox/`
  without leaving what you are writing; `rista inbox` does the same from the
  terminal, Raycast, or Shortcuts. The **Inbox** page lists captures oldest
  first, each with its first words and the day it was written. Select one to
  open it. **Move to…** updates links and **Move to trash** sends the item to
  the vault trash. Both moves support **Undo**.
- The [local web clipper](docs/web-clipper.md) saves a selection, article,
  image or bookmark. Open the download to review Markdown, source, date and
  images before choosing a vault and saving to Inbox or another folder.
- On macOS, [Desktop Capture](docs/desktop-capture.md) can stay in the menu
  bar after the editor quits. Choose a global shortcut or use **Share → Rísta**
  to review text, a link or an attachment before saving.
- **[Tasks](docs/task-agenda.md)** is a page of its own: today's tasks,
  overdue dates, upcoming work and local reminders, grouped by day. Tick a
  task there to complete it. Use **Edit task due date…** to keep
  a recurring checkbox in its project note, for example
  `- [ ] Review drawings @due(2027-01-08 high weekly 09:00)`.
  Tasks written for Obsidian's Tasks plugin, such as
  `- [ ] Review drawings 🔁 every week 📅 2027-01-08`, are read and changed
  in their own notation.
- **Daily notes** carry yesterday's loose ends forward: **Carry over unfinished
  tasks** lists the open `- [ ]` tasks from the last seven daily notes, copies
  the ones you keep under `## Carried over` in today's note with a link back,
  and marks them `- [x] … (moved to [[today]])` at the source, as one undoable
  step. **Go to date…** opens a day's note. Click a day in the calendar or
  type a date: `2026-11-18`, `next friday`, `3 days ago`, `i morgen`,
  `forrige mandag`.
- **Schedule task…** (`⌘⇧M`) moves the current or selected tasks to a daily
  or weekly note. You can also right-click a task and choose **Move to daily
  or weekly note…**. Pick today, tomorrow, this week, next week or a date.
  Rísta adds the tasks under `## Scheduled` with a link back and marks the
  originals as moved. Undo reverses both changes.

### Folders that feel like pages

![The Logbook gallery with The last ferry and Sound map pinned above three other notes](public/screenshots/gallery-dark.webp)

<p align="center"><sub>Logbook in Gallery view · <a href="public/README.md#capture-record">Screenshot details</a></sub></p>

- Click a folder to open its dashboard: an introduction written in Markdown,
  pinned notes, subfolder cards, notes, databases, and open tasks.
- Switch between **List**, **Cards**, and **Gallery**, search inside the folder,
  filter by tag or status, and sort by name or recent edits.
- Prefer a plain view? **Files** shows a compact Name / Type / Modified / Size table.
- Turn on **Show non-Markdown files** to browse images, PDFs, and other files
  alongside your notes, with previews and *Open in default app*.
- Open **Home** to continue writing, revisit recent notes and favourites,
  or jump to today’s tasks. Choose **Sections** to hide or reorder groups.
  Each folder remembers your view locally. The [shared introduction](docs/folder-pages.md)
  carries the default layout, pins, sort order and filters with your vault.
- The **Maintenance** page gathers broken links, attachments, vault
  compatibility and deleted files. Choose
  [**Browse attachments**](docs/folder-pages.md#browse-attachments) in the
  command palette to filter files, jump to referring notes and review link
  updates before moving or renaming a file. **Unused attachments** opens the
  same list filtered to unreferenced images.

### Notes that connect

- [Import note collections](docs/collection-import.md) from Notion, Bear and
  Apple Notes. Preview local Markdown files, attachments and conflicts before importing.
- Wikilinks, aliases, note embeds, backlinks, outgoing links, and tags.
- A local graph docked beside your note that follows you from page to page,
  plus a full vault graph (`⌘G`) with search, zoom, and drag. A note's dot
  grows with the number of links it has.
- A [customizable sidebar and inspector](docs/workspace-design.md#arrange-panels) with tabs and stacked panels.

### Databases from your own files

- A `.base` file turns notes and their frontmatter into a table, cards, a board,
  a calendar, or a timeline.
- Filters, formulas, relations, and rollups — with every value still living in
  the notes themselves.
- Right-click a view's tab or a column heading to group, sort, filter, choose
  columns or summarise. **Filter** and **+ View** sit above the rows.
- Click a cell to change the value in the note, and click a cell of a table in
  a note to write in it.
- `.canvas` boards stay smooth when zoomed out: below 35% zoom, cards draw as
  flat shapes and edges as straight lines.

### Optional agents

Writing and searching work offline without an account. An adapter you launch
can send attached context to its provider. Check its configuration before
sharing a note.

- Open the Agent panel and choose an adapter. You can draft a message before
  selecting **Start chat**. Review the executable, arguments and working
  directory before confirming. Starting a chat leaves the draft unsent.
  Switching vaults ends the conversation. Returning to a vault in the same
  window restores its unsent draft from memory.
- The file list above your message shows the active note automatically. Remove
  it with **×** or use **+** to attach more files. Enter sends the message and
  file links. Shift-Enter inserts a line break.
- Responses stream in as they are written, with clear steps for each action.
- ACP-requested file writes arrive as a diff you **Accept** or **Reject**.
  Accepted edits to open notes go through the editor, so autosave and conflict
  checks still apply. This review does not cover changes made directly by an
  agent or its tools. **Accept all** and **Reject all** settle several files at
  once, and **Undo agent changes** reverts everything accepted in the last turn
  unless a file changed since.
- The list shows vault-relative paths and file sizes. If a start fails,
  check **Details** when available, then **Try again**.
- Five presets launch ACP adapters: Vibe (`vibe-acp`), Codex (`codex-acp`),
  Claude (`claude-agent-acp`), OpenCode (`opencode acp`), and Grok via OpenCode.
  Install tools separately: Vibe uses `uv tool install mistral-vibe`; Codex
  uses `npm install -g @agentclientprotocol/codex-acp`; Claude uses
  `npm install -g @agentclientprotocol/claude-agent-acp` (Node.js 22+); OpenCode
  and Grok use `npm install -g opencode-ai`. Complete sign-in in each tool
  (`codex login` for Codex; `opencode auth login` for OpenCode). For Grok,
  configure xAI access in OpenCode and choose an advertised `xai/` model.
- Adapters and providers are not bundled. Rísta does not install or authenticate
  them; credentials remain with each tool. On macOS, agent processes receive
  the app PATH plus existing common install directories, not shell startup
  configuration. NVM and other custom shell paths may require an absolute
  executable path in a custom manifest.
- Works with agents that speak the open Agent Client Protocol. Add custom
  agents in a small JSON file.
  See [extensions and agents](docs/extensions.md).

### A real terminal, inside your vault

- A native terminal with independent tabs that look just like your page tabs.
- Right-click any folder → **Open terminal here**.
- Uses your own shell, prompt, and configuration — nothing is rewritten.
- Add your own commands and tool launchers with reloadable JSON extensions,
  then run them on any file or folder from **Run tool here…**.

### Make it yours

- Independent light and dark palettes — Graphite (default), Slate, Fjord, Rose,
  Mono, Gruvbox, Nord, Solarized, and Catppuccin — each with its own accent
  colour.
- **Create theme…** exports the active palette as JSON; edit it, reload, done.
  See [custom palettes](DESIGN.md#custom-palettes).
- Open [Settings](docs/settings.md) (`⌘,`) to adjust appearance, fonts and language.
  Windows remember their own vault, tabs and pane layout. See
  [what travels with a note](#personalise-notes-and-colours).
- Set [writing goals](docs/writing-goals.md) for a note or session. Choose
  which counts to show while writing or in Zen mode.
- [Customize toolbars and the status bar](docs/settings.md#customize-the-toolbars-and-status-bar)
  per window. Turn off **Show developer tools** to hide Agent, Terminal
  and Tools while you write.
- Navigation available in English and Norwegian.

## Get Rísta

[Download the latest release](https://github.com/henrikogaard/rista/releases/latest)
for **Apple Silicon Macs**. The bundle declares macOS 13 as its minimum.
Development builds for 0.8.0 were tested on macOS 27.
Linux and Windows packages are experimental and unsigned. A release names
them in its notes only after their installed checks pass. See the
[Linux and Windows guide](docs/native-desktop.md) to verify, install or build one.

Native [iPhone](docs/iphone.md), [iPad](docs/ipad.md) and
[Android](android/README.md) apps are in development.
[Preview the mobile layouts](public/README.md#mobile-previews).
The macOS download does not include mobile builds or a hosted sync service.

On Linux, Rísta needs a graphical session and a graphics driver with Vulkan
or OpenGL ES. If the first window fails to open, check `vulkaninfo --summary`.
On Debian and Ubuntu, `mesa-vulkan-drivers` includes a software renderer for
machines without a GPU.

A desktop entry lets GNOME and other desktops show Rísta's name and
icon. With `rista` on your `PATH` (desktops read `PATH` at login), install it
for your user:

```bash
install -Dm644 linux/no.ogard.rista.desktop ~/.local/share/applications/no.ogard.rista.desktop
install -Dm644 public/icon.svg ~/.local/share/icons/hicolor/scalable/apps/no.ogard.rista.svg
```

**Updating from v0.1.0–v0.1.2:** quit Rísta and rename the app to `Rista.app` in
Finder before updating, or install the latest DMG and remove the old copy.
Later versions do not need this step.

## Working in a vault

Folder names open live dashboards; the disclosure chevrons expand or collapse
the sidebar independently. Each dashboard lists its immediate folders, notes,
and databases. Enable **Show non-Markdown files** in Settings to include images
and other files, with file-type sorting, read-only text/image previews, and
default-app opening. macOS also offers Quick Look for supported formats such
as PDF. See [other-file previews](docs/folder-pages.md#other-files).
Use Home, breadcrumbs, or Back/Forward to navigate.
An optional `<folder>/<folder>.md` introduction (or `README.md` fallback) supports
Markdown and local images, including frontmatter covers. **Edit shared introduction**
opens the ordinary Markdown file; no separate dashboard format is created.

Use **Arrange panels** in the command palette (⌘K), or **Settings → Panels**, to hide the sidebar calendar,
move Pinned below Notes or put Outline and Links in one tab group. Each vault
remembers its layout. F6 brings back a hidden file tree.
New navigation labels support English and Norwegian through **Navigation language**
in Settings; translation of older app-wide controls is not yet complete.

Single-click a file in the tree to browse in a reusable italic preview tab.
Double-click the file or tab to keep it; editing keeps it automatically.
Cmd-click opens a separate tab. Unsaved, conflicted, and pinned notes are never
replaced by browsing.

### Personalise notes and colours

- Use `:LiInbox:` or `:lucide-inbox:` in headings and prose for bundled note
  icons. Unknown icons stay readable as text; Markdown source stays unchanged.
- Properties start collapsed in Live and Preview. Choose **Expanded** or
  **Hidden** in Settings → **Properties**. The inspector keeps them editable.
- [Style snippets](docs/style-snippets.md) live on this Mac. Turn one on in
  Settings to style multiple notes, or add its filename without `.json` to a note's
  `cssclasses`. The class names travel with the note. Copy the matching
  snippet to each Mac that should use it.
- Vault history and shared dashboard defaults stay with the folder.
  Personal dashboard choices stay on this Mac. A
  [vault settings import](docs/vault-settings-import.md) previews compatible
  preferences and shows which settings will change before you confirm.
- Choose independent light and dark palettes: Graphite (default), Slate, Fjord,
  Rose, Mono, Gruvbox, Nord, Solarized, or Catppuccin.
- **Create theme…** copies the active palette to an editable JSON file.
  Edit the colours, choose **Reload themes**, then select your palette.
  See [custom palette documentation](DESIGN.md#custom-palettes).

Finder’s **Open With → Rísta** also opens `.md` and `.markdown` files.

In a copy of Coast Journal, save this as `Logbook/Evening edit.md`.
The cover and both linked notes are already there. Press `⌘3` to see
the source and preview together.

```markdown
---
cover: coast.svg
description: A cut list for the last boat out of Skjærhalden.
status: Draft
tags: [audio, fieldwork]
---

# Evening edit

The engine fades before the boat leaves the frame. Keep the water
against the hull under the last sentence of [[The last ferry]].

## Next listen

- [ ] Compare take 03 in [[Sound map]] with the harbour recording
- [ ] Leave two seconds of silence before the credits
```

Save this as `Fieldwork.base` in the vault root. It gathers the notes
tagged `fieldwork`, including your new draft.

```yaml
filters:
  and:
    - 'file.ext == "md"'
    - 'file.hasTag("fieldwork")'
views:
  - type: table
    name: Fieldwork
    order:
      - file.name
      - status
```

Open it from the file tree. Rows come from your notes; properties remain in
their frontmatter. To change the view without editing the file, right-click
its tab or a column heading. See [structured reports](docs/structured-reports.md) for
the supported Bases and Dataview syntax, examples and limitations.

### Find and replace in a note

Press `⌘F` in Live, Source, Split, or Preview to search the current note's
Markdown, including folded sections and frontmatter. Use Return and
Shift-Return to move between matches, **Aa** to match case, and Escape
to return to the note. In an editable view, Tab from the search field to
the replacement field and press Return to replace the current match.
**Replace all** changes just this note in one undo step. In Preview,
choose **Replace in Source** to make changes. Use `⌘⇧F` for vault search.

## Keyboard essentials

Use the **Quick switcher** in the sidebar to open files and folders by name
or path. Recent items come first. For notes with the same name, compare the
folder and the first lines of text. When a new note name has no matches,
choose **Create note** in the switcher.

The **Command palette** in the title bar puts actions for the current note
or vault first. Type `>` in either picker to filter commands, or use `#` in
the palette to jump to a heading. Use the arrow keys and Return to pick a
result. Escape clears the query, then dismisses the picker.

Use **Search vault contents** for [full-text search and filters](docs/advanced-search.md).
The search button in either picker carries the query into vault search.
Settings shows the current shortcuts, including vault overrides. An unbound
action stays available from its button or menu.

| Action | macOS defaults |
|---|---|
| New note / Open file / Open folder | `⌘N` / `⌘O` / `⌘⇧O` |
| Save / Save as | `⌘S` / `⌘⇧S` |
| Live / Source / Split / Preview | `⌘1` / `⌘2` / `⌘3` / `⌘4` |
| Find in note / Search vault contents | `⌘F` / `⌘⇧F` |
| Command palette | `⌘K` |
| Quick switcher | `⌘P` |
| Toggle sidebar / Zen mode | `⌘B` / `⌘⇧Enter` |
| Sentence focus / Typewriter mode | `⌥⌘J` / `⌥⌘T` |
| Daily note / Graph | `⌘⇧D` / `⌘G` |
| Quick capture | `⌘⇧I` |
| Schedule task | `⌘⇧M` |
| Settings | `⌘,` |

These are the defaults. Check **Settings → Keyboard shortcuts** for the bindings on
your Mac. The [shortcut registry](src/hotkeys.rs) defines the commands.

## Build from source

On macOS, install a stable [Rust toolchain](https://rustup.rs) and Xcode
Command Line Tools (`xcode-select --install`), then:

```bash
git clone https://github.com/henrikogaard/rista.git
cd rista
cargo run
# Or open a file/folder at launch:
cargo run -- /absolute/path/to/notes
```

`cargo build --release` produces a binary, not an installable app bundle.
See the [release checklist](docs/RELEASE-CHECKLIST.md) for macOS packaging
and Sparkle signing. A normal `cargo run` does not need Sparkle.

Before submitting a change:

```bash
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo test --locked
```

Read [AGENTS.md](AGENTS.md) for code conventions and
[the architecture guide](docs/ARCHITECTURE.md) for the module map.
Run the [Coast Journal walkthrough](docs/rendered-checks.md) for a quick
rendered check and the [manual QA checklist](docs/TEST-CASES.md) for broader changes.

## Storage and safety

Notes, attachments, and `.base` definitions live in your own folder.
Vault history and trash live under `.rista/`. Settings and session state
live in `~/Library/Application Support/no.ogard.rista/settings.json` on macOS.

Rísta checks for external changes before saving and stops on conflicts rather
than silently overwriting them. History is not a backup: keep independent
backups, especially while using an early release.

## License

[MIT](LICENSE) · Copyright (c) 2026 Henrik Øgård.
Dependencies retain their respective licenses.
