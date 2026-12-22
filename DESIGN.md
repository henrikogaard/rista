# Rísta Design System

Give the note the most space and the strongest type. Keep the sidebar,
tab strip and status bar quiet. The
[Coast Journal captures](docs/rendered-checks.md#screenshot-record)
show the same note and folder in both appearances.

The source of truth for UI tokens is `src/theme.rs`
(Slate, Fjord, Rose, Graphite, Mono, Gruvbox, Nord, Solarized, and Catppuccin
light/dark palettes; Graphite is the default),
exported framework-agnostically:

- `design/tokens.json` — generated values
- `design/tokens.css` — CSS custom properties (`--rista-*`), usable by any web surface.
  Set `data-rista-theme` on the root element to choose a palette, such as `nord-day`
- `design/tokens.ts` — typed constants for TypeScript consumers

Regenerate after editing `src/theme.rs` (see "Generating token exports").

---

## Principles

1. **Paired appearances.** Graphite Night is the default. Check Graphite Day
   independently, including secondary text, focus and selected controls.
2. **Quiet chrome.** Borderless pane cards and toolbar controls; canvas gutters
   separate the panes. Resize grips appear only on hover or drag. No gradients.
3. **Compact by default.** Choose Compact, Comfortable or Spacious under
   Appearance. See the [workspace reference](docs/workspace-design.md) for
   spacing, control states and rendered examples.
4. **Semantic tokens only.** Never hardcode a color in Rust UI code —
   read `cx.theme()` values. New colors go in the theme packs.
5. **Files stay files.** No cloud, accounts, sync UI, or telemetry affordances.

## Color

Folder dashboards use a single identity header, quiet breadcrumb and action
rows, flat lists and compact bordered gallery cards. Only documents display
gallery media. Pins keep a stable order. Layout and filter controls apply
to the current folder. The terminal is a collapsible, resizable lower pane.
ANSI red, green, and yellow use the selected palette's semantic colors,
while blue, magenta, and cyan use its base colors; explicit 256-color and
true-color escape sequences remain process-supplied content.

Palette intent per token group (values in `design/tokens.json`):

- **Graphite** is the default: neutral greys with one Fjord blue accent.
  **Slate** preserves the original
  teal-accented Rísta palette under its new visible name.
- **Fjord** uses cool blue accents; **Rose** uses muted rose accents.
- **Mono** stays black-and-white; **Gruvbox** brings warm earth tones; **Nord**
  uses cool arctic colors; **Solarized** balances teal and ochre; **Catppuccin**
  uses soft pastel accents. These are adapted palette families, not exact
  reproductions of upstream themes.

| Token | Night | Day | Role |
|---|---|---|---|
| `background` | `#161618` | `#f5f5f7` | Canvas |
| `foreground` | `#ededf0` | `#1d1d1f` | Primary text |
| `accent.background` | `#38383a` | `#ededf0` | Neutral interactive fills |
| `ring` / `caret` | `#92bcf4` | `#315f9d` | Focus + cursor |
| `primary.background` | `#92bcf4` | `#315f9d` | The accent: primary action, today, checked tasks |
| `sidebar.background` | `#1e1e20` | `#ffffff` | Vault rail |
| `muted.foreground` | `#a1a1a6` | `#626267` | Secondary text |
| `success` / `warning` / `danger` | green/amber/red | — | Semantic only |

Graphite is the default palette. Its blue marks links, focus, today, the
current heading and checked tasks; everything else stays neutral. Slate retains the original
teal-accented Rísta colors, while Fjord and Rose preserve their cool blue and
muted rose identities. Mono is black-and-white. Gruvbox, Nord, Solarized, and
Catppuccin each provide a paired light and dark adaptation. Light and dark
palettes are selected independently in Settings.
Accent tokens apply to controls, links, selection, the caret, and syntax accents.

### Custom palettes

Settings → **Create theme…** copies the active palette into a JSON file in the
app configuration directory's `themes/` folder and reveals it in the file manager.
On macOS this is `~/Library/Application Support/no.ogard.rista/themes/`.
Edit the file in a text editor, then choose **Reload themes** and select its name.
Reload also picks up edits and removals; invalid files are reported without
discarding valid palettes. An unavailable selected palette falls back to the
built-in palette for that mode.

Each file is a theme set with `themes: [...]`. Each theme needs a unique `name`
and `mode` (`dark` or `light`). Use `#RRGGBB` or `#RRGGBBAA` for `colors`.
Start from the generated copy to retain all semantic and syntax tokens.
Useful keys: `background`, `sidebar.background`, `foreground`,
`primary.background`, `primary.foreground`, `info.background`, `ring`, `caret`,
`selection`, and `accent.background` (a **fill**, not a text colour).
Syntax colours live under `highlight.syntax`; retain that nested object.

## Typography

- Keep interface labels compact and distinguish headings with size and weight.
  Use `TypeScale`: `text_label` (12 px at the default UI size) for controls and
  supporting text, `text_caption` (11 px) for counts and metadata. Nothing in
  the interface is smaller than that. Both follow the UI font size.
  Source uses a configurable monospace family. Terminal preferences are separate.
- Keep rendered text and the focused paragraph aligned. Compare wraps, line
  spacing, caret position and scroll position at small and large sizes, including
  with a custom line height. Change pane width as well as window width.
- Readable line length is on by default. The nominal cap is 720 px before
  pane padding. A note can opt out with `cssclasses: [wide]` or opt in with
  `narrow` or `readable`. Snippets can supply another width.
- Wikilinks keep the surrounding text size and carry a faint underline that
  strengthens on hover, so they read as links in monochrome palettes too.
- Style snippets can supply a shared theme-color overlay and note-scoped
  typography and layout via JSON. Note-local styles resolve from frontmatter
  classes and never mutate the application theme. See
  [Style snippets](docs/style-snippets.md).

[Writing typography](docs/typography.md) sets independent local fonts and
sizes for prose, headings, fenced code, Source and the interface. The UI
defaults to the theme font at 13 px. Live and Preview default to 16 px prose
with 1.6 leading and heading weight 600. Source and code use a monospace
fallback such as Menlo.

## Spacing & radius

- Base spacing unit 4px; standard gaps 8/12/16px (`gap_2/3/4`).
- Built-in themes use `radius` (4px) for controls and `radius.lg` (7px)
  for panes and dialogs. Respect the values in custom themes.
- Sidebar default 260px, resizable 200–420px. Split panes ≥ 280px each.
- Compact pane headers start at 40px, with an 8px gutter between panes.
- Sidebar detail sections scroll within at most 45% of the pane height so the
  file tree retains room. Each section keeps its own collapse control.

## Components

- **Selection and focus** — never add a decorative stripe to one edge of a
  row, card, callout or drop target. Use a flat fill and a heavier title for
  selection. Preserve the text inset when the selection moves. An open menu
  button or a pressed toggle is a neutral fill, never the accent. Switches
  use the accent when on and a grey track when off. Use one
  continuous focus outline inside the control bounds. Check all four edges
  in both appearances, especially on fields inside scrolling dialogs.
  Keep structural dividers and the neutral rules for ordinary Markdown
  quotes and embedded passages.
- **Window** — the tab strip shares the title bar with navigation and
  workspace actions, including the command palette. The open vault's name
  sits at the top of the sidebar.
- **Page header** — anchor the path to the left edge of the pane and the
  tools to the right. The path is plain text with a slash between folders.
  Rarely used tools wait in the **…** menu until someone pins them. Use the same 12/16/20px insets as the side panels
  and 8px above and below the controls. In narrow panes, wrap the tools
  below the path. Changing the reading width must leave the controls in place.
- **Note** — keep Live, Source, Split and Preview together, followed by
  the note actions. A selected view needs a visible
  shape and a name in the accessibility tree. Split shows the same document
  twice. Independent editor panes have their own tabs and view modes.
- **Live** — display the cover, collapsible properties, title and note body.
  The cover is a rounded image inside the reading column. Collapsed
  properties show their values as small tags. Live and Preview share one
  set of gaps between blocks, so switching modes keeps the text in place.
  Suppress the extra title when the first heading repeats it. Keep the
  selection toolbar beside the selected text, below it when a heading comes
  before the block, and the heading rail at the outer edge. The toolbar's
  buttons are ordinary tools with icons, never letters.
  Test with a narrow column, large type and a long title.
- **Properties** — open, they are rows of a type mark, the name in the muted
  colour and the value at 13px. A row edits in place and the mark opens the
  types. **Edit properties** opens this strip; a window lists the properties
  only where the note shows none, in Source or when they are hidden.
- **Find** — Find takes the place of the tools in the header it belongs to:
  the note's header or the PDF toolbar. Opening it moves nothing. The field
  carries a search mark and, inside its right edge, where the search stands
  (**3 of 12**, **No results**). Two arrows step between matches. Replace
  adds one row below with the same field width. Never give Find a strip of
  its own across the pane.
- **Link card** — hovering a link shows the note's name, its folder and how
  it begins, at 13px and wrapped to three lines a paragraph. The card opens
  below the pointer, or above it near the foot of the window, and never
  under the pointer.
- **Suggestions** — the menus after `/` and `[[` are drawn by the editor
  component at one text size: a name and a muted description. Say what a
  block is in words, never with its Markdown. Give a note's folder, not its
  whole path. Colour only the letters the query matched, and list names that
  start with the query first.
- **Graph** — a note's dot grows with its links, so the notes a vault turns
  on stand out. Zooming scales dots only part of the way, so a map fitted to
  a small panel keeps dots that can be seen and hit.
- **PDF** — a page has margins and is at most 880px wide at 100 %. The
  toolbar holds the page, the zoom and two tools with icons, **Find** and
  **Copy**.
- **File tree** — `TreeItem` folders before files, depth ≤ 12, dotfiles and
  `.git/node_modules/target/dist` hidden.
- **Tabs** — use a medium-weight title on a quiet fill for the current tab.
  Reserve the ring for keyboard focus. Keep the close target in place when
  its icon is hidden. Use icons for distinct content such as a daily note,
  image or database. Single-click tree browsing reuses an italic preview tab.
  Double-click the file or tab to keep it. Editing and pinning also keep it.
  Cmd-click opens a separate tab. Dirty, conflicted, and pinned documents
  cannot be replaced.
  Preview status is session-local; restored tabs are retained.
- **Command palette** — centered `Command` in a single frame with contextual commands
  first, followed by recent items, headings, notes, available tools and settings.
- **Quick switcher** — sidebar file and folder navigation uses the same
  result rows as the palette. Both pickers link to vault-content search.
  Shortcut hints follow the active keymap and omit unbound keystrokes.
- **Dialogs** — every dialog uses the frame in `src/dialogs.rs`: one surface
  and padding, a heading with a close button, and one of three widths. Small
  (420) asks one thing, Medium (560) holds a form or a list, Large (760) a
  table or a comparison. Cancel sits left of one filled button that names the
  action, such as **Rename** or **Move to trash**. `Prompt` asks for one or
  more values and keeps a refused one in place with the reason. Use
  `question` for confirmations, `picker_row` for choices, `switch_row` for
  on and off, `facts` for a command or a folder, and `empty_state` for
  nothing yet. Write paths with `~`.
- **Settings** — a window of its own beside the workspace, 940 by 700 at
  first and never under 680 by 440, with the categories on the left and one
  page on the right. It wears the palette, density and text size of its
  workspace and names the vault in its title. A feature that needs
  preferences adds an entry to `src/settings_panel/catalog.rs` and draws its
  rows on that page, never in a preferences dialog of its own. The page must
  hold up while the workspace changes beside it. Never dim or block the
  workspace. The theme gallery is a page. Short prompts (a name, a
  confirmation) and the theme editor open above the page and hand the
  keyboard back to it. A row
  reads name on the left and control on the right. Put a sentence of help
  under the name with `described`. A page too large for a row opens in place
  with `page_link`, and the header then shows its category in front. Scope
  headings say who a choice applies to: this vault, the workspace window,
  the active pane or all vaults.
- **Dates** — `DateField` in `src/date_field.rs`: type a date in words or
  digits, or click a day. Never ask for a typed date alone.
- **Menus** — build rows with `menu_row`: an icon, a short name and the
  command's shortcut on the right. Open a menu from its button, aligned to
  its edge, so it never covers the button. Put the destructive row last,
  after a separator. Choices that need more input end in **…**.
- **Databases** — a view's choices are menus beside what they change:
  right-click a view's tab or a column heading, or use **Filter**, **+ View**
  and the **+** at the end of the headings. A list of properties opens as a
  submenu under Properties, File and Formulas. Only a typed value, such as a
  name, a number or a formula, asks in a prompt. A value in a row is changed
  in its cell: the cell becomes a field with a ring on all four sides, and
  the row keeps its height. Name a file field in words
  (Modified, not `file.mtime`) and write a filter as a sentence. Marks that
  carry meaning (ticks, today, calendar and timeline entries) use the primary
  colour.
- **Pages** — a list someone works through is a page beside the notes, not a
  dialog over them: Home, a folder, Inbox, Tasks and Maintenance. Use
  `page_column` for the reading width and `page_title` for the icon, the name
  and a count. One muted sentence says what the page is for. Rows are one
  pixel apart, with the name first and the actions at the right edge. Parts
  of a page are quiet buttons in a row, the current one filled. Say what an
  empty page is waiting for with `empty_state`. What belongs to one note,
  such as its outline, tags and links, opens in the inspector instead.
- **Export** — PDF, HTML, Word, web page and website share one row of kinds
  at the top of the Export window. The line under the row says what the
  chosen kind gives.
- **Messages** — a small neutral card above the status bar says what just
  happened. It goes away by itself, sooner for a short message, and a click
  dismisses it. Keep the accent and warning colours out of it.
- **Status bar** — use a quiet row for the word count, reading time, goals,
  selection and position. The path and developer tools can be pinned too.
  Keep warnings visible. Passing messages belong in the card above it. Group optional actions in
  **More status bar actions** when the window is narrow.
- **Terminal** — independent rounded canvas below the editor, matching its
  surface and gutters. The header holds the tabs, the start folder as quiet
  text and icon buttons with tooltips, never a raw key name as a label.
  The resize grip appears only on hover or drag.
- **Heading rail** — marks at the note's outer edge, shorter for deeper
  headings and thicker for the current one. Under a pointer that stays a
  moment the rail opens the headings by name in a popover card beside it,
  the current one with the muted fill and a heavier label. A pointer that
  only crosses, or drags a selection there, opens nothing. The card stays
  while the pointer is over it or the rail, also when a mark is clicked.
- **Side by side** — every pane has its own tools. Those of the pane in use
  are at full strength. In the others the icons rest at 80 % until the
  pointer is over the row, which keeps an icon at three to one against the
  pane in every built-in palette. Only the icon rests: a count beside it and
  the focus ring stay at full strength. Never hide the tools, so each stays
  one click away.
- **Menu bar** — Rísta's own items follow the app's language and use title
  case in English. The titles File, Edit, View and Window stay English,
  because macOS finds them by name to add its own items, and those follow
  the system.
- **Zen mode** — hides workspace controls, the page header, the heading rail
  and backlinks, leaving only the note. Writers can opt into individual
  [writing statistics](docs/writing-goals.md) independently of the status bar.

## Markdown preview rendering

Frontmatter renders as editable properties; `cover`/`banner` supplies a page
header image. `[[links]]` become navigable note links. `![[note]]` transcludes
note content, while `![[image]]` renders an inline image. Callouts become
titled, collapsible boxes. `^block-id` markers are hidden from prose.
Database embeds reuse native `.base` views. RaTeX renders supported math
expressions offline with bundled fonts. Code blocks take the palette's
syntax colours for Bash, CSS, HTML, JavaScript, JSON, Python, Rust, TOML,
TypeScript and YAML; the grammars are the `tree-sitter-*` features of
`gpui-kit` in `Cargo.toml`. Other languages stay plain. Graphite and Mono
are grey palettes: their code differs in tone, and only keywords take the
accent. Live dims a link to a note that does not exist yet, colours a
footnote reference and typesets a formula written on one line as
`$$ … $$`. See [the preview pipeline](src/preview.rs)
and [math renderer](src/math.rs) for the supported syntax and fallback paths.

Properties can default to expanded, collapsed, or hidden in Settings. This is
presentation only: hidden properties remain editable through the inspector.
Note icons use `:LiInbox:`, `:li-inbox:`, or `:lucide-inbox:` shortcodes. Bundled
SVGs inherit the surrounding text size and colour, including headings. Unknown
shortcodes remain text; code and frontmatter are not rewritten. Source files
are never converted to image markup.

## Brand identity

The **carved R** replaces the earlier multicolour rune. A single geometric
letter has a chamfered bowl and a separated diagonal leg: an incision rather
than an ornament. Warm paper and ink keep it legible in both app themes.

| Asset | Use |
|---|---|
| [`public/icon.svg`](public/icon.svg) | Master app icon, warm paper tile |
| [`public/icon.png`](public/icon.png) | 1024 × 1024 transparent PNG used by the macOS bundle |
| [`windows/rista.ico`](windows/rista.ico) | The same icon at 16 to 256 px, for `rista.exe` and its installer |
| [`rista-icon-dark.svg`](public/logos/rista-icon-dark.svg) | Alternate dark tile; not an automatic OS appearance switch |
| [`rista-mark.svg`](public/logos/rista-mark.svg) | Ink mark on a light background |
| [`rista-mark-light.svg`](public/logos/rista-mark-light.svg) | Paper mark on a dark background |

- Ink: `#363b47`; paper: `#f6f4ef` (from Slate Day foreground/background).
- Keep the SVG viewBox and built-in clear space. Do not stretch or rotate.
- Use the icon at 16px or larger; use the standalone mark at 24px or larger.
- Pair with the name **Rísta**, preserving the acute accent. Plain ASCII
  `Rista` is reserved for filenames that need portable URLs.
- Do not add gradients, multicolour fills, outlines around the letter, or
  extra runic details. The icon's small offset shadow is not UI chrome.
- The original brand artwork is covered by the repository's [MIT license](LICENSE).

After editing the master SVG, regenerate the committed app PNG and the
Windows icon on macOS:

```bash
sips -s format png public/icon.svg --out public/icon.png
python3 scripts/windows-icon.py
```

The bundle script creates a full macOS iconset from that PNG. Inspect the
16px, 32px, 128px, and 512px results on light and dark backgrounds before
shipping. Do not regenerate the app's UI tokens when only brand assets change.

## Generating token exports

```bash
python3 scripts/export-theme-tokens.py
```

The `themes.dark`/`themes.light` exports and generic CSS selectors use Graphite.
`palettes` includes all eighteen named variants. The historical `rista-night`
and `rista-day` selectors and palette keys remain aliases for Slate.
