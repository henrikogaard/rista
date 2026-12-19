# Note text size and zoom

Choose **Settings → Typography → Note text size** to set the default body size from 10 to
28 px. By default Live, Source and Preview use the same size. In Split,
both sides change together unless Source has an explicit size. The setting
applies across notes and windows and survives a restart.

| View menu | Default macOS shortcut | Result |
| --- | --- | --- |
| Zoom In | ⌘= or ⌘+ | Increase by 1 px |
| Zoom Out | ⌘− | Decrease by 1 px |
| Reset Zoom | ⌘0 | Return to 16 px |

On a Norwegian keyboard, press ⌘⇧0 to enter ⌘=. Zoom keeps the current view
mode. Custom shortcuts take precedence. When a Canvas board has focus, its
[board zoom controls](canvas.md) still apply. With a picture in view, the same
keys zoom the picture, and Reset Zoom fits it to the pane again.

**Interface size** controls the app interface. **Source font** selects the
typeface for Markdown source. Choose [Writing typography](typography.md) to change
the typeface of rendered paragraphs, adjust line spacing or set independent
sizes for Source, fenced code and headings. A [style snippet](style-snippets.md)
like this keeps the default size adjustable and sets line spacing to 1.8.

```json
{ "typography": { "line_height": 1.8 } }
```

An explicit `body_size` in an enabled snippet or a note’s `cssclasses` takes
precedence over the default, including after a zoom reset. The status bar
reports both sizes when zooming such a note. Remove just that field if you
want the note to follow the default. Explicit heading sizes remain independent.

In Live, the editor measures the width available after the sidebar, column
limit and any list marker. Resizing rewraps text. Focusing plain prose and
pressing Escape leave the surrounding lines in place. Blocks that reveal
additional Markdown when edited can take more space.
