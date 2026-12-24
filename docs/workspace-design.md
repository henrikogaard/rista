# Workspace density

Open **Settings → Workspace → Workspace density**. Choose **Compact** for
more lines on screen, **Comfortable** for a little more separation or
**Spacious** for the largest controls and margins. You can tab to a choice,
press Space to select it and press Escape to close Settings. The workspace
beside [Settings](settings.md#beside-the-note) changes as you choose.

Choose **This vault** to change density for the open vault or **App defaults**
for windows that inherit it. **Use app value** restores inheritance.
Changing density keeps the note text size, interface size, readable width,
palettes and style snippets you chose. Older profiles and unrecognized
density names open in Compact. The choice adds nothing to the Markdown or
its frontmatter.

## Work in a small window

When the inspector, Split mode or side-by-side editors need room, the
sidebar temporarily folds away. Press ⌘B to show it or F6 to focus your
files. When there is room again, the saved layout returns. In a short window,
the current month shows this week. Select the month name to expand it.
When Pinned is empty, open the **…** menu beside Notes and choose
**Bookmark actions** to add the first bookmark.

Use the document **…** menu for actions that do not fit beside the note
title. Your pinned actions keep their order. **Backlinks** opens the
same inspector section from the toolbar and the command palette.
The disclosure below the note lets you read the list in place.

## Arrange panels

Press ⌘K, search for **Arrange panels** (**Ordne paneler**) and press Return.
This opens the **Panels** page of [Settings](settings.md). You can also
choose **Arrange panels…** in the **…** menu beside Notes or use the sliders
beside the inspector heading.
Tab and Shift-Tab move between controls. Space activates the focused control.
Changes take effect immediately in the workspace beside Settings. Escape
closes Settings.

- **Sidebar** controls Navigation (the workspace shortcuts), Pinned, Notes
  and Calendar. Drag a row by its name onto another to reorder it. In
  either panel list, hover over a row or press Tab to reveal the arrows
  that move it.
  Turn the switch at the end of a row off to hide a section and on to
  restore it. **Show sidebar** and **Show inspector** do the same for a
  whole side. F6 reveals
  and focuses Notes even when the sidebar is closed. Folder icons are
  neutral until you turn on folder colours. Icons, colours and file tree density can differ from the rest of the workspace.
- **Inspector** lists Properties, Outline, Links, Tasks, Tags, Local graph
  and, when developer tools are visible, Agent. **Links** includes linked
  mentions and outgoing links.
  Each box in the list is one section of the inspector, and the panels in
  a box are its tabs. Drop a panel on another to make it a tab of that
  section, or between two boxes to give it a section of its own. The
  arrows walk the same steps from the keyboard: past the tab beside it,
  out into a section of its own, then into the next section. Each arrow
  says which step comes next. Hiding a tab keeps its position.
- Drag a panel's bottom edge to resize it, or use **−** and **+** on its
  row in the list. The row shows the height, or **Auto** while the section
  follows its content.
  The width controls resize an entire side. In a narrow window both sides
  can temporarily shrink to leave room for the page. **Reset layout** restores
  the original sections, panels and sizes. Your open notes and editor splits
  stay in place.

Each vault remembers these choices. Named workspace layouts also include
the arrangement. In Live and Preview, note properties start collapsed
unless you chose another state. **Settings → Editor → Properties** changes this
choice for the workspace. In Live and Preview, **Edit properties** opens
the properties in the note itself, where a click on a row changes its value
and a click on the mark before a name changes its type. A note without
properties is asked for the first one. In Source, and with **Hidden**,
**Edit properties** lists them in a window instead. Rearranging panels leaves Markdown
and frontmatter untouched.

### Panel verification

On 13 December 2026 the arm64 debug build at `7c31cbf` ran on macOS 27.0
with Rust 1.100.1, isolated profiles and synthetic vaults.

- Expanded, collapsed and hidden properties rendered in dark English
  (1180 × 650) and light Norwegian (785 × 650) windows. The inspector
  opened the properties editor with the page card hidden. The two parts
  of each folder button had matching 24px painted edges at 1×.
- Checks covered the command palette, Tab and Space, macOS accessibility
  labels and actions, drag reordering and a panel resized to 195px. The
  selected Links tab and its height survived a restart.
- After restarting two vaults, one kept its hidden calendar, tabbed Links,
  active editor and 340/260 split sizes. The other retained its calendar,
  separate panels and expanded properties. The note hashes stayed unchanged.
- With the same two notes open at 1180 × 650, one startup sample used
  126.3 MiB resident memory with the panels visible and 123.3 MiB with
  Pinned, Calendar and the inspector hidden. Both used 0.19 seconds of
  process CPU time. These samples include launch and initial rendering
  and do not measure peak memory or interaction latency.

The checks used the macOS accessibility tree without changing VoiceOver.
They did not launch a live agent or cover Linux or Windows.

## Dimensions

All measurements are logical pixels. The [shared metrics](../src/workspace_design.rs)
use a four-pixel step between densities. A half step adjusts the space between
related controls and the size of their icons.

| Element | Compact | Comfortable | Spacious |
| --- | ---: | ---: | ---: |
| Workspace tool target | 24 | 28 | 32 |
| Tool icon | 14 | 16 | 18 |
| File row | 28 | 32 | 36 |
| Note tab | 26 | 30 | 34 |
| Pane header minimum | 40 | 44 | 48 |
| Pane gutter and section gap | 8 | 10 | 12 |
| Pane inset | 12 | 16 | 20 |
| Empty state and folder page margin | 24 | 28 | 32 |

At the default 13px interface size, captions use 11px, navigation labels
use 12px and dialog titles use 14px. These scale with the interface size.
A medium-weight section label separates navigation from individual items.
The page title and heading levels keep their own type scale. Live adds
space before a new section, including while its heading is being edited.
Changing density preserves the margins and line breaks inside the
readable column at a given pane width.

## Controls and states

- **Page headers** put the path on the left and view controls on the
  right. Notes, folder dashboards and file lists use the same pane insets.
  Changing reading width or hiding the heading rail keeps the controls
  in place. Narrow panes put the tools on a second row.
- **Folder paths** read as plain text with a slash after each folder. The
  name opens the folder page and the slash browses its contents. On a folder
  page, a chevron after the last name does the same. Each target fills on
  hover and has its own focus outline. Long paths scroll horizontally in a note and
  wrap on a folder page.
- **Backlinks** line up with Properties in the reading column.
  Live and Preview share the same disclosure, count and list of notes.
  The list scrolls when it would otherwise cover the editor.
- **Inspector** shows counts beside section names. Use the chevron on the
  right to fold a list or the pencil to edit properties. In Outline, hover
  over a heading or use Tab to reveal the available moves. An arrow moves
  the whole section, including its subheadings, past a sibling under the
  same parent. The current section keeps its arrows visible.
- **Selection** uses a quiet fill on tabs, modes and folder views and a
  heavier label for the open file. A one-pixel separator divides adjacent
  editors. The selected tab in the focused pane has a stronger fill and
  a visible close button. On other tabs, hover or use Tab to focus the
  button. Its space stays reserved, so the title stays in place. Pinned
  tabs show a pin instead.
  Disclosure arrows point down when expanded. A preview tab is
  italic and a modified note carries a dot.
- **Focus and hover** are separate states. Keyboard focus outlines the
  target with the palette's ring. Hover changes a flat fill or underlines
  the note name. Unavailable navigation actions use GPUI's disabled
  state and ignore activation.
- **Navigation beside the page** uses short marks for subheadings and
  longer marks for higher levels. Each mark has the heading's accessible
  name and a 36 × 26 px target in the outer margin. Hover brings a mark
  forward and shows the heading. The current section has a thicker mark in the accent colour.
- **Task lists** use the same 16 px check mark inside a 24 px target in
  Live and Preview. The space around the mark is clickable too.
- **Status** keeps unsaved changes, disk conflicts and the missing-link
  count visible even when every optional item is hidden. Activate the
  warning to open Links. The default order starts with the
  word count and estimated reading time at 200 words per minute. The file
  path, Terminal and Tools can be pinned as well.
  [Writing figures](writing-goals.md) have independent status and Zen
  controls. In Live, selection counts use the editable block. Source and
  Split use the Markdown selection. Compact windows keep the selection
  totals, omit cursor details and group actions under **More status bar actions**.
- **Toolbars** start with Agent and Inspector in the title bar and the view
  modes and Backlinks beside the path. The **…** menus hold the rest, such as
  Local graph, Readable width and Edit properties. Narrow windows keep the
  first two pinned workspace buttons and medium windows keep three.
  **More workspace actions** takes over from there. Pin order stays the same.
  Inactive tabs shorten first. In crowded strips, the count beside
  **New note** opens a list of all notes in that pane. Choose a title with
  the arrow keys and Return. Opening a note or resizing the window brings the
  selected tab into view. You can still scroll sideways while **New note**
  stays put. Document actions belong to their own pane.
  Change their order and visibility in
  [Settings](settings.md#customize-the-toolbars-and-status-bar).

The [palette test](../src/theme.rs) checks foreground and muted foreground
at 4.5∶1 or higher and focus rings at 3∶1 or higher on the canvas, pane,
sidebar, popover, muted and accent fills of all 18 built-in appearances.
These checks cover opaque tokens. Custom themes, snippet overrides,
syntax colors and translucent layers can have different contrast.

## Toolbar verification

On 13 December 2026 the arm64 debug builds at `158b8d7` and `8040016`
ran on macOS 27.0 (26A425) with Rust 1.100.1. Each process used an
isolated profile and a synthetic vault.

- The first pass compared empty and populated windows in dark English
  and light Norwegian. Two editors at 720 × 650 showed **1 word** and
  **1 ord**. An external edit to a dirty note kept the conflict, unsaved
  state and missing-link count visible. The warning opened Links.
- At `8040016`, the macOS accessibility action opened each compact menu.
  Down and Return opened Inspector from the workspace menu. The palette
  shortcut displayed its remapped ⌥⌘9. Hiding developer tools removed
  the native menu entries and the selection actions in Source and Live.
  The choice survived restart. Searching Settings for `agent`, pressing
  Return and pressing Space restored access. The Terminal shortcut
  reached its confirmation dialog.
- With developer tools hidden, ⌘J and a custom ⌃⌥⌘8 left the note in
  place. On this keyboard ⌥⌘8 also matched Navigate Back (⌘[). It
  navigated back when that command was bound and stayed on the note
  when it was unbound. Neither combination opened the hidden panel.
- In the same Norwegian note at 1000 × 650, selecting “Ære være øya”
  counted 12 characters with either layout. A single startup sample
  measured 123.9 MiB resident memory with developer tools shown and
  123.8 MiB with them hidden. Both used 0.18 seconds of process CPU
  time. These samples cover startup and initial rendering only.
- At 1×, the two sides of the folder button had matching 24px fills
  and a straight seam in both themes, including in the two-editor view.
  No external tools were launched. These checks used macOS accessibility
  without changing VoiceOver and did not cover Windows or Linux.

## Visual reference

Compare the same note in [Graphite Night](screenshots/workspace-tabs-dark.png)
and [Graphite Day](screenshots/workspace-tabs-light.png). These 1× renders
show the app content at Comfortable density, using the Coast Journal example.
The calendar icon identifies the daily note. Ordinary tabs use the title alone.
The captures come from GPUI's Metal renderer and omit macOS window controls.

They show the toolbars and paths from before December 2026's reading page
refresh. The current toolbars are shorter and folder paths are plain text.

### Check pane alignment

1. Open **Logbook → The last ferry** in a copy of [Coast Journal](rendered-checks.md).
   At Comfortable density, check for 16px from the pane edge to the folder
   name and 8px above and below it. Switch through all four modes, change
   reading width, then hide the heading rail. The path and tools should stay
   in place. Open Logbook and check the same left edge in Cards and Files.
2. Narrow the window with two editors open. Verify that the controls wrap
   clear of the path and that each folder name and slash share a baseline.
3. Add six notes linking to `[[The last ferry]]` in the copy. Expand
   **Backlinks** and use Tab and Shift-Tab to move past the fourth
   row and back. The focused note should stay visible. Press Enter on a
   note that isn't open yet. It should open in the pane that owns the list.

### Earlier density comparison

The native captures below show the density comparison before toolbar
customization. They include the earlier status bar and its panel buttons.
The last row is from 23 December 2026 and shows Settings in its own window.

| View | Density | Width | Dark | Light |
| --- | --- | ---: | --- | --- |
| Live note with properties | Compact | 1280 | [Graphite Night](screenshots/workspace-note-compact-dark.png) | [Graphite Day](screenshots/workspace-note-compact-light.png) |
| Live note with properties | Comfortable | 1280 | [Graphite Night](screenshots/workspace-note-comfortable-dark.png) | [Graphite Day](screenshots/workspace-note-comfortable-light.png) |
| Live note with properties | Spacious | 1280 | [Graphite Night](screenshots/workspace-note-spacious-dark.png) | [Graphite Day](screenshots/workspace-note-spacious-light.png) |
| Empty workspace | Comfortable | 780 | [Graphite Night](screenshots/workspace-empty-comfortable-dark.png) | [Graphite Day](screenshots/workspace-empty-comfortable-light.png) |
| Two editors with files and inspector | Comfortable | 1280 | [Graphite Night](screenshots/workspace-multi-comfortable-dark.png) | [Graphite Day](screenshots/workspace-multi-comfortable-light.png) |
| Two editors with the side panels closed | Spacious | 780 | [Graphite Night](screenshots/workspace-multi-spacious-dark.png) | [Graphite Day](screenshots/workspace-multi-spacious-light.png) |
| Folder page with split breadcrumbs | Spacious | 780 | [Graphite Night](screenshots/workspace-folder-spacious-dark.png) | [Graphite Day](screenshots/workspace-folder-spacious-light.png) |
| Settings with keyboard focus | Comfortable | 780 | [Graphite Night](screenshots/workspace-keyboard-comfortable-dark.png) | [Graphite Day](screenshots/workspace-keyboard-comfortable-light.png) |

### How these views were checked

On 13 December 2026 the arm64 debug build at `fa48f5c` ran on macOS 27.0
(26A425) with Rust 1.100.1. Each launch used an isolated profile and the
same synthetic Markdown, including YAML, headings, links and tasks.

The full comparison covered 48 windows at 1×. It combined Graphite Night
and Day, all three densities, 780 × 620 and 1280 × 740 windows, and four
views. The narrow two-editor view closed the sidebar and inspector. The
wide one showed both. The table above links a selection of those captures
and the keyboard focus examples.

- The breadcrumb, property card and title aligned in the 24 note and
  two-editor captures. Both editor headers sat at the same height and
  the separating rule was visible. The title-bar controls stayed on screen.
- A native pixel check compared the top and bottom of the fill on each
  side of every folder divider. All 60 pairs matched at 24, 28 or 32px
  high with a straight seam and only the outside corners rounded.
- In both appearances, Tab and Space selected Comfortable from the keyboard.
  The choice persisted. The macOS accessibility tree exposed the three
  named choices, separate open and browse actions, and labels for the
  four panel controls even when only icons appeared.
- An earlier pass at `1ba2e8d` also switched between Source, Preview and
  Live, focused Files with F6, changed density twice across two windows
  and opened and dismissed project search. The note hashes stayed unchanged.
  These checks used the accessibility tree without changing VoiceOver.
- A separate check loaded a custom JSON theme and displayed the three
  Norwegian choices under **Tetthet i arbeidsområdet**. Its breadcrumb
  segments also had matching painted edges.

For a resource comparison, each density restored the same eight windows
in a fresh process. After the captures, resident memory in Night and Day
respectively was 158.6 and 157.9 MiB for Compact, 145.8 and 158.8 MiB for
Comfortable, and 158.1 and 158.0 MiB for Spacious. The six runs used 0.54
to 0.64 seconds of process CPU time each. These single samples include
startup and rendering. They do not measure typing latency or peak memory.
