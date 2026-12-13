# Workspace density

Open **Settings → Appearance → Workspace density**. Choose **Compact** for
more lines on screen, **Comfortable** for a little more separation or
**Spacious** for the largest controls and margins. You can tab to a choice,
press Space to select it and press Escape to close Settings.

Density applies across windows. Changing it keeps the note text size,
interface size, readable width, palettes and style snippets you chose.
Rísta stores the choice in the app settings under `density`. Older profiles
and unrecognized density names open in Compact. The choice adds nothing to
the Markdown or its frontmatter.

## Dimensions

All measurements are logical pixels. The [shared metrics](../src/workspace_design.rs)
use a four-pixel step between densities. A half step adjusts the space between
related controls and the size of their icons.

| Element | Compact | Comfortable | Spacious |
| --- | ---: | ---: | ---: |
| Workspace tool target | 24 | 28 | 32 |
| Tool icon | 14 | 16 | 18 |
| File row and tab | 28 | 32 | 36 |
| Pane header minimum | 40 | 44 | 48 |
| Pane gutter and section gap | 8 | 10 | 12 |
| Pane inset | 12 | 16 | 20 |
| Empty state and folder page margin | 24 | 28 | 32 |

At the default 13px interface size, captions use 11px, navigation labels
use 12px and dialog titles use 14px. These scale with the interface size.
A semibold section label separates navigation from individual items.
The page title and heading levels keep their own type scale. Live adds
space before a new section, including while its heading is being edited.
Changing density preserves the margins and line breaks inside the
readable column at a given pane width.

## Controls and states

- **Folder paths** have two actions. The name opens the folder page and
  the chevron browses its contents. A shared fill and one vertical line
  join the two targets. Long paths scroll horizontally. The document
  tools wrap below the path when space runs out.
- **Selection** uses a bottom rule on tabs, modes and folder views, a
  heavier label for the open file and a top rule on the active editor
  pane. A one-pixel separator divides adjacent editors.
  Disclosure arrows point down when expanded. A preview tab is
  italic and a modified note carries a dot.
- **Focus and hover** are separate states. Keyboard focus outlines the
  target with the palette's ring. Hover changes a flat fill or underlines
  the note name. Unavailable navigation actions use GPUI's disabled
  state and ignore activation.
- **Navigation beside the page** uses short marks for subheadings and
  longer marks for higher levels. Each mark has the heading's accessible
  name and a 24px wide target in the outer margin. The height follows
  the workspace tool size.
- **Status** keeps unsaved changes, disk conflicts and the missing-link
  count visible even when every optional item is hidden. Activate the
  warning to open Links. The default order starts with the file path,
  word count and estimated reading time at 200 words per minute.
  In Source and Split, the cursor and selection count refer to the
  Markdown source. Compact windows omit cursor details and group status
  actions under **More status bar actions**.
- **Toolbars** give Local graph and Agent a single home in the title bar.
  Compact windows keep the first two workspace buttons and put the
  rest under **More workspace actions**, beside Settings. The tab strip
  scrolls horizontally. Document actions belong to their own pane.
  Change their order and visibility in
  [Settings](settings.md#customize-the-toolbars-and-status-bar).

The [palette test](../src/theme.rs) checks foreground and muted foreground
at 4.5∶1 or higher and focus rings at 3∶1 or higher on the canvas, pane,
sidebar, popover, muted and accent fills of all 18 built-in appearances.
These checks cover opaque tokens. Custom themes, snippet overrides,
syntax colors and translucent layers can have different contrast.

## Visual reference

The native captures below show the density comparison before toolbar
customization. They include the earlier status bar and its panel buttons.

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
