# Find and change settings

Open **Settings** with ⌘, on macOS, from the app menu, with the Settings
button in the toolbar or from the command palette. Settings has a window of
its own, so you can keep reading and writing while it is open. See
[beside the note](#beside-the-note).

The categories are on the left and the options of the chosen category are
on the right. The search field has focus. You can type either English or
Norwegian, even if the menus use the other language. Try `soft wrap`,
`tekstbryting`, `innrykk` or `zoom`. A search can combine a category with a
keyword, such as `editor wrap`.

With the field empty, ↑ and ↓ walk the categories and Return moves to the
first control on the page. While you search, ↑ and ↓ select a result and
Return opens it. Use Space on a switch or a choice, ← and → between the
choices in a row, and Tab or Shift-Tab to move between controls. Choose
**Results** above an opened result to return to your search and selected row.
Clear the field to return to the category you came from.

Longer pages and tools have a place there too:

| Page | Where | Also opened by |
|---|---|---|
| Vault preferences | **General → Vault preferences → Review…** | Searching for `vault preferences` |
| Transfer preferences | **General → Transfer preferences → Export or import…** | **Transfer preferences…** in the command palette |
| Writing typography | **Typography** | **Writing typography** in the command palette |
| Workspace presets | **Workspace → Workspace presets → Choose…** | **Workspace presets** in the command palette |
| Saved layouts | **Workspace** | The layouts button in the toolbar and the load, rename and delete layout commands |
| Arrange panels | **Panels** | **Arrange panels** in the command palette and the **…** menus of the side panels |
| Theme gallery | **Appearance → Theme gallery → Browse…** | **Theme gallery…** in the command palette |
| Plugins, the plugin directory and style snippets | **Extensions**, one tab for each | **Manage extensions…** under the tools in **Run a tool…** and in the terminal panel |

A page opened from a row shows its category in front of its name. Choose the
category on the left to go back. Results group
matching settings first, then keyboard shortcuts. Choosing a shortcut opens
its binding editor.

The command palette (⌘K) also has a **Settings** group. Choose a setting
there to go straight to its control. For example, **Editor · Soft wrap**
opens the switch.

## Beside the note

The window opens to the right of the workspace when there is room, then to
the left. In front of a workspace that fills the display it keeps to the
right, so part of the note stays visible. Move it and resize it as you like.
It opens in the same place again until you quit Rísta. On Linux the window
manager can choose another place. The workspace keeps its size, panes, side
panels, scroll position and selection, and unsaved text stays where it is.

![A note in Live with the Settings window to the right of it, Graphite Night](screenshots/settings-beside-note-dark.png)

The same in [Graphite Day](screenshots/settings-beside-note-light.png). Each
picture is two window captures from 23 December 2026, put together with the
distance the windows had on the screen.

- Press ⌘, again, or choose a setting in the command palette, to bring the
  same window forward. It goes to the setting you asked for and keeps the
  scope and what you can still cancel. If it is asking you something, it
  stays on that question. Answer it and ask again.
- **Escape**, ⌘W and the close button close it. Your choices are kept and
  the keyboard returns to where it was in the workspace. If another window
  is in front, that one stays in front.
- Escape ends one thing at a time: a prompt, a shortcut being recorded or
  a theme preview goes before the window does.
- Text you are still typing in a field is saved when you leave the field,
  close the window, switch vault or scope, or quit. A folder that is not
  valid is dropped and the last valid one stays.
- Settings never opens by itself when Rísta starts.

Each workspace window has its own Settings. The title names the vault, as in
**Settings – Work**, and the window uses the colours and text size of that
workspace. With two vaults open, each Settings window changes its own. Open
another vault in the workspace and Settings follows: the title changes, the
scope goes back to **This vault**, and what you changed for the first vault
stays there. Close the workspace and its Settings close too. If the
workspace has to stay open because a note could not be saved, so does
Settings. A message about a problem shows in whichever of the two is in
front.

## Choose where changes apply

Settings opens on **This vault** when a vault is open. The selector is at
the top right of the page, with the vault name beside it. Choose
**App defaults** to edit shared values without closing the vault or leaving
the current page. The selection stays in place as you search and move
between pages, including Writing typography and Vault preferences. Pages
with more than one scope group the controls under headings. The selector
only appears where a vault can override an app default.

App defaults update every vault that inherits the setting. If the open note
still looks the same, check **This vault** for an override. **Use app value**
removes that override. **General → Vault preferences** lists the sources of
all vault settings. See [inheritance and reset](vault-settings-import.md#inheritance-and-reset).
With no vault open, Settings edits app defaults directly.

## Try a change

Choose **Appearance** to pick a light or dark palette. Each palette is a
small card drawn in its own colours, and the chosen one carries a tick.
**Typography** shows a sample page beside the font and size controls, and
**Workspace** sets the density. Keep a note open beside Settings to see each
change on your own page as you make it. A note with its own
[style snippet](style-snippets.md) can override an app font or text size.

Changes save immediately. When a control differs from its built-in default,
**Reset** in App defaults shows the value it will restore. **Cancel preview**
restores visual choices in the selected scope since opening Settings or
choosing **Keep changes** there. Each scope has its own preview. Cancelling
a vault change restores inheritance if the value originally came from the
app, even if that default has since changed. It leaves other changes,
such as a new shortcut or attachment folder, in place. Closing Settings
keeps your choices.

**Active pane** covers the note view in the pane you used last.
**Workspace window** covers toolbars and panel layout in the window that
Settings belongs to, including how properties are displayed. Rísta remembers
the panel layout for this vault. **All vaults** covers language, Vim mode,
spelling, extraction and terminal settings. Search spell-check languages by the name shown in
your interface language or the language code, such as `en_CA`.
Changes to app shortcuts preserve active vault bindings.

**Files and attachments** and **Daily notes and templates** use
paths relative to each vault. Leave a note folder empty to use the vault
root. Press Return or leave a text field to save a valid entry. An inline
warning marks an invalid folder. The last valid folder stays in use.
**Daily notes and templates** lists the six kinds of dated note in one
table, with the folder, the file name pattern and the next file each would
create. As you type a date format, that file name follows what the pattern
would produce today.

## Customize the toolbars and status bar

Open **Toolbars and status bar** or search for `toolbar` or `verktøylinje`.
Each window remembers its own choices, including when you save a workspace.
The original pins are short. Workspace and document tools without a pin wait
in the **…** menu at the end of their bar. Hiding every tool in a bar hides
its menu too. A window that still has every version 0.5 pin in the original
order moves to the shorter list. Any other selection stays as it was.

- Turn an item's switch off to move it to the **…** menu, or to hide it
  from the status bar. Its shortcut still works. Turn the
  switch back on at the end of its group to show it again.
- Hover over a pinned item or press Tab to reveal **Move up** and
  **Move down**. These actions move the item left or right.
  You can adjust each view mode, readable width, backlinks and properties
  independently. The Settings button stays available.
- **Reset toolbars and status bar** restores the original pins and order.
  It leaves **Show developer tools** as you set it.

Use **Zen** beside a [writing figure](writing-goals.md) to show or hide it
in Zen mode independently of its status bar pin. Open **Writing goals**
from the command palette to set targets.

Turn off **Show developer tools** for a writing window. This hides Agent,
Terminal, Tools and the command-line installer, including their menu and
selection actions. Their shortcuts no longer open those tools in this
window. A key combination that also maps to another command on your
keyboard can still run that command. Existing processes continue running.

To restore access, press ⌘, and search for
`agent` or `terminal`. Open **Toolbars and status bar** and turn the switch
back on. Your pins and custom shortcuts are preserved.

## Find a keyboard shortcut

Search for the command name, its identifier or its current shortcut.
For example, if you assigned `cmd-alt-9` to **Search vault contents**, try that
key combination as text, `open_project_search` or `Søk i hvelvets innhold`.
In the palette, choose the **Keyboard shortcuts** result to edit the
binding. Choosing the command itself runs it.

**Record** waits for the next shortcut. Escape cancels recording, and so
does going to another window.
**Unbind** removes the current shortcut. **Reset** removes a custom binding,
restoring the app shortcut in a vault or the built-in shortcut in app defaults.

**Keyboard shortcuts** focuses its own filter and lists the commands in
groups: files and notes, dates and tasks, writing, view, finding your way,
and windows and app. A command without keys shows a dash. Press Return
after filtering to reach the first matching command. Expand a row with Space to record,
remove or reset its shortcut. The footer shows which vault or app
defaults you are editing. **Reset all** asks you to confirm the scope and
number of custom bindings, including those hidden by the filter. **Reload**
reads the keymap again.

## Local files and tools

**General** changes the menu language. **Settings folder** there opens the
folder containing `settings.json` and, if you have custom shortcuts,
`keymap.json`. Quit Rísta before editing these files.

**Extensions** opens the extensions folder, reviews what each
[plugin](plugin-api.md) may do in the open vault, browses a
[local plugin directory](plugin-directory.md) and manages style snippets.
The plugin rows need **Show developer tools**. **Agents and terminal**
links to agent setup and controls the terminal font and shell. Shell
changes apply to new tabs. See [Extensions and terminal](extensions.md)
for local configuration.
