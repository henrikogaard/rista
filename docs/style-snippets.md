# Style snippets

Style snippets are small JSON files in `config_dir()/snippets`. On macOS, the
folder is `~/Library/Application Support/no.ogard.rista/snippets`. Create the
folder if it does not exist and keep one snippet per top-level `.json` file.
Files contain data only; CSS, scripts, and network access are not supported.

Choose **Save as snippet** in [Writing typography](typography.md) to create
a reusable style without editing JSON. For a hand-written style, save the
following example as `paper.json`.

```json
{
  "colors": {
    "foreground": "#242424",
    "background": "#fafafa"
  },
  "dark_colors": {
    "foreground": "#f3f3f3",
    "background": "#171717"
  },
  "typography": {
    "body_font": "New York",
    "editor_font": "New York",
    "code_font": "SF Mono",
    "heading_font": "New York",
    "body_size": 17,
    "line_height": 1.5,
    "heading_sizes": [30, 26, 22, 19, 17, 15],
    "heading_weights": [700, 650, 600, 550, 500, 450]
  },
  "readable_width": 760,
  "callout_tokens": { "warning": "warning" },
  "tag_token": "link"
}
```

Select it for one note with this frontmatter:

```yaml
---
cssclasses: [paper]
---
```

`colors` uses the known theme color names. `light_colors` and `dark_colors`
override common colors for one mode. Color values are six- or eight-digit
hexadecimal values. Typography accepts body, editor, code, and heading font
families (non-empty, at most 128 UTF-8 bytes), body size (8–72 px), line height
(1–3), six optional heading sizes (8–120 px each), and six optional heading
weights (100–900 each). Readable width is measured in pixels (240–2000). A
`code_font` affects fenced code blocks; the public text API does not expose an
inline-code font-family override. Callout and tag colors refer to finite
semantic names such as `foreground`, `muted.foreground`, `link`,
`info.background`, `warning`, `danger`, `success`, `accent.background`,
`background`, and `border`. Callout keys use supported Markdown kinds:
`note`, `abstract`, `summary`, `tldr`, `info`, `todo`, `tip`, `hint`,
`important`, `success`, `check`, `done`, `question`, `help`, `faq`, `warning`,
`caution`, `attention`, `failure`, `fail`, `missing`, `danger`, `error`, `bug`,
`example`, `quote`, and `cite`.

Open **Settings → General → Vault preferences → Review…** with a Markdown
note active. In a standalone window, the row is called **App defaults and
note style**. **Note style** names the note and follows you when you switch
to another one. Classes you write in the note show there too. An untitled
note needs a file first.

Select a width class or a local snippet, then choose **Save classes to
note**. The change uses normal editor undo, autosave and conflict
protection, and the caret stays where you were writing. Until you save, the
selection belongs to the note it was made for. You can go to another tab and
still save it, and the page then moves on to the note in front. If you
closed the note, open it again to save. If its classes changed in the
meantime, nothing is written over. The page shows what the note holds now
with your selection on top, and you save again.

Leaving the page or closing Settings without saving discards the selection.
**Reset note style** stages removal of the supported classes and keeps
unknown classes. Save to apply it.

Only class names go in the note. Simple strings, inline lists and block lists
are supported under `cssclasses` or `cssclass`. The editor preserves the rest
of the YAML, comments, line endings and note body. For ambiguous or malformed
metadata, edit the source directly.

The Settings switch enables a snippet for the [current scope](vault-settings-import.md#inheritance-and-reset).
Matching `cssclasses` in a
note's frontmatter also applies a valid snippet to that note, independently of
the switch. Enabled snippets are applied in sorted filename order; note-local
classes are then applied in their listed order, once each. Workspace colors apply
to application chrome through the selected theme. Note-local colors are
limited to note roles: body foreground, links, callouts and tags, preview and
editor backgrounds, fenced-code background, inline-code background, and table
header colors. Other note-local tokens do not affect workspace chrome. Source
editor syntax colors remain unchanged. Local typography and readable width
affect only the note. `wide` disables the width cap; `narrow` and `readable`
force it. A snippet `readable_width` replaces the normal 720 px cap.
The example above sets it to 760 px.

For sparse heading size or weight arrays, `null` preserves the value from an
earlier snippet or the built-in style.

The optional `typography` fields below share the controls in Writing typography.
An omitted value inherits the previous layer.

| Field | Values |
| --- | --- |
| `editor_size`, `code_size` | 8–72 px for Source and fenced code |
| `ui_font`, `ui_size` | Family and 11–16 px for the interface, global snippets only |
| `body_fallback`, `heading_fallback`, `code_fallback`, `editor_fallback`, `ui_fallback` | Local family names, up to 128 UTF-8 bytes each |
| `letter_spacing` | 0–3 px, rounded to tenths |
| `paragraph_spacing`, `list_spacing` | 0–64 px and 0–40 px |
| `page_margin` | 0–96 px on each side |
| `align_left` | `true` for a left-aligned column, `false` for centred |

Files are reloaded while Rísta runs after changes settle. Invalid JSON, invalid
values, unknown fields or color tokens, unreadable files, symbolic links,
non-regular files, reserved names, oversized files, and entries beyond the
catalog limit are skipped and shown with a localized warning. Each file is
limited to 64 KiB; only the first 128 filenames in sorted order are loaded,
with one aggregate warning for additional entries.
Missing enabled files remain in Settings and become active again if restored.
