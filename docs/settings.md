# Find and change settings

Open **Settings** with ⌘, on macOS. Settings is one window in the middle
of the workspace. The categories are on the left and the options of the
chosen category are on the right. The search field has focus. You can type
either English or Norwegian, even if the menus use the other language. Try
`soft wrap`, `tekstbryting`, `innrykk` or `zoom`. A search can combine a
category with a keyword, such as `editor wrap`.

With the field empty, ↑ and ↓ walk the categories and Return moves to the
first control on the page. While you search, ↑ and ↓ select a result and
Return opens it. Use Space on a switch or a choice, and Tab or Shift-Tab to
move between controls. Choose **Results** above an opened result to return
to your search and selected row. Clear the field to return to the category
you came from.

Pages that used to be separate dialogs are part of the window:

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
**Workspace** sets the density. The window dims the workspace while it is
open, so close Settings to see a change in your own note. A note with its
own [style snippet](style-snippets.md) can override an app font or text size.

Changes save immediately. When a control differs from its built-in default,
**Reset** in App defaults shows the value it will restore. **Cancel preview**
restores visual choices in the selected scope since opening Settings or
choosing **Keep changes** there. Each scope has its own preview. Cancelling
a vault change restores inheritance if the value originally came from the
app, even if that default has since changed. It leaves other changes,
such as a new shortcut or attachment folder, in place. Closing Settings
with Escape or the close button keeps your choices and returns focus to
the workspace.

**Active pane** covers the note view. **This window** covers toolbars and
panel layout, including how properties are displayed. Rísta remembers the
panel layout for this vault. **All vaults** covers language, Vim mode,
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
For example, if you assigned `cmd-alt-9` to **Search project**, try that
key combination as text, `open_project_search` or `Søk i prosjektet`.
In the palette, choose the **Keyboard shortcuts** result to edit the
binding. Choosing the command itself runs it.

**Record** waits for the next shortcut. Escape cancels recording.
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
