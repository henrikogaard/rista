# Writing typography

Choose **Settings → Typography** or press **⌘K** and search for
**Writing typography**. The controls sit beside a sample page, or above it
when you make the [Settings](settings.md) window narrow. Changes save
immediately in the scope chosen at the top of Settings, **App defaults** or
**This vault**. The sample uses that scope. Your own note changes beside it.
An open note can also reflect vault overrides and style snippets. Scroll to
see the whole sample. No setting writes to the Markdown file.

## A reading page in four steps

1. Under **Fonts**, search for **Georgia** in the Prose menu and choose **17** in the size menu beside it.
2. Choose **Avenir Next** for Headings. Leave the sizes on **Levels** at Auto to scale them with the prose.
3. Under **Page**, choose **1.7** for Line height and **680** for Column width. Keep Centred alignment.
4. Go to your note. Settings can stay open. Try **View → Zoom In** and **⌘−** to zoom. **⌘0** returns the shared size to 16 px. The families, line height and width stay in place.

## Which text changes

| Control | Applies to | Default |
| --- | --- | --- |
| Prose | Live and Preview, including the rendered side of Split | Theme family, 16 px |
| Headings | The six Markdown heading levels in rendered notes and Live editing | Prose family, scaled sizes, weight 600 |
| Code | Fenced blocks in rendered notes and Live editing | Monospace, prose size |
| Source | Raw Markdown, including the source side of Split | SF Mono or a local substitute, prose size |
| Interface | Window controls, menus inside the app and settings | Theme family, 13 px |

On **Levels**, set each heading's size and weight independently. Auto sizes
follow zoom. Explicit sizes stay fixed. Inline code keeps the Markdown
renderer’s built-in sizing and monospace styling. Source keeps one size and
family across all lines so the Markdown syntax stays visible.

Choose installed families or use **Fallbacks** to name a second choice for
each role. If neither is available, prose and the interface use the theme,
headings follow prose, and code and source try local monospace families such
as Menlo. Rísta stores names locally and never downloads a font. A missing
family remains selected so it can work again when available.

## Page and spacing

Line height defaults to 1.6 times the font size. Letter spacing adds up to
3 px to each shaped cluster's advance without changing text, links or copied content.
Paragraph and list gaps affect rendered blocks, including the active Live
row. Blank lines in the file stay editable. Heading leading remains tighter
than prose. Horizontal page margins sit inside the width cap. Left and
Centred position the column, keeping prose left-aligned.

The default cap is 720 px. **Full width** removes it. The note class
`wide` removes even a snippet cap. The classes `narrow` and `readable`
restore the cap. A snippet width takes priority over the app width.

## Restore or reuse a style

**Undo session changes** undoes edits across all four tabs since opening
Writing typography. **Reset all typography** restores the current app values
for this vault, or the built-in values when editing app defaults. You can
undo a reset in the same session. An action is disabled when it would change
nothing. A newer typography edit from another window ends the undo session.

Both actions keep unrelated preferences, saved snippets and note overrides.
Closing Settings keeps the current choices.

**Save as snippet** creates a new numbered file such as `typography-1.json`
in the local [snippets folder](style-snippets.md). It records the selected
scope’s choices, including the current prose size and any active width cap. It
leaves existing files alone. Enable the file in Settings for all notes or
add its name without the extension to a note's `cssclasses`. Only globally
enabled snippets can change the interface. An explicit snippet size keeps
that text fixed during [zoom](note-zoom.md).
