# Architecture

Rísta is a Rust 2021 desktop binary built with GPUI through `gpui-kit` 0.7.
The macOS package also includes the optional [Desktop Capture](desktop-capture.md)
helper and Share extension. The [release history](../CHANGELOG.md) records the introduction of Live in
0.4.0. Earlier renderer designs live in the [archive](archive/pre-gpui/README.md).

## Runtime map

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Bootstraps the app, themes, menus, key bindings, application-level file URLs, and workspace recreation after the last window closes. |
| `macos/capture/`, `src/cli/desktop.rs` | The sandboxed Share extension passes one draft to the native panel. Only Save invokes the bundled executable with `--desktop-capture` and bounded JSON on stdin. The CLI lock and socket coordinate with open editors. |
| `src/web_clip.rs`, `src/web_clip_panel.rs` | Review a local [web clip](web-clipper.md) before saving notes or attachments. |
| `src/windows.rs`, `src/windows/settings_window.rs`, `src/editor_layout.rs` | Window creation and session restore, the Settings window that hangs on a workspace's record, split tree, tab groups, selected tab and view mode per group. |
| `src/app.rs` | Workspace destinations, active pane, focus, dialogs, palette and action routing. |
| `src/actions.rs`, `src/hotkeys.rs` | Action types, command IDs, default shortcuts, keymap overrides and conflict checks. |
| `src/workspace_design.rs`, `src/dialogs.rs`, `src/menus.rs`, `src/date_field.rs`, `src/workspace_menus.rs` | Shared spacing and type sizes, the dialog frame, prompts and rows, menu rows with icons and shortcuts, the typed-or-clicked date field, and the workspace's file, tab, notes and vault menus. |
| `src/writing.rs`, `src/writing_goals.rs` | Source counts, active editor selection, local targets by path and per-tab session baselines. |
| `src/toolbar_layout.rs`, `src/toolbars.rs`, `src/settings_panel/toolbars.rs` | Ordered pins per window, developer tool visibility, toolbar controls and document status. |
| `src/document.rs` | Editor state, dirty baseline, save/conflict handling, autosave, and preview synchronization. |
| `src/live_editor.rs` | Markdown blocks, focused block editor, folds and the floating selection toolbar. A fold is the line number of a heading or of a list item: a heading hides its section, an item hides the items nested under it (`fold_end`). |
| `src/search.rs`, `src/search_query.rs`, `src/search_service.rs` | Vault search UI, query parsing, matching and replacement plans. |
| `src/canvas.rs`, `src/canvas_view.rs`, `src/canvas_history.rs` | Loss-preserving JSON Canvas model, native board interaction, and per-document Canvas history. |
| `src/vault.rs` | Vault indexing and the filesystem watcher; note and image indexes include cached wikilink aliases. |
| `src/folder.rs`, `src/folder_dashboard.rs`, `src/folder_personal.rs` | Direct-child filesystem snapshots, folder introductions, dashboard rendering and breadcrumbs. `folder_dashboard.rs` also holds the page a tool is shown on. |
| `src/agenda.rs`, `src/vault_care.rs`, `src/inbox_panel.rs` | The Tasks page, the Maintenance page with its four parts, and the Inbox page. |
| `src/panel_layout.rs`, `src/panel_navigation.rs` | Stable panel identities, sidebar order, inspector groups, resizing and keyboard controls. `panel_layout.rs` owns the moves the Panels page offers: joining a section as a tab, taking a section of its own, and the single step an arrow takes between them. A move never switches a hidden panel on. |
| `src/attachments.rs`, `src/attachment_browser.rs` | Background inventory of saved files, filters, preview and reference navigation. The browser is a part of the Maintenance page. It coalesces watcher refreshes and renders visible file rows. |
| `src/vault_move.rs` | Shared reference resolution and move planning. Reviewed attachment moves recheck the plan, source stamp and open editors before applying the explorer transaction and recording undo. |
| `src/extensions.rs`, `src/tools_panel.rs` | Bounded declarative JSON manifests, command registration, and per-launch process confirmation. Tools have no window of their own: `tools_panel.rs` lists them in the command palette's picker and in a menu of the terminal panel, and both end in the same confirmation. |
| `src/terminal_session.rs`, `src/terminal.rs` | Portable PTY lifecycle, bounded VT screen/scrollback, and native terminal input/rendering. |
| `src/preview.rs` | Markdown preview and its `MarkdownPlugin` processing pipeline. |
| `src/export_ui.rs`, `src/export.rs`, `src/export/`, `src/pdf_export_macos.rs` | [Document export](document-export.md) from a single editor snapshot, local image handling, WordprocessingML packaging and macOS printing. `export_ui.rs` owns the row of kinds that the note, web page and website dialogs share, so they read as one Export window. |
| `src/bases.rs`, `src/bases/` | YAML Bases, shared [report validation](structured-reports.md), native Dataview list, table and task previews, relations and rollups. `menus.rs` builds the menus of a view's tab, a column heading and the toolbar, and names file fields and filters in words. `cell_edit.rs` turns a table cell into a field: it reads the raw value from the note, picks the field from the property's type, and writes through the workspace so an open note takes the change in its editor. `filter_builder.rs` is the Filter popover, and `view_tabs.rs` measures the toolbar and decides which view tabs fit, which go under **N more** and when the search field gets its own line. |
| `src/table_edit.rs`, `src/table_ui.rs` | A Markdown table edited in Live. `table_edit.rs` is the text side: it adds, moves and removes rows and columns of the table's lines and realigns them. `table_ui.rs` owns the cell field, the keys that move between cells and the row and column menu. The table plugin in `preview.rs` has no state and cannot read the workspace while it draws, so the cell being edited is a global it looks up by window. |
| `src/collection_import.rs`, `src/collection_import/` | Preview and import [local note collections](collection-import.md). |
| `src/site_ui.rs`, `src/site.rs`, `src/site/destination.rs` | [Static site export](static-site.md) freezes a selection of saved notes, shares the publication renderer and checks a private receipt before updating local pages. |
| `src/template_dialog.rs`, `src/template_workflows.rs`, `src/templater.rs` | [Template previews](template-workflows.md), per-vault folder and periodic rules, and supported substitutions. |
| `src/properties.rs` | Frontmatter properties. |
| `src/history.rs` | Vault-local history under `.rista/history` and trash. |
| `src/graph.rs` | Note and link graph. Its options popover writes the colour mode, the local depth and what the map leaves out (`graph_hidden`) through the workspace, so they are preferences like the ones in Settings and follow the vault's scope. The view observes the settings and settles again when a filter changes. |
| `src/image_view.rs` | A picture opened as a file: fit, zoom stops and actual size, and the previous and next picture in its folder. The workspace keeps the size, the zoom and the measured pane for each tab, so one picture can be open in two panes. It reads the folder once and again when files change, and lets a step take over the tab it started in. The zoom actions go to the picture when one is in view. |
| `src/slash.rs`, `src/completion_menu.rs` | What to suggest after `/`, `[[`, `#` and `:`, and the menu that shows it. The editor's completion provider hands its rows to Rísta's own menu and answers the editor with none, so the library's menu never opens. The workspace root gives Return, Tab, the arrows and Escape to an open menu first. |
| `src/toast.rs` | The message card above the status bar: a note that leaves by itself, a problem that stays, an offer that waits for an answer, and one optional action. |
| `src/media.rs` | Sound and video named in an embed: which files they are, and the player a sound gets in a note. |
| `src/emoji.rs` | Emoji support. |
| `src/decorations.rs` | Editor decorations. |
| `src/settings.rs`, `src/settings_panel.rs`, `src/scoped_preferences.rs` | App defaults, vault overrides, saved window state and the Settings window. `settings_panel/catalog.rs` lists every page and search entry, `settings_panel/navigation.rs` draws the categories, search and scope selector, and `settings_panel/fields.rs` saves text that is still being typed. Typography, vault preferences, transfer, presets, saved layouts, panels, plugins and the theme gallery are pages of that window. |
| `src/vault_check.rs`, `src/vault_settings_import.rs`, `src/migration_panel.rs` | [Compatibility checks and import](vault-settings-import.md) for existing vaults. `migration_panel.rs` is the Compatibility part of the Maintenance page: the check, and below it the settings a vault brought along, chosen and imported in place. |
| `src/theme.rs`, `src/style_snippets.rs` | Built-in and custom palettes, global snippets and per-note style resolution. |

## From a shortcut to a saved note

1. `main.rs` installs menus and initializes the [shortcut registry](../src/hotkeys.rs)
   with the internal focus-context bindings. The registry applies user overrides.
   The active workspace handles view actions such as `ViewSplit` and routes
   palette commands to the current pane or document.
2. Each editor group in `EditorLayout` owns a mode. Live projects Markdown
   blocks from the document and writes edits back to the underlying editor.
   Source edits that buffer directly. Split pairs Source with a synchronized
   rendering of the same buffer. Preview displays the rendered page. Splitting
   the workspace into two independent groups is a separate layout operation.
3. For a saved file the document tracks the last bytes read or written.
   Edits schedule preview updates and a save after 800 ms. Explicit save and
   lifecycle flushes use the [conflict guard](#save-and-conflict-behavior).
   Live and Source share an [undo history](#live-editing) for edits to the
   same document.

## Persistence boundaries

| Scope | Storage and examples |
| --- | --- |
| App | On macOS, `~/Library/Application Support/no.ogard.rista/` contains `settings.json`, `keymap.json`, `themes/` and `snippets/`. Language applies across vaults. Each vault can override the app defaults for appearance and shortcuts. See [import scope](vault-settings-import.md#scope). |
| Window and pane | Window sessions in `settings.json` retain vault, tabs, active folder, sidebar and inspector. The editor layout records pane groups and modes. See `LOCAL_FIELDS` in [windows.rs](../src/windows.rs). |
| Vault | Markdown, attachments, `.base` and `.canvas` files stay in the selected folder. Vault history and trash use `.rista/`. The introduction’s frontmatter supplies shared dashboard defaults. Personal dashboard choices stay in `Settings.homes` on this device. |
| Note | Properties, links and `cssclasses` travel with the Markdown. The matching snippet files belong to the app configuration. [Snippet resolution](style-snippets.md) applies enabled global snippets before note classes. |

## Files and workspace lifecycle

Settings opens in a window of its own, one per workspace. `WindowRecord`
holds it, so it draws with its workspace's theme and closes with it. It is
no session: nothing about it is saved, its place is remembered until the app
quits, and it never opens at launch. A page there holds the Settings window
and must reach the workspace through `in_workspace`, because an editor
changed through another window loses its place. For the same reason the
workspace and the notes listen with `subscribe_here` and `observe_here`,
which keep a callback in the window it was made for. Pages may read
`Workspace`, `Vault` and `Document` as they draw, but never an editor.
Before the vault, the scope or the window goes, text that is still being
typed is saved where it was typed.

Panel edits leave the editor tree mounted. Each window session and saved
workspace carries `panel_layout`, panel sizes, disclosure states and the
property display choice. The window manager also keeps the latest panel
settings per canonical vault path in `vault_panels`. Opening another vault
restores that subset without loading a tab list from it. Only the active
panel in each visible group renders. The graph and agent keep their existing
views. Selecting an agent tab does not launch a process.

Users can open a vault with **⌘⇧O** or a standalone Markdown file with **⌘O**. The app registers `.md` and `.markdown` documents for native opening. A `.ristaclip` document opens a review dialog. Application-level URL handling accepts file-open events, and Finder/Dock reopen events recreate a workspace after the final window has closed; no recovery click is required. When a note or a link is what starts the app, the saved windows are restored first and it opens among them. A folder is opened instead of them. Saved tabs whose files are not there wait in the session for up to ten starts (`WaitingTabs` in [saved_workspaces.rs](../src/saved_workspaces.rs)), so a start without the vault's disk does not empty it.

A vault watcher observes filesystem changes and waits before it reads: 100 ms when the events so far are one indexed file written in place, and 250 ms when a file was added, removed or renamed or several files changed at once. Watcher bursts route by path: content edits refresh only the touched notes through a per-note stamp cache (mtime + size) that also feeds the tag, task, alias, and backlink indexes, while new, removed, or renamed files trigger a full tree and index rebuild. The standalone-document poll runs every 500 ms but invalidates only when the observed file metadata changes; it does not force an unconditional full content read or render each interval.

The [task agenda](task-agenda.md) reads the same open-task index.
`src/task_plan.rs` parses the Markdown suffix and computes the next date. It
also reads the run of Tasks plugin fields that ends a line, as emoji or as
Dataview fields, and writes a changed plan back in the notation the line
uses. A tick goes through `tick_edit`, which adds or removes the done date in
the same edit as the mark.
`src/agenda.rs` derives in-app reminders from local time and validates the
source line against the active editor before an undoable edit. There is no
persisted reminder queue or operating-system notification registration.

Folder dashboards are workspace destinations, not document tabs. They
participate in navigation history and restore from `active_folder`; open document
buffers remain intact while a folder is active. The Tasks and Maintenance pages
use the same place: `FolderPage.tool` holds the view to show and its focus
handle, and `Workspace::open_tool_page` puts it there. A tool page is not
saved as `active_folder`, so the window reopens on the note behind it. A
change made on the Tasks page opens the task's note behind the page, where
it can be undone, and the row is hidden until the index has read the note.
The Maintenance page creates each part when it is first shown and reads
links only when that part is asked for. While the page is off screen a file
change only marks the attachments and the trash as stale, and they are read
again when the page returns. Tool pages are not entries in the navigation
history: Back leaves one for the note the reader came from. The filesystem snapshot refreshes
after watcher-driven document reloads. Introductions prefer an open note buffer,
otherwise read `<folder>.md` or `README.md` from disk. Tree disclosure never opens
a page, and opening a page never reveals/expands its tree ancestors.

The introduction’s `dashboard` frontmatter supplies shared defaults, pins, sort
and filters. `Settings.homes` stores recent note paths per vault and personal
layout, file sort and section choices per folder. The dashboard checks paths
against the vault index and reads daily tasks from the existing note cache.
The local extension API registers tool commands without rebuilding; process
execution requires explicit confirmation and is not sandboxed. See
[folder pages](folder-pages.md) and [extensions](extensions.md) for schemas and limits.

## Save and conflict behavior

Without a vault, **New note** opens an ordinary document with an empty path
and no disk baseline. It stays out of file polling, autosave and session
restore until a successful first save. Both Save and Save As write the bytes
to a temporary file beside the destination, then use a hard link to create
the final name without replacing an existing file. Cancellation or failure,
including on a volume without hard links, leaves the editor intact.
The [welcome view](../src/welcome.rs) creates blank and example vaults only
in new directories and routes them through the normal vault opener. A folder
dropped on it goes the same way. Settings keep the time each recent vault was
last opened beside the list, and forget it when the vault leaves the list.

Documents keep a byte baseline for the last observed on-disk content. Before writing, save compares current bytes with that baseline and rejects an external edit or deletion, including a same-length edit. Dirty-document lifecycle flushes abort when a save fails.

Saves stage and flush complete bytes, check the original again, then rename.
Another writer can still intervene between the check and rename. The
[external file recovery guide](external-file-recovery.md) covers provider
placement, placeholders, move detection, local drafts, comparison, history
and the two-client verification procedure.

## Preview and structured notes

The preview pipeline supports headings, local images, covers, callouts,
wiki-note transclusion, Base embeds and a subset of math notation. An
embedded board is drawn by `BoardSketch` in `src/canvas_view.rs` from the
level-of-detail plan the board itself uses when zoomed out, kept per file
until the file or the theme changes. `src/media.rs` plays an embedded sound
through AppKit's `NSSound` on macOS, one player per file, and shows a video
as a row that opens the system player. Base views
can relate or roll up note properties. Preview and the [compatibility
check](vault-settings-import.md#check-compatibility) share [validation for
Base views and Dataview queries](structured-reports.md).

### Live editing

Live and Source share the document editor's UTF-8 selection and native undo
transactions. `src/live_editor/prose.rs` maps painted text runs to Markdown
offsets. `src/live_editor/selection.rs` projects one block or the complete span
of a selection into the focused editor. A selection across blocks includes the
original Markdown between its endpoints. Rich embeds and tables retain their
preview plugins and block editing controls. `src/live_editor/caret.rs` keeps
the caret off the signs of a block that opens, such as the fences of a code
block.

A change the app makes away from the caret, such as a new name for a tag, goes
through `Document::replace_ranges`, or `rewrite` when only the new text is
known. Both leave the caret and the selection with their words.

The editor component writes the end of a bracket or a quote, in Source, Live
and board cards alike. `src/pairs.rs` says which signs and where.
`Document::pair_edit` adds what the component does not do in Source: a sign
typed on a selection goes around it.

`src/document/edit.rs` applies the changed bytes to the document and remembers
selection adjustments for structural edits. Undo and redo travel through the
same editor and file-conflict checks in both modes. The workspace routes
commands and manages focus.

Run `python3 scripts/dev/live-selection.py SPACE /path/to/rista` with Cua Spaces
and a dedicated macOS test desktop. The binary path is on the test machine.
The script creates a temporary profile and synthetic note, checks saved
Markdown, and prints the capture directory for checking the visible selection.

### Prose assistance

`src/prose_review.rs` handles typed punctuation and explicit note review.
`src/prose.rs` contains the opt-in rules. They share the Markdown spans in
`src/spellcheck.rs`, which exclude metadata, code, math and link targets.
Each substitution follows literal input in the document's native history.
Review works on a snapshot and checks the document identity, content revision
and UTF-8 source before applying an edit. Grammar runs locally. Only extracted
words go to the existing macOS spelling service, in batches of up to 128 for
review. See [Prose assistance](prose-assistance.md) for limits.

### Section navigation

Live and Preview reserve a separate strip for notes with at least two
headings. Scroll the strip to reach every heading. Shorter marks indicate
deeper headings and a thicker mark identifies the current section. Rest the
pointer on the strip to list the headings by name beside it, indented by
level, with the current one filled. The list waits a moment, so a pointer
that only crosses the strip opens nothing. Click a name or a mark to go
there. Assistive
technology reads each mark's title, level and source line. A note can start
with a preamble before the first section.

In **⌘K**, choose **Focus heading rail** (*Fokuser på overskriftslisten*).
Use ↑/↓, Home or End, then Return or Space to jump. Escape returns to the
note. **Toggle heading rail** (*Vis eller skjul overskriftslisten*) saves
`show_heading_rail` in app settings. Focusing a hidden rail shows it again.
The inspector outline, which **Show outline** opens, and the palette’s heading
results use the same destinations. Back and Forward revisit sections in the
pane’s current mode.

`src/sections.rs` indexes headings once per open document revision and
identifies destinations by source line, including repeated names. Live uses
the laid-out rows in `src/live_editor/sections.rs`. A jump opens folded
ancestors. Back restores the prior selection, scroll offset and folds in
unchanged Live text. After edits, history uses heading order to avoid stale
byte offsets. Inserting, removing or reordering headings can change which
section occupies a saved position.

### Moving tabs between windows

**Move to New Window** / **Flytt til nytt vindu** is available from the tab context menu, command palette and File menu. It saves pending edits with the normal conflict guard, opens the saved document in a new window, and removes the original tab only after the destination loads matching content. Save failures, conflicts or a destination mismatch keep the original tab. The last source tab may move without closing its window; an empty split pane collapses normally.

The destination inherits the source vault, pane mode, pin state and caret. Other tabs and windows are left in place. **Open in New Window** continues to keep both copies open. A move reopens the saved document rather than transferring a window-bound editor: prior Undo/Redo history, selection range and scroll position do not transfer. Subsequent edits have normal Undo/Redo. Both resulting window sessions participate in normal session restore.

### Image sizing

Rendered images in a document's Preview or Split pane have a corner handle.
Dragging preserves the displayed aspect ratio; hold Shift to change width and
height independently. Double-click the handle to remove explicit dimensions;
Escape cancels a drag. A completed drag writes one `|widthxheight` suffix in the
original wiki embed or Markdown image label, preserving its target and title.
For example, `![[photo.png]]` becomes `![[photo.png|320x180]]`, and
`![Caption](photo.png)` becomes `![Caption|320x180](photo.png)`.

The drag updates only the rendered preview until release, then uses one normal
editor replacement for Undo/Redo, autosave and conflict protection. Exact source
spans distinguish repeated images. A changed document revision or conflict
cancels the edit instead of applying stale offsets. Generated, nested and
transcluded previews remain read-only; source syntax can still size those
images. Image files themselves are never modified.

## Platform and release scope

The bundle declares macOS 13 as its minimum. The [rendered checks](rendered-checks.md)
exercise development builds on Apple Silicon with macOS 27.
Signed packages and updates have a separate
[release checklist](RELEASE-CHECKLIST.md). The [Linux and Windows checks](native-desktop.md)
cover native builds and CLI operations. Current package installation,
graphical launch and keyboard mappings still need desktop verification.
