# Theme gallery

Open a note and press **⌘K → Theme gallery…** (**Temagalleri…**), or open
**Settings → Appearance → Theme gallery → Browse…**. The gallery is a page of
[Settings](settings.md). It reads local JSON files and includes three
examples. There is no account, network request, upload or automatic update.

1. Search by name, creator or licence. Choose **Night** or **Day** and a
   style. The cards show supported appearances. In the search field, use
   **↑** and **↓** to move between results. Use **Tab** and **Shift-Tab**
   to reach filters, variants and actions.
2. Compare prose, links, controls, code and contrast in the sample.
   Press **Enter** in search or choose **Preview on note** to try the
   palette on the workspace and all notes open in it. The gallery stays open
   beside them. While the preview is on, the next theme or variant you
   choose shows at once. **Stop preview** or **Escape** restores your
   colours. Press **Escape** again to close Settings. Leaving the gallery
   ends the preview too.
   Preview leaves the note and saved preferences alone. Enabled
   [style snippets](style-snippets.md) still apply.
3. **Install** adds all supported variants to Settings. **Use Day** or
   **Use Night** selects that appearance and palette in the current settings
   scope. The other palette stays selected for its own appearance. The
   palette is then listed with your others under **Appearance**, where you
   can also return to **System**.
4. Reopen the gallery after adding a newer file. **Update** keeps one
   previous revision. **Revert** restores it even without the original
   listing. **Remove…** asks before removing all managed variants of the
   theme. A missing selection falls back to Graphite. A source file or
   bundled example remains available for installation.

## Files and edits

On macOS the configuration folder is
`~/Library/Application Support/no.ogard.rista/`.

- Place listings in `theme-gallery/` under that folder. Create it if needed.
  The first 64 top-level `.json` filenames in sorted order are checked.
  Oversized files (over 64 KiB), links, malformed themes and incompatible
  formats are skipped. The gallery shows a count.
- Installed copies live in `themes/gallery/`. Keep each `.receipt` beside
  its `.json` file. It records the original and previous versions and lets
  Rísta recover the installed colours if the working file becomes invalid.
  The gallery manages up to 64 installations. It leaves existing files
  without a matching receipt alone. Personal `themes/*.json` files take
  priority. If a variant name collides, give the incoming theme unique names.
- To customise a palette independently, use **Edit colours…** in
  [the theme editor](theme-editor.md) and save under a different name.
  Direct edits to a managed JSON file block updates, removal and rollback.
  **Back up edits and restore** preserves the edited bytes in a new
  `<id>-<number>.backup` beside the file and restores the installed revision.
  Keep a separate copy of any file you change by hand.

## Contribute a local theme

Use [Tidepool](fixtures/theme-gallery/tidepool.json) for a pair or
[Linen](fixtures/theme-gallery/linen.json) for a single appearance.
Start with a theme editor export and add the metadata shown here.
Choose your own ID, names, attribution and licence before sharing the JSON.

```json
{
  "format": 1, "id": "harbour", "revision": 1,
  "name": "Harbour", "creator": "Example studio", "licence": "MIT", "style": "cool",
  "themes": [{
    "name": "Harbour Day", "mode": "light",
    "colors": {"group_box.background": "#F0FAFA", "link": "#146063"},
    "highlight": {"syntax": {"keyword": {"color": "#45558C"}}}
  }]
}
```

Format 1 accepts `cool`, `warm` or `quiet` and one variant per mode
(`dark`, `light`). Use a lowercase ASCII letter followed by lowercase
letters, digits or hyphens for the ID (48 bytes total). Names, creator and
licence are required and limited to 80 UTF-8 bytes each. For an update,
increase the positive integer revision and retain the ID, creator, name
and named variants. Creator and licence are supplied by the author.

Use Graphite colour and highlight roles with `#RRGGBB` or `#RRGGBBAA`.
Omitted roles inherit the matching Graphite variant. The editor's link,
tag, callout and code colours are supported. Unknown fields, scripts,
resources and font settings are rejected. The file grants no permissions.

To exercise the update path, install Tidepool first. Add
[revision 2](fixtures/theme-gallery/tidepool-v2.json) and the deliberately
[broken fixture](fixtures/theme-gallery/broken.json) to `theme-gallery/`.
Reopen and check for one warning, then update, revert and reopen offline.

To check split previews, open two notes side by side in Preview mode, each
with `==🔴red==` and `==🔵blue==`. Try Tidepool Day from a dark palette.
Both panes should show matching highlights. Press **Escape** and check
that both notes return to their original colours.
