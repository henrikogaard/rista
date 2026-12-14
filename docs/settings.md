# Find and change settings

Open **Settings** with ⌘, on macOS. The search field has focus. You can
type either English or Norwegian, even if the menus use the other language.
Try `soft wrap`, `tekstbryting`, `innrykk` or `zoom`. A search can combine
a category with a keyword, such as `editor wrap`.

Use ↑ and ↓ to select a result, then Return to focus its control. Use Space
on a switch or a choice, and Tab or Shift-Tab to move between controls.
The category name beside **Results** opens related controls. Choose
**Results** to return to your search and selected row. Clear the field to
browse all categories.

Search for **Vault preferences**, **Writing typography** or **Theme gallery**
to open the panel directly. They are also in **General**, **Typography**
and **Appearance**, respectively. Matching keyboard shortcuts appear below
the panel in search results.

The command palette (⌘K) also has a **Settings** group. Choose a setting
there to go straight to its control. For example, **Editor · Soft wrap**
opens the switch.

## Try a change

Keep a note open while you adjust its appearance. Settings makes room for
the page, temporarily hiding side panels when necessary. Choose **Appearance**
to try a light or dark palette, **Typography** for note or interface text
size, or **Workspace** for density. A note with its own
[style snippet](style-snippets.md) can override an app font or text size.

Changes save immediately. When a control differs from its built-in default,
**Reset** appears below it with the value it will restore. **Cancel preview** restores the visual choices you changed since
opening Settings or choosing **Keep changes**. It leaves other changes,
such as a new shortcut or attachment folder, in place. Closing Settings
with Escape or the close button keeps your choices and returns focus to
the workspace.

View mode applies to the active pane. With a vault open, appearance and
shortcut changes apply to that vault. **Vault preferences** shows the source
of each value. Choose **Use app value** to remove a vault override.
Use the back arrow or Escape to return to the same search. See [inheritance and reset](vault-settings-import.md#inheritance-and-reset)
for app defaults and vault overrides. Language applies across vaults.

**Files and attachments** and **Daily notes and templates** use
paths relative to each vault. Leave a note folder empty to use the vault
root. Press Return or leave a text field to save a valid entry. An inline
warning marks an invalid folder. The last valid folder stays in use.

## Customize the toolbars and status bar

Open **Toolbars and status bar** or search for `toolbar` or `verktøylinje`.
Each window remembers its own choices, including when you save a workspace.

- Choose **Hide** to remove a button or a status item. Its shortcut still
  works. Choose **Pin** at the end of its group to put it back.
- Use **Move up** and **Move down** to move a pinned item left or right.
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

**Keyboard shortcuts** focuses its own filter. Press Return after filtering
to reach the first matching command. Expand a row with Space to record,
remove or reset its shortcut. The footer shows which vault or app
defaults you are editing. **Reset all** asks you to confirm the scope and
number of custom bindings, including those hidden by the filter. **Reload**
reads the keymap again.

## Local files and tools

**General** changes the menu language. **Extensions** opens the extensions
folder and manages style snippets. **Agents and terminal** links to agent
setup and controls the terminal font and shell. Shell changes apply to new
tabs. See [Extensions and terminal](extensions.md) for local configuration.

**Advanced** opens the folder containing `settings.json` and, if you have
custom shortcuts, `keymap.json`. Quit Rísta before editing these files.
