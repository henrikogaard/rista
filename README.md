<p align="center">
  <img src="public/icon.svg" width="128" height="128" alt="Rísta app icon" />
</p>

<h1 align="center">Rísta</h1>
<p align="center"><strong>A quiet place for your notes.</strong></p>
<p align="center">A native Markdown workspace for writing, organising, and thinking with your own files.</p>
<p align="center">
  <a href="https://github.com/henrikogaard/rista/releases/latest">Download for macOS</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="DESIGN.md">Design system</a> ·
  <a href="LICENSE">MIT license</a>
</p>

---

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/live-dark.png" />
  <img src="docs/screenshots/live-light.png" alt="The last ferry in Live, with a lighthouse cover, links to island notes, a callout and a task list" />
</picture>

<p align="center"><sub>Coast Journal in Live · <a href="docs/rendered-checks.md">Try the sample vault</a></sub></p>

Open a folder and start writing. Rísta keeps each note in Markdown, follows
links between pages and builds views from the properties in your files.
The native app is written in Rust with GPUI.

## Start writing

- Choose **New note** (`⌘N`) and start typing. Press `⌘S` to choose a new
  filename. Rísta adds `.md` if you omit the extension. Until you save, the
  note lives only in this window. Cancel the picker to keep writing. After
  the first save, autosave and session restore work as usual.
- Choose **Create vault…** (`⌘⇧N`) to make a new folder, **Open vault…**
  (`⌘⇧O`) to use an existing folder or select a recent vault. In a vault,
  `⌘N` offers a note or canvas and `⌘⇧N` makes a subfolder. If Rísta finds
  compatible Obsidian settings, [preview or skip the import](docs/vault-settings-import.md).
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

Choose **Create example vault…** on the welcome screen to put a copy of
[Coast Journal](docs/fixtures/Coast%20Journal) in a new folder. Open
**Logbook → The last ferry**, then press `⌘2` to see how the cover,
links and tasks are written. Press `⌘1` to return to Live.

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
  edit a link.
- Cover images, image embeds, callouts, tables, task lists, and note icons such
  as `:LiInbox:` — all from standard Markdown.
- A [heading rail and outline](docs/ARCHITECTURE.md#section-navigation)
  that follow your place in a note. Press **⌘K** and choose **Focus heading
  rail** to browse by keyboard or **Toggle heading rail** to hide or show it.
- Link and image completion with `[[` and `![[`, and gentle warnings for
  links that point nowhere.
- [Build a static site](docs/static-site.md) from selected notes, check links
  in a local preview and export the reviewed pages to a folder.
- [Export the current note](docs/document-export.md) as a PDF on macOS, a
  standalone HTML page or an editable Word document with local images.
- Tabs that behave like a code editor's: single-click to preview, double-click or
  start typing to keep it open.
- Autosave, session restore, local page history, and a zen mode for focused
  writing. Combine [sentence focus](docs/sentence-focus.md) with typewriter
  scrolling to keep the current sentence in view as you type.
- [Prose assistance](docs/prose-assistance.md) (`⌘;`) offers optional smart
  punctuation, local grammar suggestions and macOS spelling in Live and Source.
- **Quick capture** (`⌘⇧I`) saves a thought as its own note in `Inbox/`
  without leaving what you are writing; `rista inbox` does the same from the
  terminal, Raycast, or Shortcuts. The **Inbox** view lists captures oldest
  first. Select a title to open it. **Move to…** updates links and **Move to trash**
  sends the item to the vault trash. Both moves support **Undo**.
- The [local web clipper](docs/web-clipper.md) saves a selection, article,
  image or bookmark. Open the download to review Markdown, source, date and
  images before choosing a vault and saving to Inbox or another folder.
- On macOS, [Desktop Capture](docs/desktop-capture.md) can stay in the menu
  bar after the editor quits. Choose a global shortcut or use **Share → Rísta**
  to review text, a link or an attachment before saving.
- **[Task agenda](docs/task-agenda.md)** shows today's tasks, overdue dates,
  upcoming work and local reminders. Use **Edit task due date…** to keep
  a recurring checkbox in its project note, for example
  `- [ ] Review drawings @due(2027-01-08 high weekly 09:00)`.
- **Daily notes** carry yesterday's loose ends forward: **Carry over unfinished
  tasks** lists the open `- [ ]` tasks from the last seven daily notes, copies
  the ones you keep under `## Carried over` in today's note with a link back,
  and marks them `- [x] … (moved to [[today]])` at the source, as one undoable
  step. **Go to date…** opens a day's note from a typed date: `2026-11-18`,
  `next friday`, `3 days ago`, `i morgen`, `forrige mandag`.
- **Schedule task…** (`⌘⇧M`) moves the current or selected tasks to a daily
  or weekly note. You can also right-click a task and choose **Move to daily
  or weekly note…**. Pick today, tomorrow, this week, next week or a date.
  Rísta adds the tasks under `## Scheduled` with a link back and marks the
  originals as moved. Undo reverses both changes.

### Folders that feel like pages

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/folder-dashboard-dark.png" />
  <img src="docs/screenshots/folder-dashboard-light.png" alt="Logbook dashboard with two pinned notes, three other entries, the Index database and open tasks" />
</picture>

<p align="center"><sub>Logbook in Cards view · <a href="docs/rendered-checks.md#screenshot-record">Screenshot details</a></sub></p>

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
- Choose [**Browse attachments…**](docs/folder-pages.md#browse-attachments)
  in the command palette to filter files, jump to referring notes and review
  link updates before moving or renaming a file. **Unused attachments…**
  opens the same browser filtered to unreferenced images.

### Notes that connect

- [Import note collections](docs/collection-import.md) from Notion, Bear and
  Apple Notes. Preview local Markdown files, attachments and conflicts before importing.
- Wikilinks, aliases, note embeds, backlinks, outgoing links, and tags.
- A local graph docked beside your note that follows you from page to page,
  plus a full vault graph (`⌘G`) with search, zoom, and drag.
- A [customizable sidebar and inspector](docs/workspace-design.md#arrange-panels) with tabs and stacked panels.

### Databases from your own files

- A `.base` file turns notes and their frontmatter into a table, cards, a board,
  a calendar, or a timeline.
- Filters, formulas, relations, and rollups — with every value still living in
  the notes themselves.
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
  then run them on any file or folder from **Tools here…**.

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
The 0.4.0 release candidate was tested on macOS 27. Other macOS versions,
Linux and Windows have separate [build, installation and verification instructions](docs/native-desktop.md).

On Linux, Rísta needs a graphical session and a Vulkan driver. If the first
window fails to open, check `vulkaninfo --summary`. On Debian and Ubuntu,
`mesa-vulkan-drivers` includes a software renderer for machines without a GPU.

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
Markdown and local images, including frontmatter covers. **Customize page**
opens the ordinary Markdown file; no separate dashboard format is created.

Use **Arrange panels** in the command palette (⌘K) to hide the sidebar calendar,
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

Use **Split** (`⌘3`) to see how a note renders. With `cover.jpg` next to
your note, try:

```markdown
---
title: Field notes
cover: cover.jpg
banner_y: 50
status: Draft
---

# A little room to think

Ideas become clearer when you write them down.

> [!note] Keep it simple
> Start with one page, then connect it to [[Tomorrow]].

![A detail worth remembering](cover.jpg)
```

For a small database, create `Notes.base` inside your vault:

```yaml
filters:
  and:
    - 'file.ext == "md"'
views:
  - type: table
    name: Notes
    order:
      - file.name
      - status
```

Open it from the file tree. Rows come from your notes; properties remain in
their frontmatter. See [structured reports](docs/structured-reports.md) for
the supported Bases and Dataview syntax, examples and limitations.

### Find and replace in a note

Press `⌘F` in Live, Source, Split, or Preview to search the current note's
Markdown, including folded sections and frontmatter. Use Return and
Shift-Return to move between matches, **Aa** to match case, and Escape
to return to the note. In an editable view, Tab from the search field to
the replacement field and press Return to replace the current match.
**Replace all** changes just this note in one undo step. In Preview,
choose **Edit in Source** to make changes. Use `⌘⇧F` for vault search.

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
