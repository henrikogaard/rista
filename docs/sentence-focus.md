# Sentence focus

Open **View → Writing Focus…** or press **⌘K** and choose **Writing focus…**.
The menu shows the current choices. Use the arrow keys and Return to change
one, or Escape to return to the editor. It also works in Zen.

| Palette command | Default on macOS | Effect |
| --- | --- | --- |
| Toggle sentence focus | ⌥⌘J | Dim text outside the sentence you are editing. |
| Toggle typewriter mode | ⌥⌘T | Keep the caret near the vertical centre while you write. |
| Toggle Zen mode | ⇧⌘Return | Hide workspace controls, the path, the heading rail and backlinks. |

Use any combination. Repeat a shortcut to turn that mode off. In **Writing
focus…**, choose **Gentle**, **Balanced** or **Strong** to change how much
surrounding text fades. Turning sentence focus off restores normal contrast
and remembers your choice. If a new shortcut already belongs to another
command in your saved keymap, your binding wins. Assign a different one in
Settings or use the palette.

## While writing

- In Live, click into a block to start. Source and the editor in Split use
  the same sentence rules. Read-only Preview keeps its usual appearance.
- Soft wrapping leaves the sentence together. A line break in the Markdown
  starts a new range, so headings and individual list items work without
  final punctuation. Sentence breaks include periods, question and exclamation
  marks, ellipses and common CJK punctuation. Closing quotes and emphasis
  markers stay with the sentence. Decimals and common abbreviations such as
  `Dr.` and `f.eks.` stay together. Unusual abbreviations, code and Markdown
  syntax can still be ambiguous.
- A selection keeps all the sentences it touches at normal contrast. Find
  temporarily suspends dimming while search results are active. The caret,
  selection and search highlighting use the editor's own colours.
- Typewriter follows the laid-out caret, including on wrapped lines. Scrolling
  by hand leaves the viewport where you put it. Near the beginning or end of
  a note the available scroll range limits centring. Changes are immediate,
  with no animation.
- Leaving Zen brings the workspace controls back. Leaving Zen or typewriter
  restores the previous position in the same view when the text and selection
  are unchanged. After an edit or navigation the new writing position wins.

## Preferences and verification

Sentence focus and typewriter are shared app preferences. Both default to
off. Zen lasts for the current window and starts off. The existing
`focus_mode` and `typewriter_mode` settings and shortcut IDs
`toggle_focus_mode`, `toggle_typewriter_mode` and `toggle_zen` are preserved.
`focus_dimming` defaults to `balanced`. The menu command is `writing_focus`.
These controls leave note text, frontmatter, themes and snippets alone.

Run `cargo test --locked sentence_focus -- --nocapture` to check boundaries,
selections, preference compatibility and lookup costs. The timing compares
1,000 caret lookups on the same line in a short note and a 1.6 MB note.
It measures the range calculation only. The editor reads the logical lines
at the selection endpoints and paints up to two dimmed ranges.

For a rendered check, open a multi-page note with several sentences per line,
a heading and a list. In each mode combination, move between sentences,
select and replace text, save, undo and compare the saved bytes. Check the
caret after toggling typewriter midway through the note. Repeat in the other
appearance with large text, a narrow Split pane and Find open. Reopen the
note to check the remembered preferences and the initial state of Zen.
