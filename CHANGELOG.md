# Changelog

## v0.8.1 — Unreleased

### Windows publisher

- Windows shows Ogard Labs AS as the publisher in Installed Apps and as the company in the file properties of `rista.exe`. The experimental installer is still unsigned. Windows users need to download and install updates themselves.

### Screen readers and keyboard navigation

- A screen reader is told much more on every system. It gets the text you write, the insertion point and the names of text fields, and in Preview the whole note from the top down, with its properties, lists, tables, callouts, formulas and pictures. A question has the keyboard when it opens and says its title and text, and a form says its title. Most forms begin in their first field or on their first choice. Messages, the number of matches and that nothing matches are said once, when they turn up, and why something was refused each time. A date form says which day it reads. A page that has the keyboard, such as the graph, says its name. What can be folded says whether it is. The choices in Settings say which setting they belong to, a table cell says its heading and row, menus and the file list have names, and headings in Live are headings. It is told which row the arrows choose in menus, quick open, commands, search, the theme gallery, lists of values, the lists that come up while you write, the values of a database cell and the list of attachments. This was tried with Narrator on Windows 11, by reading what it said from its log. In Live, its scan mode stops at the first properties, callout or table, so read such a note in Preview. VoiceOver and Orca have not been tried with this version. [What is told and what is left](docs/accessibility.md#what-a-screen-reader-is-told).
- Tables, boards, cards and lists in a `.base` file can be used with the keyboard and read by a screen reader. A view is one stop for Tab. The arrows go between headings, groups, cells, cards and **New**, and Return does what a click does. In a `.base` file they go on from what you click. The views have tabs that **←** and **→** go along.
- Fixed: a table grouped by a list, such as tags, could show the same group in several places. The name of a group also stays in sight when a wide table is scrolled sideways.
- In Live you can write in a note you just opened without clicking in it first. A letter goes in at the start of the first line. Return, **↓** and **↑** open the first or the last line. After Escape you go on where you were.
- Fixed: in Live, **↑** and **↓** stopped at the edge of a paragraph. They go on to the next one, in the same column.
- **←**, **→**, Home and End go between the tabs of open notes, and Return opens the one they are at.
- Escape closes a message about a problem when nothing else is open. A message that holds text that was not saved stays.
- F6 goes to the open note in the file list, or to the folder it is in when that is folded. Before, it went to the first or the last chosen row.
- The form for a date property opens with the keyboard on the date, and its calendar starts the week on Monday.
- Fixed: in lists such as **Recent vaults**, **Insert template** and **Page history**, Return on a row closed the list without choosing it.

### File names and keyboard focus

- Fixed: a title or a file name that can't be used, such as one that is taken, was dropped. After Return the field stays open, so you can correct it.
- Fixed: a title or a file name you had not finished was used as soon as you went to another app.
- Fixed: a title or a file name you were still writing was lost when you quit or closed the window. The file gets the new name first. If the name can't be used, the window stays open and a message says why.
- Fixed: a file whose name ends in a space, such as `Boat .md`, lost the space when you clicked its title, or renamed it in the file list, and then clicked elsewhere without typing.
- Fixed: the message that a title or a file name was refused came back after the next name had been accepted.
- Fixed: after you gave a file in the list a new name, no row was chosen, so F2 did nothing and the arrows started at the top. The same happened when a file came or went, and an open folder was folded when it got a new name.
- Fixed: when you opened a note from the file manager, with `rista open` or with a link while quick open or the command palette was up, the list stayed without the keyboard and Escape did nothing. The list closes. Any other dialog keeps the keyboard and what you have written, and **Add property** adds to the note you opened it for.
- Fixed: choosing the vault that is already open, under **Recent vaults**, with **Open vault…** or by opening its folder, closed every tab and stopped the terminals. Everything stays as it is.
- Fixed: after you changed a shortcut in Settings, the keyboard went to the search field. It stays at that shortcut.
- Fixed: the command palette opened where it was last scrolled. It starts at the top.
- Fixed: in Live, the keyboard left the button that folds a heading or a list item, and the number that shows it again.
- Fixed: in Live, the title, **+ Add property** and the first line of an empty note moved the text when Tab reached them, and so did a click on the title. A click on a title of more than one line still does.
- Fixed: in Live, a click in a database in a note could also open the database as text. It does only what you clicked.
- Fixed: with a screen reader, **Edit line** on a database or a link in Live could open another note. It opens the text of that line.
- Fixed: a link with another text in a table, `[[Note\|text]]`, was shown as `[text](wiki:Note)` and could not be opened. It is a link with that text.
- Fixed: in Source, the numbers of a list were as pale as the marks on the lines you are not in. They have the colour of the text.
- Fixed: the box behind inline code was a thin line in some fonts on Linux. It covers the letters.
- Fixed: in larger text the hint in the search field of a database was cut off, and so was the button that lists the open notes. In a low window the foot of the lists for notes and commands was cut off.
- Fixed: the numbers and words beside the small icons in the toolbars and the status bar were larger than the rest of their row.
- A row of choices in Settings, the theme editor and the graph is one stop for Tab. **←** and **→** go between the choices, and Space chooses. Before, each choice was a stop.
- Tab goes to links to the web in Preview and on the cards of a canvas, and Return opens them. Links to notes and tags still need the pointer.
- The ring that shows what has the keyboard appears when you use the keyboard, and not after a click on a button.

### Writing and reading

- The insertion point and Backspace take an emoji, or a letter with several accents, as one character.
- After a double or triple click, dragging selects whole words or lines. A double click beside the text selects the last word.
- On a Mac, **↑** on the first line of a text goes to its start, and **↓** on the last line to its end.
- Several lines pasted into a field with one line get a space between them. Before, they ran together.
- An accent or a sign that is still being composed is kept when you leave the field.
- Linux and Windows: **Shift+Delete** cuts. Before, it deleted.
- In Preview, highlighted text is black or white, whichever is easier to read on its colour. `<sup>`, `<sub>`, `<kbd>` and more HTML in a line are drawn, and several spaces in a row show as one.
- A note that the Markdown parser stops at shows as plain text in Preview. Before, Preview said that it couldn't show it.
- In Source, the lines that mark an indent go on through blank lines, and the one you are in stands out. A folded section also hides its last line.

### Windows, menus and boards

- Mac: scrolling bounces at the ends of a page or a list.
- Linux: the window buttons follow the order and the side the desktop has chosen.
- A long name in a menu ends with dots, a long menu opens at the chosen row, and long tooltips take more lines.
- In a theme of your own, the colour in `selection.background` is used at full strength. Give it some transparency if selected text gets hard to read.
- Fixed on Linux: in a low Settings window with large text, and in the smallest one also at the normal size, the buttons at the bottom of the theme editor were cut off or out of sight. Now the list of colours gets shorter.
- Fixed on Mac: the question about checking for updates automatically opened behind Rísta's own window, so it was easy to miss. **Check for Updates…** in the menu always worked.
- In the lists for notes and commands, the first line of a note stands beside its name, so more notes fit.
- Fixed: a card let go beside the columns of a board opened its note. It opens only when you let it go in another pane.
- Fixed: the label that follows the pointer while you drag had dark text on a dark ground.
- Fixed: a right-click in the text of a canvas card opened the board's menu. It has **Cut**, **Copy**, **Paste** and **Select all**, and so has Live, where the menu had two rows for program code.
- Fixed: in Source, the `]]` of a link in the properties was invisible on the lines you are not in.
- Fixed: in a narrow sidebar, the calendar's button for today's note fell outside the panel. The name of the month is shortened instead.
- Fixed: in larger text, the choices for the graph's colours stuck out of their panel, and the hint in the filter on the Tasks page was cut off in Norwegian.

### Saving and recovering notes

- When Rísta can't save before you quit, close the window, or switch or close the vault, the message names what is not saved. It stays until all of it is saved.
- Fixed: when the vault's folder was missing at start, Rísta said that the file of a saved tab was missing. It names the folder and says what to do. The tabs come back when the folder does, however many starts that takes. Before, they were let go after ten. They also come along when you open the folder in its new place. If another vault is opened instead, Rísta says that the tabs are closed.
- **Compare changes**, **Page history** and the agent's changes show only the lines that differ. Before, every line between two changes was shown as removed and added. With more than about 2,800 removed and added lines, everything from the first change to the last is still shown.
- Fixed: **⌘+** and **⌘−** on a board moved the cards you were looking at out of view. The middle of the board's pane now stays where it is. A pinch still zooms around the pointer.
- Fixed: on a board that was zoomed out, the labels of the edges covered the borders and the first letters of the cards. A label with no room between its two cards is left out until you zoom in. At 400%, the closest zoom, every label shows. The label of a selected edge stays.
- Fixed: when two computers shared a vault with its hidden `.rista` folder and both deleted files while apart, some were missing from **Deleted files**. Every file in the trash is listed and can be restored. One whose folder is not known goes to the top of the vault.
- Fixed: **Page history** left out a version when two computers had saved the note in the same second.
- Fixed: `rista append` and `rista:` links could not write to an open note that another program had changed while Rísta was minimised or covered, and said that it had unsaved edits. The note is read again first. If it does have unsaved edits, the message says that it also changed on disk.
- When Rísta was stopped in the middle of a save, the note has its older text at the next start. A message now says that a newer draft was kept, and opens **Page history**, where it is.
- A save that was cut off left a hidden file beside the note. When you open a vault, Rísta removes such files that are more than a day old.

## v0.8.0 — 2026-12-24

### Your text is safe

- Fixed: in Live, typing could overwrite other text in the note after a sync service or another program had changed the open file. Rísta wrote the paragraph back where it used to be. This was in every version since 0.4.0. If a note lost text this way, open **Page history** before you write more in it, and restore the version before the loss. It keeps the last 30 saves of each note.
- Fixed: Rísta stopped when a note had code without a closing fence in a list item right above another kind of list, for example while you wrote it. Writing a list or a quote right under a `---`, and opening a note with a link definition right above one, could do the same. This was in every earlier version. If the Markdown parser stops at some other text, the note opens and can be edited, and Preview says that it can't show it.
- The insertion point and the selection follow their text when the open note is reloaded, and the page no longer jumps to the top. The text in view can still move when lines were added above it.
- They also follow their text when you rename a tag, a note or a folder, replace text in the vault or tick a task elsewhere. Before, what you typed after renaming a tag could end up in the note's hidden properties, and after undoing a ticked task it went into the task's box.
- Fixed: `=`, `%`, `$` and `~` typed after a space in Source and Split left one more of the same sign at the end of the line, so `50 % av x = 1` was saved with `=%` after it. Only brackets, `"` and `` ` `` get their end by themselves now, and never in front of a word. Quotes and code in brackets, as in `print(f"{x}")`, leave nothing after them either. This is the same in Live, in Vim mode and on board cards. In Source and Split, every one of these signs still goes around selected text.
- In Source and Split, typing a bracket or another of these signs no longer takes away all insertion points but one. Three things still leave only one: typing a sign around selected text, stepping over a closing `=`, `%`, `$`, `~` or `'`, and Backspace between two signs, as in `****`. `[[` lists your notes at once, as in Live, and a second `=` in front of `=` is written.
- Fixed: in Live, Return, Tab and the arrow keys did nothing in the lists for `[[`, `#`, `/` and `:` once you had typed a letter of the name. Return split the paragraph.
- Fixed: the first click in a code block in Live put the insertion point after the block, and the next letter broke it, so the rest of the note seemed to vanish. It goes where you click. A formula, a footnote, a table opened as Markdown, and code, formulas and tables in a quote, a callout or a list are not broken by the first letter either.
- A table cell you are writing in goes with its row when a row is added above it. If another program changed or removed the row, what you typed is not written over anything, and a message says so. What you go on typing then changes nothing until you click in the text, or press Escape to go back to the insertion point. The same goes for a database cell in a note when its row goes away, and for other fields that another program takes away: a name in the file tree, the title in Live, the search field of a database and the text of a card on a board. A cell that is scrolled out of view is saved in its row.
- Fixed: in Live, a table turned into Markdown text after you had changed a cell, and the next letter you typed could land in the row. The table stays drawn, and what you type lands where you clicked. After Escape in a cell it lands where the insertion point was. If that was in the table, or you have not clicked in the note yet, nothing is written until you click in the text. The same goes for a note you have not clicked in when it gets its first properties. Commands that insert a link, a callout, a line, a date, a time, a table or a footnote ask you to click too. After a cell, so do pictures, files and templates. In Source and Split the insertion point is still where it was. After a task, a property, a database cell or a row is changed, the insertion point is where it was, also when you undo.
- Fixed: in a table inside a quote or a list, the first column showed the quote's or the list's own mark when you clicked it, and writing there destroyed the row. Rows and columns can be added and moved there as in other tables. A table in a callout is still changed as text. In a table without bars at its edges, **+** and an emptied last cell no longer break the table.
- Fixed: with a cell open in a table or a database, **⌘I**, **⌘D**, **⌥↑** and other shortcuts for the text changed the place in the note where the insertion point was last. Now they change nothing and ask you to click in the text first.
- Fixed: in Live, a click between two paragraphs or beside the text took the keyboard away, and what you typed then was lost. You go on writing in the same paragraph. A picture, formula, table, diagram or callout that was opened is still drawn again.
- Fixed: in Live, after **Append to daily note…** or **Carry over unfinished tasks…** was confirmed with Return in a note you had not clicked in, what you typed was lost. You write on below what was added, and the item above stays in view.
- Fixed: in Live, Backspace at the start of text right below a list joined the last two items of the list, so a task could disappear. It joins the text to the item above it. A line right under a heading no longer disappears from view when Backspace turns the heading into ordinary text.
- Fixed: Return in the **Properties** window closed it without keeping what you had typed. From a field it now does what **Apply** does, and on a button what the button says.
- Fixed: text in an open table cell was lost if you closed the tab or window, quit or switched vault before leaving the cell, and **⌘S** did not save it. A database cell had the same fault when you closed the window, quit or pressed **⌘S**. The cell is now saved first, and after **⌘S** you go on writing in it. If it can't be saved because another program changed it, a message names the note, and what you typed if nothing else in it is unsaved. The window stays open.
- Fixed: when macOS ended Rísta, from the Dock, at logout or for an update, an open cell and the last second of typing in every note were lost. They are saved first, as with **⌘Q**. A new note that has no file yet is still not kept this way.
- Notes with Windows line endings keep them. Enter, paste, lists, commands, templates, Vim, and merging or extracting notes add the same kind of line ending as the rest of the note, and Enter in Live no longer leaves extra blank lines. Text pasted from Windows gets the line endings of the note it goes into.
- Editing a property, a database cell or all properties no longer replaces what another program wrote to them meanwhile. A menu on a table or a database asks you to try again when the rows or views have moved since it opened.
- Setting a property changes only the lines of that property. Before, all of them were written anew: comments were lost, `1.10` became `1.1`, and a template with `{{date}}` could lose its whole block. When the properties can't be read, for example because of a merge conflict, nothing is written, and **Edit properties**, **Add property** or a click on a database cell says so at once.
- What you type in a property stays as typed. `Sprint #3` was cut to `Sprint`, and a link in brackets became a list. Numbers are shown and saved the way you write them, in properties and in databases, so version 1.10 stays 1.10 and a search for `[version:1.10]` finds it. A canvas or a database no longer gets a property written into its file.
- Fixed: a card dropped on a board column of links got the full path of the file on your computer. It gets the link, as the other notes in the column have it, and so does a note made with **New** in that column.
- Fixed: renaming a tag that is written in quotes, as in `tags: ["#work"]`, could damage the properties of every note that used it.
- Fixed: a tag in quotes was listed as `##work` beside `#work`, and a click on it found nothing. It is the same tag.
- Fixed: in Live, Escape in the title above a note did not cancel, and the next click renamed the file. Escape puts the old title back.
- Fixed: a word after `^` in the middle of a line, and a `^2` that ended a line in a formula, were missing in Live and Preview. Only a block ID at the end of a line of text is hidden. In a note that begins with a `---` that is no property block, Preview shows links and tags as such.
- Fixed: after a code block that starts on a list item's line, Preview showed links and tags as plain text, and **Copy link to block** gave a link to the wrong block. The ID is no longer written inside a fenced code block or a formula.
- **Extract this heading** leaves the blank lines above the next heading, and the new note no longer ends with an extra one.
- **Saving paused** goes away once you have chosen a version. When a `rista:` link asks to add text to a note, you see the text before you agree, and the question comes in front of your other windows.

### Settings beside the note

- Settings opens in its own window. Move it, resize it and keep writing while it is open. Each vault has its own, named in the title, and it closes with its workspace. Escape, **⌘W** and the close button keep what you have chosen.
- **Note style** in **Vault preferences** follows the open note. Classes you have chosen but not saved stay with their note, and saving keeps your place in the text.
- **Preview on note** in the **Theme gallery** keeps the gallery open, and the next theme you pick shows at once. **Stop preview** or Escape takes it off.
- The scope for toolbars and panels is now called **Workspace window**.
- With large text in a small window, Settings shows the names of its pages and settings in full, and every button is inside the window. **Transfer preferences** and **Vault preferences** use the same names as the other pages.
- With the keyboard, the page follows, so the setting you are at is in view, also in the theme editor and the plugin directory. A switch that is on shows that it has the keyboard, and nothing moves as you go from one setting to the next. Every choice in the theme editor can be reached with Tab.
- In a small window with large text, the patterns under **Daily notes and templates** and the values in the theme editor are whole. **Set up…** opens one window however often you press it.
- Fixed: a folder or date format still being typed in Settings was lost when the window closed, when Rísta quit, or when the vault or scope changed.

### iPhone, iPad and Android

- iPhone and iPad: if a saved workspace can't be read after an update, Rísta keeps the old file, says so and opens a new workspace. Unsaved edits stay under **Recover drafts**.
- iPhone and iPad: the app icon fills its shape, and iOS can ask for permission when you save a picture from a preview.
- Android: the launcher icon is the carved R, with a themed version on Android 13 and later. The navigation buttons on Android 8.0 are visible in the light appearance.
- Android: drafts, history and copies of opened notes are left out of backup and of transfer to a new phone. Save your drafts before you change phones.

### Linux and Windows

- Linux: `æ`, `ø`, `å` and other letters outside ASCII type themselves in Source and Split. With a Norwegian layout they came out as quotes and brackets.
- Linux: the close button is whole when the window does not fill the screen. A right-click on a tab opens only the tab's menu, and lines from a file with Windows line endings no longer end in a small box.
- Windows: `rista://` links open the note they name when Rísta is not already running. Before, every such link was refused without a word.
- Windows: Rísta needs no separate Visual C++ runtime, and starting it from the Start menu does not leave a console window open. Opening a note from Explorer or a `rista://` link while Rísta already runs says why it cannot.
- Windows: a note, board or plugin in a vault can no longer make Rísta connect to a server with your login by naming a file there, such as `//server/share/tide.mp3`. The file is shown as not found, and a link to it is not opened. An SVG picture is an exception for now: text inside it can still name such a file.
- Windows: search, the file filter, the agenda filter, the quick switcher and `rista query` find a note by its folder when you type `/`. A folder typed with `\` in Settings, a template or a rename is understood, and attachments in folders can be renamed.
- Windows: paths on a drive are shown without `\\?\`, and your own folder as `~`. **Show in folder** works after a site export, and so does **Open extensions folder** with a vault open.
- Windows: a terminal tab with Git Bash or cmd.exe starts, in the vault. Agents installed with npm start. The terminal uses Consolas by default.
- Windows: publishing also stops when text names the vault's own folder in quotes or brackets, as on a Mac. Web page names for notes in folders are the same on every system.
- Windows: Rísta has its icon and name in the Start menu, the taskbar, **Open with** and **Installed apps**, and Markdown files that open with it have its icon. **Open in default app** works for pictures, and a new window no longer begins above the screen.
- Linux and Windows: when a link or a note from the file manager starts Rísta, your tabs and the window's size come back first, and the note opens beside them. Before, they were forgotten. On Windows the window's place comes back too, but with displays of different scale it can open on the first one. On Linux the window manager chooses it.
- Linux: when the system can't show a file dialog, Rísta says so and names what is missing. Before, **Open folder**, **Save as** and most other choices of a file or folder did nothing. The package now recommends a file chooser.
- Linux: every window has Rísta's icon, for desktops that take it from the window.
- The Linux package says how much space it needs, and removing Rísta on Windows leaves no empty registry keys.

### On Mac, Linux and Windows

- Mac: `à`, `è` and other letters that start with a dead key can be typed in Source and Split. The key wrote a pair of backticks. On Windows and Linux, a dead key such as `~` or `¨` followed by space writes its sign once.
- Mac: the Window menu lists every window by the name of its vault. On Linux and Windows the window's title is that name and the app's, such as “Work – Rísta”.
- Fixed: a tab whose file is missing at start is kept in its pane, as when a disk isn't connected or a sync service hasn't brought the file yet. It comes back at the next start with the file there, or when you open a vault that was missing or empty. Rísta says so the first time, and lets the tab go after ten starts, or when you open another vault. Before, one start without the file was enough to lose the tab.
- Fixed on Mac, Windows and Linux with X11: a window that is too large for its display, for example after you chose a larger scale, opens at a size that fits. One from a display that is gone, or with its title bar behind the Dock, opens where you can reach it.
- Fixed: **Save as** with a name without an ending gives the file the ending the note has. Before, the copy was not listed as a note. If a file already has that name, it is not replaced and a message says so.
- Fixed: a wide picture fits the text column in Live, and at once when you switch to Preview, and links in the paragraph you are writing take the colours of a theme you switch to.
- Fixed: text files other than notes open in the fixed-width font. A link to a note on a board card opens the note, and a tag in a folder's introduction searches for it.
- Fixed: dragging a card on a board by a link in it only moves the card. Drawing an edge, resizing or panning over a web link no longer opens it.
- Fixed: the foot of g, p and y was cut off in an open table cell. In Split and Preview, Tab in the last cell adds a row you can write in at once.
- Fixed: in Live, a click in the search field of a database puts the keyboard there. It opened the text of the database, and so did a drag that began in the field, or in an open cell, and ended outside it. In a card on a board, Backspace or an arrow key in that field no longer deletes or moves the card. An open board shows at once what another program changed in it.
- Fixed: the ring around a property that has the keyboard no longer moves its text or the rows below.
- A picture that can't be read, or a missing one written as `![](tide.png)`, says so with its name. Before, there was an empty space. A missing `![[tide.png]]` is still a link that says so when you click it. In the text of a note in Preview, a picture on the web that can't be fetched says so too. A picture with a size, as in `![[tide.png\|60]]`, shows in a table. A property with several lines is shown on one line above the note and in **Edit properties**.
- The preview of a link goes away when you open the link, the tooltip of a property no longer covers its window, and a long vault name is cut off in the sidebar so its arrow and search stay in view. In a narrow pane or with large text, the search field of a database moves to its own line and no longer covers **+ View**. Settings shows only problems you have not seen yet. **Close all tabs** and **Close other tabs** count only the tabs that closed.

### For development

- Pull requests and main build and test Rísta on Ubuntu 24.04 and Windows as well as macOS, and the Android app on Android 8.0 and 16.
- Linux and Windows packages are built, installed, installed again over themselves and removed on a runner before anyone can publish them. They are experimental and unsigned, and publishing them takes a separate approval.
- Local scripts check, sign and send an exact commit on `main` to TestFlight and to internal testing on Google Play, with separate approval for upload and distribution. No build has been sent yet.
- `scripts/dev/acceptance.py` guides the checks that need a trackpad, a temporary macOS account or two Macs with a sync provider. See [physical checks](docs/physical-checks.md).
- `design/tokens.css` starts with the default palette. A web page that sets `data-rista-theme` on its root element now gets the palette it names. Before, Graphite replaced every palette written before it in the file, and only Mono came after.

The downloadable ZIP and DMG are for Apple Silicon Macs. Linux and Windows packages are experimental and unsigned, and the release notes name them if they are there. The [platform guides](docs/README.md) cover them and the separate mobile projects.

## v0.7.0 — 2026-12-19

### Menus and messages

- Suggestions after `/`, `[[`, `#` and `:` open in one menu at the reading size. Blocks are grouped under **Text**, **Lists**, **Blocks** and **Insert**, each with an icon and the Markdown that makes it, or its shortcut when you have set one. Typing ranks the rows, so `/ta` offers **Table** first.
- A link suggestion shows the note's folder and, for the selected row, how the note begins. A name no note has yet offers a **New note** row that writes the link.
- Return and Tab choose the selected suggestion in Live as in Source. Up, Down and Escape belong to the menu while it is open. In Vim mode the first Escape closes the menu and the second leaves Insert.
- Messages have an icon. A message about something that failed is marked, and stays until you close it, also when a later message has come and gone. **Undo** sits on the message after a move, a rename and moving an Inbox note to the trash, **Show** after Save as and Export, and **Open** after saving a web clip.
- Paths in messages, the recent vaults list, **Import notes** and preference transfer are told from the vault when they are inside it, and otherwise start with `~` and drop folders from the middle when long. The whole path is in the tooltip. The agent's change review names the file from the vault with every folder kept.
- Selecting text in the first block of a note opens the toolbar below the text, clear of the title and the properties.

### Editing in place

- Databases: click a cell in a table to change it where it stands, with no dialog. A column with a few values offers them under the cell, a list takes one value at a time, a date opens the day picker and a tick box changes with one click. Return writes and moves down, Tab moves to the next cell, Shift with either goes back, and Escape leaves the value as it was. A number stays a number, and an emptied cell removes the property.
- Tables in a note: click a cell in Live to write in it. Return and Tab move on, Tab in the last cell adds a row, and Escape cancels. A handle at the start of a row and above a column heading, or a right-click, opens a menu to insert, move and delete rows and columns. The table is written back with its columns lined up.
- Rename a file or folder in the file tree: press F2, or choose **Rename**, and the name becomes a field. **Move…** keeps the window that reviews links before moving to another folder.
- **Filter** in a database opens one small window with the property, the condition and the value. Return adds the filter.
- When a database has more views than a narrow window has room for, the rest are under **N more** beside the tabs.

### Graph and first impressions

- The graph has its choices on the graph: a button beside search opens **Colour by** folder or tag, **Links away** for a local graph, and switches for notes without links, notes not written yet and images. The choices are kept, per vault when you set them there, and are also under **Settings → Workspace**. A note nothing links to is dimmer than a linked one, and the line under the map says how many notes the switches hide.
- With no vault open, the start actions stand beside your recent vaults, each with the day it was last opened. Drop a folder from Finder on the page to open it as a vault, or a file to open the file.
- An empty canvas says what goes on it and has buttons for a text, file and link card. **Plugins**, **Plugin directory** and **Style snippets** say what belongs there and how to add it while they are empty.
- **Workspace presets** are cards with a picture of the layout: sidebar, page or two views, and inspector. The card you have chosen follows the changes you make below it.
- A picture opens whole in its pane, with its size in pixels and its place in the folder under it. Zoom in and out, show it at its actual size or fit it again from the buttons there, or with ⌘+, ⌘− and ⌘0. The arrows show the previous and next picture in the folder, in the same tab. A photo smaller than the pane keeps its own size.

### Move and merge

- The **Theme gallery** is a page of Settings, under **Appearance**. **Preview on note** puts Settings away and leaves a small bar under the note, and **Back to gallery** returns to the same theme. Nothing opens on top of Settings any more.
- **Run a tool…** picks a command-line tool the way the command palette picks a command: type part of its name and press Return. Tools are also in the command palette, and under the wrench in the terminal panel. The separate Tools window is gone. Extensions that could not be loaded are listed under the tools, each with its reason.
- Right-click a file or folder and choose **Run tool here…** to start a tool from that place. The file menu keeps what goes to the clipboard in a group of its own.
- **Tasks** in the inspector lists the open tasks of the note in front, in the order they are written. **All tasks** opens the Tasks page for the whole vault.
- **Extensions** in Settings has a tab for each kind: **Plugins**, **Directory** and **Snippets**.
- Settings that a vault brought from Obsidian are reviewed under **Maintenance → Compatibility**, above the findings, and imported from there. The first time such a vault opens, a message offers the review and waits until you answer, close it or open the page yourself. The separate import window is gone.
- **Panels** in Settings: drag a panel by its name to another place. In the inspector each box is one section, a panel dropped on another joins it as a tab, and a panel dropped between two boxes gets a section of its own. The arrows on a row do the same from the keyboard, and say what the next step is. A height is set with **−** and **+** on the row.
- Folded properties name what each value belongs to, such as `status draft` and `due 3 Dec`. Tags, links to notes and ticked boxes stand on their own. Dates follow the language of the app, with today, tomorrow and yesterday in words and the written date in the tooltip.
- **Vault preferences** are listed under the settings page that changes them, and each heading opens that page. What a menu or a command sets is listed last.

### Obsidian habits

- Tasks written for the Tasks plugin are read as they are: `📅` due, `⏳` scheduled and `🛫` start dates, `⏫` and `🔽` priorities, `🔁 every day`, `every week` and `every month`, and the same as Dataview fields such as `[due:: 2027-01-04]`. They show in **Tasks**, the inspector and reminders with no conversion.
- A change answers in the notation the line already has. A new date on a `📅` line stays a `📅` date, a Dataview line keeps its brackets, and a line with no plan takes the notation of the other tasks in its note. Ids, tags, created dates and anything else on the line stay where they are.
- Ticking a Tasks or Dataview line writes the day it was done, `✅ 2027-01-04` or `[completion:: 2027-01-04]`, and unticking takes it away. A repeating line moves all its dates to the next occurrence and stays open. A rule Rísta cannot move, such as `every 2 weeks`, is left alone: the task stays open and a message says why.
- A list item with items under it folds like a heading. Rest the pointer on the item for the arrow, or reach it with Tab. A folded item shows a count of what it hides, and a jump to a hidden line opens it.
- `![[Board.canvas]]` shows the board in the note as a small drawing: its cards with their first words, its groups and its connections. Click it to open the board. `![[Board.canvas|400]]` sets the height.
- `![[tide.mp3]]` plays in the note on macOS, with play, pause and the time. A video such as `![[crossing.mov]]` is shown by name with a button that opens it in its own app.
- The **Tasks** page keeps its rows at reading width in a wide window.

### Speed and final pass

- A note that another app changes shows the change after a tenth of a second instead of a quarter. A burst of files, such as a sync or a switch of branch, still waits a quarter of a second and is read once.
- **Inbox** and the lists in **Maintenance** end at reading width in a wide window. **Attachments** keeps the whole width, and a selected picture shows small beside its name.
- The tooltips on the sidebar's icon row name their shortcuts, and follow a shortcut you have changed.
- **Website** in Export starts with the open note chosen and set as the home page.
- A daily note's folded properties leave out a `date`, `day` or `created` that only repeats the day in the note's name.
- An agent's answer reads at the size of a note, and its plan and tool calls are quieter. The agent picker lists every agent Rísta knows, says which are installed, and opens the setup instructions for one that is not.
- **Publish** gives a page's size as `12.4 KB` instead of a count of bytes.
- The windows for a new formula and for editing one list the functions and methods an expression may use.
- For development: the performance probe times the handling of a key or a scroll step and the work of drawing the frame apart from the wait for the display, reports the phases of startup, and fails on a missed budget with `--budget`. The checks on a pull request now compile the probe.

### Security

- Nine of the libraries Rísta is built with, among them `rustls`, `tokio`, `serde_json` and `pulldown-cmark`, are updated to versions without known security advisories.

The downloadable ZIP and DMG are for Apple Silicon Macs. The [platform guides](docs/README.md) cover the separate mobile projects and experimental Linux and Windows builds.

## v0.6.0 — 2026-12-18

### Look and reading

- Read and write at 16 px with more air between lines. Live and Preview now share the same spacing, so text stays in place when you switch. ⌘0 returns an older profile to the new size.
- See one calm accent: Graphite uses Fjord blue for links, focus, today, the current heading and checked tasks. Folder icons are neutral by default. Turn folder colours back on in **Arrange panels**.
- Covers are rounded images inside the reading column, callouts use a soft fill without a border, and collapsed properties show their values as small tags. Animated GIF covers show their first frame.
- Shorter toolbars: rarely used tools moved to the **…** menus, where they can be pinned from Settings. File path, Terminal and Tools left the status bar and can be pinned back the same way. Customised toolbars stay as they were.
- The folder path is plain text, the file tree and calendar line up, and table columns follow their contents.
- Zen mode hides the path, page tools, heading rail and backlinks.
- Rest the pointer on the heading marks at a note's edge to see the headings by name, and click one to go there. With notes side by side, the tool icons of the pane you are not in step back.

### Settings, dialogs and menus

- Dialogs share one look: the same title row, three widths, and **Cancel** before the action. Every menu row has an icon, a name and its shortcut. Messages appear in a small card above the status bar and go away by themselves.
- Settings is one window in the middle of the app, with search and twelve categories. Vault preferences, typography, workspace presets, saved layouts, panel arrangement, preference transfer and plugins are pages in it. Pick a palette from cards drawn in its own colours.
- The command palette has a single frame and a visible selected row in every dark palette. The selection toolbar opens beside the selected text.
- Type a date in words or digits, or click a day, in **Go to date**, **Schedule task** and **Due date**. A line under the field names the day it means.
- **⌘N** opens an empty note at once. **New canvas** is in the Notes **…** menu, the File menu and the palette. Recent vaults are a menu under the vault name.
- Rísta's items in the macOS menus follow the app's language. The titles File, Edit, View and Window stay English, because macOS finds them by name to add its own items.

### Pages, databases and export

- Databases: right-click a view's tab or a column heading for its choices. **Filter**, **+ View** and **+** open menus. File fields read as words, and a filter reads as a sentence above the rows. Tables scroll sideways, the timeline has a day axis, and an empty view says why it is empty.
- **Tasks** and **Inbox** are pages beside your notes. A new **Maintenance** page gathers broken links, attachments, vault compatibility and deleted files.
- One **Export** window covers PDF, HTML, Word, web page and website. A note's **…** menu offers **Export…**, **Page history**, **Insert template…** and **Merge into another note…**.
- **Show tags**, **Show outline** and **Show backlinks** open the inspector, and **Edit properties** opens the properties in the note.

### Writing and finding

- Find in a note sits in the note's header with a count and arrows, so the text stays in place. PDFs have the same Find, page margins and icon tools.
- Suggestions after `/` and `[[` describe each row in words, show a note's folder and colour only the letters you typed. Hover a link to see the note's name, folder and first lines.
- Live dims links to notes that do not exist, colours footnotes the note defines and typesets a formula written on one line. Code blocks are coloured for Bash, CSS, HTML, JavaScript, Python, Rust, TOML, TypeScript and YAML.
- Vault search shows its options and order. Graph dots grow with a note's links, and an image card on a canvas shows the whole picture.

### Fixes

- Fix strikethrough, which was invisible in Live.
- Fix a crash on right-click in Source, **Bold** changing properties, and a sidebar search button that sat outside the sidebar.

The downloadable ZIP and DMG are for Apple Silicon Macs. The [platform guides](docs/README.md) cover the separate mobile projects and experimental Linux and Windows builds.

## v0.5.0 — 2026-12-15

### Writing and navigation

- Start typing from Welcome before choosing where to save, or explore a copy of the Coast Journal example vault.
- Select across blocks in Live, switch to Source without losing your selection, and find and replace across a whole note.
- Follow the current section in the outline, focus on a sentence, set writing goals and review prose locally.
- Search settings and shortcuts. Adjust typography, spacing and density, and preview themes on your own notes.
- Personalise Home and folder pages. Arrange the sidebar, inspector and toolbars, then save or share the layout as a workspace preset.
- Distinguish same-named notes by folder in tabs, link reports and the graph. Review proposed edits in the Agent panel before applying them.

### Capture and organisation

- Capture text, links and attachments from the macOS menu bar or Share menu. Review web clips before saving them as Markdown.
- Plan recurring tasks with due dates and reminders in the agenda. Preview templates and set rules for folders and periodic notes.
- Choose the extra notes on a busy calendar day with controls such as **+4 more**. Clicking the date or its empty space still opens or creates a daily note.
- Check vault compatibility and preview local Markdown imports from Apple Notes, Bear and Notion. View supported Base and Dataview reports.
- Browse attachments and review link updates when moving files. Compare external edits, keep both versions or recover a local draft.

### Export and extensions

- Export a note as PDF, standalone HTML or an editable Word document. Preview and publish selected notes as a local static site.
- Transfer selected preferences between installations. Review plugin permissions per vault and restore earlier plugin versions.
- Query notes, update tasks and apply templates from the command line.

The downloadable ZIP and DMG are for Apple Silicon Macs. The [platform guides](docs/README.md) cover the separate mobile projects and experimental Linux and Windows builds.

## v0.4.0 — 2026-11-28

- Add a native **Live Preview (WYSIWYG)** Markdown editor (`ViewMode::Live`, now the default view mode) with borderless inline block editing, live heading/task/list/blockquote/callout/table rendering, blank-line insertion, `Backspace` block merging, and exact left-edge alignment between active and rendered text.
- Add document-level **Undo / Redo** (`⌘Z` / `⌘⇧Z` and `Ctrl+Z` / `Ctrl+Y`) in Live Preview with typing-burst coalescing, structural checkpoints, and cursor/block restoration.
- Add an elevated floating inline formatting toolbar on text selection (`B`, `I`, `S`, `Code`, `Highlight`, `Wikilink`, `H2`, `Ask Agent`) with zero layout jump and UTF-8 safe delimiter toggling.
- Refresh the Nordic workspace chrome: flush tab bar aligned over the editor canvas, collapsible properties card, floating editor mode pill, and heading minimap.
- Show real body-prose snippets in the Quick Switcher (skipping frontmatter, callout headers, and redundant title headings) and support `>` command filtering (`>local graph`, `>toggle agent`, `>view: split`, `>settings`) without duplicate Create buttons.
- Style Global Search (`⌘⇧F`) filter operators (`tag:`, `path:`, `file:`, `task:`, `-`) as mineral pills and border the preview `Open L#` button.
- Widen the Settings sheet so `Default view` and all segmented controls render cleanly without truncation in both Dark and Light themes.
- Preserve document-level link and image reference definitions across Live Preview fragments and strip Setext heading underlines cleanly during inline editing.
- Release-candidate builds were tested on Apple Silicon with macOS 27; the published update path is checked after release. macOS 13 remains the declared minimum but is not tested.

## v0.3.0 — 2026-11-22

- Add Quick Capture (`⌘⇧I`) and an Inbox view to triage captured notes. `rista inbox` captures from the command line.
- Open recent vaults from the command palette.
- Add typewriter mode, which keeps the caret at the vertical middle of the editor.
- Add a timeline view for `.base` files, with dated items on a month-labelled axis.
- Preview a history snapshot as a diff against the current note before restoring it.
- Add a link health report for broken links and orphan notes, from the command palette.
- Show type-aware controls in the properties dialog: toggles for booleans, date pickers, and chips for recurring values and existing keys.
- Find unused image attachments from the command palette, largest first.
- Replace text across the project from the find dialog, with a confirmation step and a history snapshot for each changed file.
- Make the local graph readable: it shows only notes within the depth setting, labels every note, and can colour nodes by folder or tag.
- List only installed agents in the agent panel.
- Speed up large vaults: saves and file changes now refresh only the notes that changed.
- Keep large Canvas boards smooth when zoomed out: below 35% zoom, cards paint as flat shapes and edges as straight lines from a cached plan, with no dot grid, arrowheads or labels. Selecting and moving cards works as before.
- Show the size of each attached context file on its chip in the Agent panel.
- Add Accept all and Reject all for several proposed file changes, and one Undo agent changes action that reverts every file accepted in the last turn, or refuses when a file changed since.
- Replace raw agent errors with one short English or Norwegian line with the fix, for an agent that exits at once, a missing login, or a failed handshake; the raw output stays behind Details.
- Add **Carry over unfinished tasks** to the command palette: pick open tasks from the last seven daily notes, copy them to today's note under `## Carried over` (`## Overført`) with a link back, and mark them `- [x] … (moved to [[today]])` in their sources, as one undoable transaction.
- Add **Schedule task…** (`⌘⇧M`, the command palette, and the editor's right-click menu on a task): move the open task on the caret line, or the tasks in a selection, to today, tomorrow, this week, next week, or a typed date. They land under `## Scheduled` (`## Planlagt`) in the daily or weekly note, created from its template if missing, with a link back, and are marked `- [x] … (moved to [[note]])` in the source, as one undoable transaction.
- Add **Go to date…** to the command palette: type an ISO date, `today`, `next friday`, `3 days ago`, `in 2 weeks`, or the Norwegian equivalents, see the resolved day, and open or create its daily note.
- Give the Carry over, Schedule and Go to date dialogs Cancel and confirm buttons, read `this week`/`next week` (and `denne uka`/`neste uke`) in the date box, and show today's date as its example.
- Polish dialogs and views: Cancel never confirms in the Extract and Merge dialogs, `.base` table headers and summaries line up with their columns, Find in project shows Match case as a toggle, the carry-over list shows readable task text, Canvas edge labels sit above cards, and the Zen breadcrumb lines up with the text.
- Release-candidate builds were tested on Apple Silicon with macOS 27; the published update path is checked after release. macOS 13 remains the declared minimum but is not tested.

## v0.2.0 — 2026-10-16

- Split the editor into panes with tab groups, drag tabs between panes, move tabs to new windows from the tab menu, open independent workspace windows, and save and restore workspace layouts.
- Add native JSON Canvas boards: text, file, link and group cards, edges with labels, pinch and scroll navigation, and source-preserving saves of unknown fields.
- Add advanced vault search operators and live query blocks embedded in notes.
- Add customizable hotkeys, bookmark groups and saved searches, offline spell checking, Vim mode, and style snippets.
- Open PDFs in read-only tabs, embed PDF pages in notes, and export formatted notes as PDF.
- Merge notes and extract headings with the transactional Note Composer, which also retargets links and Canvas references, with multi-file undo.
- Add the `rista` command-line tool and `rista://` URLs, import settings from an Obsidian vault with a read-only preview, and resize images by dragging in the preview.
- Read notes in a centred 720px column at 16px by default, with real link styling, aligned table columns, and callouts at body size.
- Calm the chrome: fewer title-bar buttons, a shorter sidebar header, recent notes first in the command palette, and Appearance first in Settings.
- Polish Canvas boards: tinted coloured cards, one title per file card, no properties table inside cards, a subtle dot grid, groups drawn behind their cards and edges, and boards that open fitted.
- Fix the editor font falling back to a proportional face when SF Mono is unavailable, pinch zoom after keyboard input on boards, and the original segmented tab and view-mode chrome.
- Run on Linux x86_64 with Ctrl shortcuts, a client-drawn title bar, and a desktop entry, tested on Ubuntu 24.04 with GNOME. aarch64 Linux builds and passes the tests but was not run. Linux is not yet a supported platform; see the README.

## v0.1.7 — 2026-10-08

- Make Graphite the default theme and rename the original palette Slate, preserving saved selections.
- Add light and dark Gruvbox, Nord, Solarized, and Catppuccin palettes, bringing the total to 18 variants.
- Show the native macOS About panel with the app logo, version, and Henrik Øgård's copyright credit.
- Align the right dock with the editor and let remaining panes fill its height when other panes close.
- Add Codex, Claude, OpenCode, and Grok-through-OpenCode agent presets alongside Vibe, with bilingual setup guidance and improved macOS executable discovery.
- Support agent-advertised model selection, pending-switch safeguards, and recovery from rejected model changes. Agent tools and authentication remain separate installations; authenticated provider sessions are not verified in this release.

## v0.1.6 — 2026-10-08

- Add paired Graphite and Mono monochrome palettes.
- Preserve terminal ANSI blue, magenta, and cyan colors across palettes.
- Refine explorer search and keep graph search outside the canvas.
- Align document and terminal tab icon and label spacing.
- Add bottom status-bar padding and fix preview-tab promotion and focus restoration.

## v0.1.5 — 2026-10-08

- Dock the local graph beside the editor; it follows the active note.
- Add a native Agent panel for Agent Client Protocol agents: streaming responses, active-note context, permission prompts, and reviewable file changes. Includes a Vibe preset; agents can also be configured in JSON extensions.
- Rewrite the README as a feature overview with light and dark screenshots.

## v0.1.2 — 2026-10-07

- Prepare the macOS release pipeline for Developer ID signing, notarization, and stapling of the app and DMG; Apple acceptance and installed-artifact validation are still pending.
- Add a compressed DMG alongside the ZIP, with checksums generated after final packaging.

## v0.1.1 — 2026-10-07

- Added the MIT license with copyright attributed to Henrik Øgård, also included in the macOS bundle.
- Replaced the multicolour icon with the carved R identity, light/dark brand assets, and a full-resolution macOS iconset.
- Rewrote current product, architecture, release, and QA documentation; archived superseded plans with clear historical labels.

## v0.1.0 — 2026-10-07

First release of the native Rust/GPUI application.

- Single-binary Rust 2021 app built with `gpui-kit` 0.7.
- Native opening for `.md` and `.markdown` standalone documents and vault workflows, including Finder/Dock reopen after the last window closes.
- Multi-tab editing with autosave, byte-baseline external-change protection, and Markdown preview.
- Vault indexing, wikilink aliases, note/link graph, vault-local history and trash, and YAML `.base` views with queries, formulas, relations, and rollups.
- Preview support for headings, local images, cover/banner content, callouts, wiki-note transclusion, base embeds, and a subset of math notation.
- Versioned release assets: `Rista-0.1.0.zip`, `SHA256SUMS`, and `appcast.xml`.

The package was tested on Apple Silicon macOS and declares macOS 13 as its minimum; not every OS version has been tested. This build is ad hoc signed and not notarized; Linux and Windows packages are not verified. See the [documentation index](docs/README.md) for architecture, release, test, and roadmap notes.
