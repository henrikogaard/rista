# Test cases

This is a manual regression checklist for native Rísta. Items are deliberately unchecked; this document does not claim that any case has passed. Use disposable copies of fixtures and preserve originals.

## Fixtures and settings

Start with the [Coast Journal walkthrough](rendered-checks.md). It includes a
clean macOS profile, a disposable vault, expected results, byte comparisons
and instructions for saving native window captures. Add the extra cases below
as needed for the affected features.

- [ ] Back up the active settings file before changing preferences: `~/Library/Application Support/no.ogard.rista/settings.json`.
- [ ] Prepare a disposable vault containing ordinary Markdown, frontmatter, Unicode filenames, duplicate note stems in different folders, wiki links, local images, `.base` files, and notes with relations/rollups.
- [ ] Record fixture file bytes before each save test so comparisons are exact, not visual-only.
- [ ] Change appearance and switch between Live, Source, Split and Preview. Restart and confirm the theme and pane mode persist without modifying unrelated note files.

## First launch

- [ ] In English and Norwegian, check the welcome actions and accessible labels in both appearances. Use Tab and the keyboard to activate them. Reassign New file and clear Open file, then compare the hints with actual dispatch.
- [ ] Choose New note and type immediately. Wait past autosave, cancel Save, try an existing name and an unwritable destination, then save to a fresh name and reopen. Check the original file and the saved bytes. A vault switch or quit must keep unsaved text open.
- [ ] Cancel each picker, then create a blank vault and a separate example vault. Confirm the sample opens Start here, has a daily note, linked pages and properties, and shows the Logbook folder dashboard. Check a missing recent folder and reopen a valid one.
- [ ] Open a vault with compatible Obsidian settings. Cancel the preview, compare the original settings and notes, then retry from the command palette. Verify that only explicit confirmation applies preferences.

## Editing, saving, and document lifecycle

- [ ] Edit a standalone document and a vault document, save, and compare exact bytes with the expected output.
- [ ] Type and immediately close a tab, switch folders/vaults, or quit before the 800 ms autosave interval. Confirm dirty content is flushed before the lifecycle completes.
- [ ] Force a save failure during a dirty-document lifecycle; confirm closing or switching aborts rather than discarding dirty content.
- [ ] Externally edit a document after it is opened, including replacing bytes with different content of the same length. Confirm a later save rejects the conflict and preserves the external bytes.
- [ ] Delete an opened document externally. Confirm save rejects the missing file and does not recreate or overwrite it silently.
- [ ] Reopen duplicate stems with Unicode names in separate folders and confirm selection, tabs, and links resolve to the intended files.
- [ ] Change a standalone file externally. Confirm the 500 ms poll only invalidates after metadata changes and the changed content is noticed without an unconditional idle read/render loop.

## Find and replace in a note

- [ ] With the first Live paragraph active, use **⌘F** for a word found only in the second paragraph. Find should take the place of the note tools in the header without moving the note. Confirm **1 of 1**, a visible match and unchanged pane and mode. Repeat with no block active, inside a folded section, and from Source, Split and Preview, and in Zen mode, where Find gets a row of its own.
- [ ] Check **No results**, repeated matches and wraparound with Return and Shift-Return and with the two arrows. Escape should return keyboard focus to the note and bring the note tools back. Check a narrow pane and large type in both themes: Find should wrap under the path, never run off the pane.
- [ ] In Live, Source and Split, replace one match, then all matches. Save and compare exact bytes after each change and Undo. Include Unicode, a link and frontmatter. In Preview, confirm the **Replace** button switches to Source first. Confirm **⌘⇧F** still opens vault search.

## Native file opening and windows

- [ ] Open `.md` and `.markdown` files from Finder and with **⌘O**; confirm they open as standalone documents.
- [ ] Open a vault with **⌘⇧O** and confirm its Markdown files are indexed.
- [ ] Close the final window, then reopen from Finder and from the Dock. Confirm a workspace returns without an extra recovery click.
- [ ] Immediately use **⌘K** after each reopening; confirm keyboard focus works without clicking the editor first.
- [ ] With no windows left open, use **⌘Q** and confirm the process exits.

## Preview and vault regression

- [ ] In a note with 48 headings cycling through levels 1–6 and repeated names, scroll, edit an early heading and fold its parent. Check the outline and rail agree. Reach the final duplicate by pointer and by **Focus heading rail** → End → Return, then use Back and Forward. Verify mode, folds, selection and unchanged Markdown after undoing the edit.
- [ ] Open the same note in two panes, one Live and one Preview. Check independent section indicators at large text sizes in both appearances. Check the focused name, level, source line and current marker with accessibility tools. Toggle the rail off, reopen and focus it again.
- [ ] Rest the pointer on the heading marks at the note's right edge. After a moment a list of the headings should open beside them, indented by level, with the current one filled. Click a mark: the note goes there and the list stays. Move onto the list and click a heading: the note goes there. Move away: the list closes. Type: it closes too. Move the pointer straight across the marks, and drag a text selection onto them: nothing should open. Check it in a narrow pane and in a short window, where the list scrolls.
- [ ] Put two notes side by side. The tool icons in the header of the pane you are not in should be dimmer, and return to full strength under the pointer and when you click in that pane. The backlinks count beside its icon should not dim, and a tool reached with Tab there should show the same focus ring as in the other pane. Narrow one pane until the property tags wrap: the button that opens the properties should never sit on a line of its own.
- [ ] Check headings, local images, cover/banner content, callouts, wiki links, note transclusion, and base embeds in preview.
- [ ] Move rapidly between file rows and resolved wiki links, including a row and link for the same note. Only the current target should show a card. Move away, press Escape, switch tabs, navigate, or hide the sidebar with ⌘B and confirm the card closes without taking typing focus.
- [ ] Drag a note across another note into a folder, then use Undo last move. Repeat with a cancelled drag. No hover card should remain over the editor, and hovering a file or wiki link again should still show its preview.
- [ ] Check representative supported math notation; do not treat this as full TeX coverage.
- [ ] Check vault indexing and wikilink aliases after file create, rename, delete, and recreate operations.
- [ ] Run **Browse attachments** and, on the Maintenance page, filter by path, type, size and usage. Include a shared cover, duplicate basenames, a PDF, a Canvas file card and an unused image. Check the note line and Canvas card jumps, opening with Enter, and Unknown for ambiguous links and unreadable sources. Review a rename, try an occupied path, then change a referring note externally before confirming. Check safe refusal, retry, compare references after reopening the page and verify exact bytes after **Undo last move**.
- [ ] Link to `Reference/Skagen lighthouse.md` from another note with `[[Reference/Skagen lighthouse]]` and `[map](Reference/Skagen%20lighthouse.md)`. Drag the file to Journal. Check the saved paths, inspector and CLI, reopen the note, follow both links, then use **Undo last move** and compare the original bytes. Repeat with **Move…** from the file's menu, a nested folder containing a Canvas and an attachment, and Inbox **Move to…** and **Undo**.
- [ ] Try an ambiguous bare link, a dirty referring tab in another window, and a disk edit before Undo. Confirm the operation stops without overwriting edits.
- [ ] Check `.base` query/formula results in table, cards, gallery, kanban, board, and calendar views.
- [ ] Give six notes the same calendar date with no daily note for that date. Open **+3 more** and dismiss with Escape. Reopen by keyboard, Tab to a hidden note and press Enter. Verify the correct note opens and no file was created or changed. Click the bare date to check the separate daily-note action.
- [ ] Mutate a `.base` source row that is not selected in the current view; confirm derived views, relations, and rollups refresh correctly.
- [ ] Re-run preview and `.base` regression after changing a note's frontmatter properties.
- [ ] In a timeline view, change a note's date and verify that it moves to the corresponding week. The axis starts in the week of the first note, names each month, and marks today with a line. Remove every date and check that the view says what to do.
- [ ] In a `.base` file, right-click a view's tab. Group, sort, hide and show a column, add a filter with **is** and one with **is empty**, set a row limit, then remove one filter and all filters. Each choice should open as a submenu beside the tab, in English and Norwegian. Only the value, the name and the row limit ask in a prompt. Check the file in Source after each step.
- [ ] Right-click a column heading. Sort both ways, rename the column, insert a column on each side, add and remove a summary, set and clear a width, and hide the column. Add a formula from the **+** at the end of the headings: a name with a space, or an empty expression, stays in the prompt with the reason. In Norwegian, open **Gi kolonnen nytt navn…** on **Emneknagger** in a new base and press Enter without typing: the file must not change.
- [ ] Use **+ View** to add each kind of view. Check the tab's icon, that a second table is named **Table 2**, and that a calendar and a timeline offer **Date from**, and cards and a board **Picture from**.
- [ ] Open a table with more columns than the pane has room for, at 820 px wide. The name column keeps its width and the table scrolls sideways with its headings. Check that numbers sit to the right under a right-aligned heading, lists show one label per value, and an empty cell shows a faint dash. **+ View** stays beside the tabs when they no longer fit.
- [ ] Break a `.base` file (for example `views: 3`). The pane should say that the view cannot be shown, name what is wrong and offer **Edit source**. With two panes open and focus in the other one, the button must change the pane the file is in. Fix the file and check that the view comes back.
- [ ] Run **New base** from the command palette. The table should list Name, Folder, Tags and Modified, not every property in the vault.
- [ ] In a note's properties, click the type mark in front of a name. The types open as a menu beside it with the current one ticked. Choose another and check the value in Source. The row's own click still edits the value.
- [ ] In a table view of a `.base` file, click a text cell. The cell becomes a field with a ring on all four sides and the row keeps its height. Type and press Return: the value is written to the note and the field moves to the row below. Tab and Shift-Tab move along the row and pass a tick box without changing it, Shift-Return moves up, and Escape leaves the value as it was. Click elsewhere: what you typed is kept. Empty a cell and press Return: the property is gone from the note in Source.
- [ ] In a column with a few values, such as a status, the values are offered under the field, the most used first. ↓ and Return take one. In a list column, type a comma and the start of a value: the offer no longer includes values the cell already has. Change `3` to `30` in a number column and check that Source has a number, not text. Click a date cell: the day picker opens under it, takes a date in words or a clicked day, and keeps a time the value already had. Click a tick box: it changes at once.
- [ ] Show the same `.base` file inside a note with `![[Plan.base]]` and change a cell there: it works as in the file's own tab. Edit a cell of a note that is open in another tab with unsaved changes: the change lands in the open note, not on disk behind it. While a field is open, the note card that follows the pointer stays away. A cell whose value is a link opens the note on click; reach it with Tab from the cell beside it to change it. A name, a formula and a file field are not fields. Give a note a property with two lines (`summary: |`), a mapping, and a list with `Oslo, Norway` as one value: a click on each changes nothing and a message offers to open the note; Tab passes them by.
- [ ] Choose **Filter** above the rows. One small window opens under the button with the view's own properties first, the conditions, and a value field that has the keyboard. Type a value and press Return: the filter is added with the first property and **is**, and reads as a sentence above the rows. Choose **is empty**: the value field is unavailable and **Add filter** works without it. Escape closes the window and adds nothing. Check it in Norwegian.
- [ ] Give a `.base` file six views and narrow the window to 900 px. The views that do not fit are under **N more** beside the tabs, the selected view is always a tab, and **+ View** stays in place. Choose a view from **N more**: it becomes a tab. Widen the window: every view is a tab again.
- [ ] In Live, click a cell of a table in a note. The cell becomes a field and the table does not move. Type and press Return: the cell is written and the field moves down. Tab moves along the row and on to the next, and Tab in the last cell adds a row. Escape leaves the cell as it was. Open a cell, add a line above the table from another app and wait for the note to reload, then click elsewhere: nothing is written to the cell that is now on that line. Tab from the last cell of a table inside a list item: the new row keeps the indent. A cell with `|` in it shows the bar while you write and keeps `\|` in Source.
- [ ] Rest the pointer on a row of that table: a handle shows at the start of the row. Rest it on a column heading: one shows above the heading, clear of the **+** that adds a column. Click either, or right-click a cell: one menu offers to insert a row above or below, move it up or down and delete it, and the same for the column. Try each with the pointer, and one with ↓ and Return. Reach a handle with Tab: it shows with a ring on all four sides, and Return opens the menu under it. The heading row offers no move and no delete, the first row under it no move up, and a table with one column no column delete. Check in Source that the columns are lined up, that `:---:` alignment is kept, and that ⌘Z undoes each change in one step. A table shown from another note with `![[note]]` has no handles and is not a field.
- [ ] Focus the file tree, select a file and press F2. The name becomes a field with the name selected, and a note's `.md` left out. Type a new name and press Return: the file is renamed, links to it follow, the note that was open stays open, and the message offers **Undo**. Repeat on a folder. Press Escape, or click elsewhere without typing: nothing changes. Type a name with `/`: nothing is renamed and a message that stays points to **Move…**. Right-click a file: **Rename** opens the same field and **Move…** opens the window with the path. Click the note's name in the path above the text: the window with the whole path still opens.

## Pages and places

- [ ] Open **Home**, a folder, **Inbox**, **Tasks** and each part of **Maintenance** from the sidebar and the palette, at 1280 and 820 px wide, light and dark, in English and Norwegian. Each should fill the page beside the sidebar with one title, keep its place when a note opens in another tab, and leave by opening a note or pressing a sidebar button.
- [ ] In a folder shown as **Cards** and **Gallery**, check that every card on a row has the same width, also on the last row, and that a note without a picture shows a quiet placeholder in Gallery. In **List**, each row is one line. Open **Sections** and **Sort and filter**: both should open as small menus under their buttons, and an active filter should show as a chip that can be removed.
- [ ] Capture two thoughts, then open **Inbox**. Each row shows the first words and the day. Move one to a folder and bin the other, undo each, and check the files on disk. Empty the Inbox and check the empty page. In a vault that has never had a capture, the page should open and say so without creating a folder.
- [ ] Give tasks in two notes dates before today, today, tomorrow and next week, one with a priority and one repeating. Open **Tasks**. Check the counts on **Today**, **Overdue**, **Upcoming**, **Reminders** and **All**, the day headings, and that a late date stands out. Tick a task: the row leaves the list, the page stays, and the note is open in a tab where ⌘Z brings the task back. Change a date from its button and remove it again. Edit the task in its note from another app, tick it on the page, and check that nothing is written and a message says why.
- [ ] Run **Check links**, **Browse attachments**, **Unused attachments**, **Check vault compatibility** and **Restore deleted files**. Each should open **Maintenance** on its part, and **Browse attachments** after **Unused attachments** should list every file again. ↑ and ↓ move through the attachments as soon as the part opens. Leave the page, change a file, and check that the list has caught up when you return. Press Back on **Tasks** or **Maintenance**: the note you came from returns. Delete a note, restore it from **Deleted files** and compare the bytes. Create a file at the old path first and check that the restore is refused and the file stays in the trash.
- [ ] Open a note's **…** menu. Check **Export…**, **Page history**, **Insert template…** and **Merge into another note…** on a note, and that a canvas and a `.base` file do not offer what they cannot do. Run **Edit properties** with a canvas open: a message should say only notes have properties.
- [ ] In **Export**, switch between PDF, HTML and Word after changing the paper size and margins: the choices stay. Choose **Web page** and **Website** and return. With no note open, only **Website** is available. Export each format and open the result.
- [ ] Edit and save a note three times, then open **Page history**. Each version shows its day and time. Select one, read the change, restore it and undo.
- [ ] Run **Show tags**, **Show outline** and **Show backlinks**. Each should open the inspector on that panel instead of a dialog. Under a note, **Backlinks** shows a count and opens the same panel.
- [ ] Start a terminal. The header should show the tabs, the folder it started in as quiet text, and icon buttons with tooltips for a new terminal, command-line tools, showing the folder, copying the output, interrupting and hiding. Run `sleep 30` and interrupt it.

## Writing and finding

- [ ] On an empty line type `/`, in Live and in Source. The rows should sit under **Text**, **Lists**, **Blocks** and **Insert**, each with an icon, a name at the reading size, what it is in words, and the Markdown that makes it at the right, in English and in Norwegian, with no letters bold. Type `he`: **Heading 1** comes first with **He** bold, and the group names are gone. Type `/ta`: **Table** comes before **To-do**. Press Down, Up, Return and Tab: the row moves and the block is written, and the line is not split. Press Escape: the menu closes and the caret stays. In Vim mode the first Escape closes the menu and the second leaves Insert. Give **Toggle bulleted list** a shortcut: its row shows the keys instead of `-`.
- [ ] Type `[[`: every note is listed with its folder, not its path, and no letters bold. The selected row's first lines show under the list. Type the start of a name: names that start with it come first, with those letters bold. Type a name no note has: a **New note** row writes the link. Type `![[`: images come first. Check `[[note#` and `[[note#^` for headings and blocks, and `#` for tags with their counts. Near the foot of the window the menu should open above the line.
- [ ] Hover a link to a note, a link in a property, a file in the tree and a footnote. The card should show the name, the folder and the first lines, wrapped, at a readable size. Near the foot of the window it should open above the pointer. A note with nothing in it should say so.
- [ ] Select words in Live. The toolbar's buttons should be icons at the size of other tools, in the default and comfortable densities, above the selection and below it under a heading. Select words in the first block of a note with properties: the toolbar should open below the text and leave the properties uncovered.
- [ ] Open a note with properties in Live and choose **Edit properties**: the strip opens in the note, scrolled into view. Each type mark should sit level with its name. Change a value and a type. Run it on a note without properties (it asks for the first), in Source and with properties hidden (it lists them in a window), and on a canvas (a message).
- [ ] In a note with fenced code in Rust, Python, JSON and an unknown language, check the colours in Live and Preview, light and dark. Write `$$ a^2 + b^2 = c^2 $$` on one line: Live should typeset it once the caret leaves the line. A link to a note that does not exist should be dimmer than one that does, in Live as in Preview, and a `[^1]` reference should take the link colour.
- [ ] Open **Search vault contents**. Turn **Filters**, **Match case** and **Replace** on and off: each is filled while on. Choose each order from the menu and check the tick moves. **Bookmark** is unavailable until there is a query.
- [ ] Open a PDF. The page should have margins and the toolbar icons with tooltips. Press **⌘F**, type a word and wait: the count appears in the field. Step with Return, Shift-Return and the arrows, then press Escape. Zoom out to 50 % and in to 300 %: the buttons stop at the limits.
- [ ] Open the graph and the local graph beside a note. Notes with many links should have larger dots than notes with none, also when the map is zoomed out. On a canvas, a card for an image should show the whole picture.

## Dialogs, menus and messages

- [ ] Rename a note with **Move…**, a database column and a tag. Check that **Save**, **Rename** or Return commits, that Cancel and Escape change nothing, and that a name with `:` or `..` stays in the field with the reason below it. A name already in use closes the prompt, and a message says why nothing moved.
- [ ] Open the Rísta, File, Edit, View and Window menus in the macOS menu bar, in English and in Norwegian. Every item of Rísta's own should be in the app's language. The four titles stay English. The items macOS adds follow the system: Edit still ends with **Emoji & Symbols**, and Window still lists the open windows.
- [ ] Right-click a file, a tab and a canvas card, and open the **…** menus, in English and Norwegian. Every row should have an icon and the right shortcut. The menu should not cover the button that opened it.
- [ ] In **Edit task due date…**, **Go to date…** and **Schedule task…**, write a date in words, then click a day in another month. Check that the line under the field names the day you chose.
- [ ] Trigger a short and a long message. Each should appear above the status bar with an icon, stay long enough to read, go away by itself and leave typing focus in the note.
- [ ] Start Rísta with the path of a file that does not exist. The message should be marked as a problem, name the file from the vault or with `~`, and stay while you type until you close it. Copy a link while it shows: the problem returns when the shorter message leaves. Move a note to another folder, rename one, and move an Inbox note to the trash: each message offers **Undo**, and choosing it puts the note back. Use **Save as** and **Export…**: **Show** reveals the file.
- [ ] Press **⌘N** with and without a vault open. An empty note should be ready for typing at once.

## Settings

- [ ] Press **⌘,** with a vault open. Settings should open in the middle of the window with the search field focused, **General** selected and **This vault** chosen. ↑ and ↓ should walk the categories, and Return should move to the first control of the page. Escape and the close button should close Settings and put the keyboard back in the note.
- [ ] Type `wrap`, press Return, change the switch and choose **Results**. The search and the selected row should still be there. Clear the field and check that the last category returns.
- [ ] Run **Arrange panels**, **Workspace presets**, **Transfer preferences…**, **Writing typography** and **Load workspace layout** from the command palette. Each should open its page of Settings and never a separate dialog.
- [ ] On **Appearance**, pick another palette card and then **Cancel preview**. On **Panels**, hide and show a section with its switch. On **Workspace**, save the layout under a name, then rename and delete it. Focus should return to Settings after each prompt.
- [ ] Turn off **Show developer tools** and check that **Agents and terminal** and the plugin rows under **Extensions** are gone, also from search. Turn it back on from a search for `terminal`.
- [ ] Run **Workspace presets** from the command palette and press Tab twice, then Escape. The focus ring should stay inside Settings and Escape should close it. Repeat after choosing **Apply**.
- [ ] Open **Transfer preferences**, go back to **General**, change the language and open **Transfer preferences** again. The page should use the new language and list it as the value.
- [ ] Repeat one page in a light palette, in Norwegian and in a window 820 points wide.

## Themes, input, and accessibility

- [ ] Repeat representative editor, preview, vault, and `.base` cases in both dark and light themes.
- [ ] Check keyboard focus, common editing input, and assistive-technology labels on macOS.
- [ ] Verify platform-specific keyboard mappings separately on any Linux or Windows build; those mappings are not currently verified.

## Cleanup

- [ ] Restore settings and preferences exactly as found, including their absence on a clean machine.
- [ ] Remove only disposable fixtures and test app installations; restore any Launch Services registration changed for the test.
- [ ] Confirm no test process remains and no real note or default file-handler preference was changed.
