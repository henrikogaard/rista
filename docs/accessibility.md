# Keyboard and screen readers

## Writing and navigating on macOS

Use the default shortcuts below with an open vault. On a Mac configured to
use the top row for system controls, hold Fn when pressing F6.

| Goal | Keys |
| --- | --- |
| Restore a section or panel | ⌘K → Arrange panels → Return opens **Settings → Panels**. Tab to **Show sidebar** or **Show inspector** and press Space. Tab to the switch of the hidden item and press Space to show it. The move and size buttons also work without dragging. |
| Reach the files | F6 reveals the sidebar and goes to the open note in the tree, or to the folder it is in when that is folded. Up and Down move between entries. Right expands a folder and Left collapses it. Return opens the selected note or folder page. Escape goes back to the editor. The selected entry stays selected when it gets a new name with F2 and when other files come or go. |
| Write and save | ⌘2 selects Source. Type Markdown and press ⌘S. ⌘1 switches to Live. |
| Get to the text in Live | Type a letter, or press Return or ↓ for the first line and ↑ for the last. After Escape they go on where the insertion point was. ↑ and ↓ go from one paragraph to the next in the same column. After a cell in a table, only the arrows and a click go back to the text. |
| Move between open notes | Tab to a tab in the bar. ← → Home and End go between the tabs, and Return opens the note. |
| Use a table, a board, cards or a list | A `.base` file has the keyboard when it opens, and the arrows go on from what you click in it. In a note, press Tab until it is there. ↑ ↓ ← → go between headings, groups, cells, cards and **New**, and Home, End, Page Up and Page Down go further. Return opens a note, edits a cell, sorts by a heading and folds a group. Escape in a cell goes back to the arrows. |
| Change the view of a `.base` file | Tab to the tabs of the views, go along them with ← and →, and press Return. |
| Answer a question | Return does what the question asks about. Escape closes it and does nothing. Tab goes to its buttons. |
| Correct a name that is refused | The title in Live, the name in the file list and **Rename or move** stay open with what you wrote, also when you have been in another app. Change it and press Return. Escape gives the new name up. The message that says why leaves with either. A click elsewhere in Rísta drops a title or a name in the list that can't be used, and the message stays. While one is open, ⌘Q and the close button say why again, and the window stays, unless the file is gone. |
| Close a message about a problem | Escape, when nothing else is open. A message that holds text that was not saved stays. |
| Find a note | ⌘⇧F opens project search. Type a query, use the arrows and press Return to open a result. Escape dismisses the search and restores focus. |
| Work in two panes | Press ⌘K and choose **Split pane right** or **Del felt til høyre**. Press ⌘⌥← or ⌘⌥→ to move between panes. |
| Change appearance | Press ⌘, type `appearance` and press Return. ← and → move between Dark, Light and System. Space selects a choice. Escape closes the [Settings](settings.md) window and returns the keyboard to the note. |
| Change workspace density | Press ⌘, type `density` and press Return. ← and → move between Compact, Comfortable and Spacious. Space applies the choice. |
| Go between Settings and the note | Use the macOS shortcut for the next window, and Settings stays open. ⌘, brings it back with the search field ready. Tab goes around inside Settings and never leaves it. |
| Change a shortcut | In **Settings → Keyboard shortcuts**, Tab to the command and press Space to open its row. Tab to **Record** and press Return, then the keys. Afterwards the keyboard is on the same **Record** button, also when the keys were refused and after **Unbind** or **Reset**. |
| Restore developer tools | Press ⌘, type `toolbar` and press Return. Space toggles **Show developer tools**. Tab reaches Reset, the move buttons and each visibility switch. |

A row of choices is one stop for Tab in Settings, the theme editor and the
graph, and so is a view of a database however many cards or rows it has. Tab
also goes to links to the web in Preview and on the cards of a canvas, and in
Live to those in tables, quotes and callouts. Return opens them. When a note
opens in Preview, Tab goes on in its pane.

The selected tab has a filled background. In a split, the focused pane
has the stronger fill and a heavier tab title. The close button stays
visible there, except on pinned tabs. Other close buttons appear on
pointer hover or keyboard focus. Search and the file tree show selection
with a filled row and a heavier title. Focused fields use a single outline
that follows all four edges, even inside a scrolling dialog.
Icon buttons and tab close targets reserve at least 24 × 24 logical pixels.

These still need the pointer:

- Links to notes and tags in Preview and Live. Use **Links** in the inspector
  or the quick switcher.
- Moving a card to another group. Change the value in a table view or in the
  note's properties.
- The menus that a right-click opens.
- The days of a calendar view, the notes on a calendar or a timeline, and the
  **×** that removes a filter.
- The days in the calendar that opens for a date property. Write the date in
  Source.
- A cell of a table in a note. ↓ into the table opens it as Markdown. While it
  is drawn as a table, Tab reaches the menus of its rows and columns.
- Folding a callout in Preview.

## What a screen reader is told

This is how the app is now, known from the source and from tests that read the
same tree as the system gets. This much has been tried with a screen reader
since 0.8.0:

- **Narrator** on Windows 11, on 25 December 2026, with
  [two builds](native-desktop.md#windows-check-on-25-december-2026). What it
  said was read from its log and not heard as sound. With the first it read
  Source, Live, fields, forms, messages, Settings and `.base` files. With the
  second, which has the fixes made after that, it also read Preview from the top
  down, the text of a question and the row the arrows choose.
- **Orca and VoiceOver** have not been tried with this version. Orca was tried
  with [0.8.0, which told much less](native-desktop.md#screen-readers-wayland-and-150).

What is told:

- **Dialogs.** A question has the keyboard when it opens, and its name is its
  title and its text. The lists for notes, commands and tools have names. A form
  says its title and puts the keyboard in its first field or on its first
  choice. **Export** puts it on the chosen format. With PDF, HTML and Word,
  Return goes on from there to the destination. Some, such as **Carry over
  unfinished tasks** and **Plugin access**, and dialogs with text to read, keep
  it on the title. Why something was refused is said again each time it is
  refused. A date field says which day your words were read as when you have
  stopped typing for a moment.
- **Messages.** A message at the bottom is said when it turns up, once, in the
  window in front. A problem interrupts what is being read. The number of
  matches is said when you have stopped typing for a moment, also in the search
  in Settings. Quick open, the command palette and the tools say when nothing
  matches. Word counts and the place of the insertion point are there to be
  read, and are never said by themselves.
- **Pages.** What has the keyboard has a name also when it is a whole page, such
  as a note in Preview, a picture, a board, a folder, the graph or the tasks.
  With no vault open it is **Start page**. In Preview it is the text itself that
  has it, also after a click anywhere in the text, so a screen reader can start
  there.
- **Notes in Source and Live.** The text, the selection and the insertion point
  can be read in Source, and in Live in the paragraph you write in. The other
  lines there are named **Edit line** and their number, with their text in
  them, and headings are headings. The bullet or number of a list item is read
  before its text, also when the insertion point is in the item, and a callout
  or a table is one text in its place. A cell of a table that is open says its
  heading and row.
- **Preview.** The note is one text, from the top down: its properties,
  paragraphs, lists with their marks, tables cell by cell, a callout's title and
  then its body, footnotes and embedded notes. A task is read with ☐ or ☑, and
  its checkbox is called the first line of the task, or after its line when the
  task says nothing itself. A folded callout reads only its title. A picture is
  called what is written about it, or after its file. An embedded database, PDF
  file, board, sound or video is read by its name, and a diagram by what is
  written in it. The introduction of a folder and the cards of a board are read
  the same way.
- **Tables, boards, cards and lists in a `.base` file.** A cell says its column,
  what it holds and its note. The field that opens in a cell says the property
  and the note, also when Return has gone on to the next row. A card says its
  note, its group and the properties it shows. A heading says how it sorts, and
  **New** which column it adds to. The view on show is the selected tab.
- **What can be folded.** A heading or list item in Live, a group in a table and
  a section in the inspector say whether they are expanded or collapsed. On
  macOS and Linux that is a part of the name, since only Windows is told it as a
  state of its own. The keyboard stays on the button when you fold or unfold a
  heading or a list item with it. The number beside what is folded shows it
  again. If the number had the keyboard, that button gets it.
- **Settings, files and menus.** A choice says which setting it belongs to, and
  the tab of the open page is the selected one. The file list has a name, and a
  folder in it says **Expand** or **Collapse**. On Windows it says only its
  name, since the state is told by itself. A folder with nothing to unfold says
  **Open folder**. **Inbox** says how many notes wait. A menu says what it is
  for. The name of a note's tab includes its unsaved, pinned or preview state.
- **Lists and menus.** While the arrows choose in a menu, quick open, commands,
  search, the search in Settings, the theme gallery, an open list of values, the
  values offered in a cell of a `.base` table, the list of attachments or the
  lists for `[[`, `#`, `/` and `:` in a note, the chosen row is the place of the
  keyboard. Where a field is above the list, or you are writing in a note, that
  starts with an arrow and lasts until you type, move the insertion point or use
  the pointer. A row in quick open says its name, and beside that how the note
  begins.
- **Where the keyboard is, on macOS.** A program that asks where the keyboard is
  gets the field, the button or the text, also in a second window. The first
  question to a window is answered with the window, since it is what makes Rísta
  ready to tell more, and the next one with the right place. 0.8.0 gave only the
  window. The change is known from tests and has not been tried with VoiceOver.

The tests are in `src/window_tests/reading.rs`, `src/window_tests/speech.rs`,
`src/window_tests/chosen_row.rs`, `src/window_tests/views.rs` and
`src/settings_panel/window_tests/speech.rs`. The first goes through every text
by letter, word, line and paragraph, as a screen reader can.

What is left:

- In a note over 1 MB in Source, only about 4 KB around the insertion point can
  be read. In Live a screen reader's own keys for the next line stop at the end
  of the paragraph.
- Preview is read as plain text. Which lines are headings or tables is not told,
  and links to notes and tags are read as text, not as links. Checkboxes, links
  to the web and the rows of an embedded database come after the text, not where
  they are drawn. After a click, the place that is told is the text of the note
  and not the line you clicked. In Live a formula and a reference to a footnote
  are read as they are written.
- In a folder the page has the keyboard, and only its name is told. The
  introduction is a text further in, which a screen reader's own keys go to.
- Narrator could be silent when Rísta had just started, although the keys
  worked. Go to another window and back, or open and close the Start menu, and
  it speaks.
- In Live, Narrator's scan mode goes no further down than the last line of the
  first properties, callout or table, and says that line again. Turn it off, or
  read the note in Preview, where it reads the whole text and then says the last
  line again.
- In Live, **H** in Narrator's scan mode finds no headings, although a heading
  says its level when you come to it there. Outside scan mode a heading is read
  as any other line, and each paragraph you come to begins with **Live editor**.
  In Live and Source, Backspace does not say what it deleted, and Ctrl+← and
  Ctrl+→ say one character and not the word.
- Orca's flat review can't be expected to read the text of Preview, of a note in
  Source or of the open paragraph in Live, since it is not told where on the
  screen the text is. In Source and Live, use the keys that move the insertion
  point. This is known from the source.
- Orca said nothing for the rows of an open list of values in 0.8.0. They are
  told in another way now, and whether Orca says them is not known.
- A cell in a `.base` table is a button and not part of a grid, so its row and
  column number are not told.
- In a calendar view, a screen reader's own press on a day can open a note that
  lies in the middle of it instead of the daily note.
- VoiceOver and Orca are not told the level of a heading or of a row in the file
  list. Whether VoiceOver takes a heading in Live for a heading is not known.
- A message that was there before the screen reader started can be read, but is
  not said.
- The same database twice in a note is one view shown in two places, and a
  screen reader is told of the last one.
- **Fold**, **Unfold** and **Clear** on the buttons in text fields are said in
  English in Norwegian too.

## Default Graphite contrast

The Rust test `workspace_contrast_for_labels_focus_and_graphite_selection`
computes relative luminance from the sRGB theme tokens. Each ratio below
uses the lighter luminance plus 0.05 divided by the darker luminance plus
0.05. The first two rows show the lowest ratio across the canvas, group
box, sidebar, popover, muted and accent surfaces.

| Pair | Night | Day |
| --- | ---: | ---: |
| Muted text on chrome | 4.55∶1 | 5.19∶1 |
| Focus ring on chrome | 5.97∶1 | 5.52∶1 |
| Hint on editor background | 6.47∶1 | 6.07∶1 |
| Selection on editor background | 3.07∶1 | 3.13∶1 |
| Editor foreground on selection | 4.64∶1 | 5.38∶1 |

These measurements cover the specified opaque token pairs. Syntax colors,
translucent overlays, other palettes and custom themes can differ.

## macOS verification

On 13 December 2026, the arm64 debug build ran on macOS 27.0 (26A425)
with an isolated profile and a three-note test vault. The notes included
YAML, headings and an unchecked task. The baseline was `c9c762a`.

- **Keyboard only.** An initial development build opened Field notes via
  F6, Down and Return. It saved a marker, found “winter” on line 8,
  dismissed search, changed Dark to Light, split right and opened Journal
  on the left. Switching back and saving changed only Field notes. Repeats
  on `3ab71f9` and `2e96480` confirmed the editor accepted letters at the
  original caret after dismissing search and Settings. The saved suffix
  was `xyz`.
- **VoiceOver.** On `f5260ac`, macOS reported VoiceOver enabled during
  the same journey. Control-Option-Right moved the VoiceOver cursor and
  the caption panel showed “Forward, button”. Control-Option-Space
  dismissed Settings. Reopening it and selecting Light with Tab and
  Space persisted the choice. The two editor values matched the files
  on disk. Field notes gained the suffix `vocp` and Journal still contained
  only `Another note`. VoiceOver was off before and after the test.

### Accessibility tree checks

The following observations come from the macOS accessibility tree on
`f5260ac`. The English window was 1280 × 801. The Norwegian window was
775 × 620 with note size 22 and interface size 14. Settings was inside the
workspace in that build. The window it has now has not been checked this way.

| Surface | Observed roles, values and actions |
| --- | --- |
| Files | Pressing **Expand Folder** exposed **Open Child** and changed the action to **Collapse Folder**. **Open folder Folder** was a separate action. |
| Tabs and modes | **Field notes** was a selected `AXRadioButton` in **Open notes**. **Source mode** was an `AXCheckBox` with value 1. In Live, **Direkteforhåndsvisning** had value 1 and **Kildemodus** had value 0. |
| Editor and search | **Markdown-kilde · Field notes.md** exposed the Markdown text through `AXTextArea`. **Find in project** was a heading and an `AXTextField` with value `winter`. The result included the file, line and matching text. |
| Live and properties | **Rediger linje 8** exposed the paragraph. **Oppgave på linje 12** was unchecked and **done** was checked. Pressing **Rediger egenskaper** revealed the **Egenskaper** heading, **Lukk**, **Fjern status** and **Verdi for status** with value `Ready`. |
| Settings | **Lukk innstillinger** was a button. **Skrifttype i kildevisning**, **Tekststørrelse i notater** and **Størrelse på grensesnitt** were pop-up buttons with values SF Mono, 22 and 14. |
| Target size | The measured frames for closing a tab, switching modes, editing properties, toggling a task and closing Settings were each 24 × 24. The folder disclosure row measured 242 × 25. |

The test sampled VoiceOver captions, keyboard actions, AX values and file
contents. It did not assess speech quality, every palette, every dialog,
or the Linux and Windows accessibility backends. The three standard macOS
window buttons use system subroles and had no text label in the snapshot.

### Render checks

On `2e96480` with VoiceOver off, the dark search field and the light
appearance choice had visible focus rings. Searching for `win` showed
“1 result” in English and “1 treff” in Norwegian. In the 785 × 624 window,
the Norwegian calendar exposed “desember 2026” and the status bar showed
the line, column and word count in Norwegian. The enlarged labels fit
alongside their controls. The light picture is from 23 December 2026. It
has the same size and choices, and shows Settings in its own window.

![Graphite Night, English project search with the query focused and a single matching line](screenshots/accessibility-dark.png)

![Graphite Day, Norwegian Settings with Lys focused, note size 22 and interface size 14](screenshots/accessibility-light.png)
