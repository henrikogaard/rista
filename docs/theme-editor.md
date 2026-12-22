# Theme editor

Open **Settings** with `⌘,` and choose **Edit colours…** under Appearance.
The editor starts with copies of your dark and light palettes. Give the
pair a name, for example **Skerries**.

1. Choose **Night** or **Day**. Select a starting palette for that side, or
   keep your current one. Each side can start from a different built-in or
   custom palette.
2. Select a colour beside a role. Choose a swatch, adjust the HSLA sliders,
   or enter a hex colour. **Page** sets the writing surface. **Background**
   sets the surrounding workspace. Scroll for note and syntax roles.
3. Use **Original** and **Preview** to compare the sample note. **Reset**
   restores just the side you are editing. The ratios below the sample
   compare text and links with the page, button text with the accent, and
   keywords with the code block. An exclamation mark flags a ratio below
   4.5 to 1. Check your own notes too, especially when using transparency.
4. Choose **Dark**, **Light** or **System** at the bottom. This controls the
   appearance after saving, independently of the sample you are viewing.
5. **Save and use** installs **Skerries Night** and **Skerries Day**.
   **Cancel** discards the draft, and so does opening another vault in the
   workspace. Any files you explicitly exported remain.

Use **Duplicate** to suggest a new name, or edit the name directly.
Saving always creates a new pair and keeps the original available. To return
to the defaults, select **Graphite Night** and **Graphite Day** in Settings.

## Move a pair to another Mac

Choose **Export…** and a new JSON filename. You can export a draft before
applying it. On the other Mac, choose **Import…**, review each side and
select **Save and use**. An existing name gets a numeric suffix. An invalid
file leaves the current draft intact.

A single-variant file replaces only its matching side. For larger collections
with multiple palettes per appearance, use the existing themes folder and
**Reload themes**. **Create theme…** still writes a JSON copy of the current
variant for manual editing. The macOS folder is
`~/Library/Application Support/no.ogard.rista/themes/`.

The editor uses the same theme format as the rest of Rísta. Optional
`rista.tag`, `rista.callout` and `rista.code` keys under `colors` set the
tag colour, note callout accent and code block background. The highlight
uses the warning colour. Existing [style snippets](style-snippets.md)
can override the colours in a real note. Snippet files and your note
contents stay separate from the exported pair.
