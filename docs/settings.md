# Find and change settings

Open **Settings** with ⌘, on macOS. The search field has focus. You can
type either English or Norwegian, even if the menus use the other language.
Try `soft wrap`, `tekstbryting`, `innrykk` or `zoom`. A search can combine
a category with a keyword, such as `editor wrap`.

Use ↑ and ↓ to select a result, then Return to focus its control. Use Space
on a switch or a choice, and Tab or Shift-Tab to move between controls.
The category name beside **Results** opens related controls. Choose
**Results** to edit the same search. Clear the field to browse all categories.

The command palette (⌘K) also has a **Settings** group. Choose a setting
there to go straight to its control. For example, **Editor · Soft wrap**
opens the switch.

## Try a change

Keep a note open while you adjust its appearance. Settings makes room for
the page, temporarily hiding side panels when necessary. Choose **Appearance**
to try a light or dark palette, **Typography** for note or interface text
size, or **Workspace** for density. A note with its own
[style snippet](style-snippets.md) can override an app font or text size.

Changes save immediately. **Reset** restores the default printed beside a
control. **Cancel preview** restores the visual choices you changed since
opening Settings or choosing **Keep changes**. It leaves other changes,
such as a new shortcut or attachment folder, in place. Closing Settings
with Escape or the close button keeps your choices and returns focus to
the workspace.

View mode applies to the active pane. When a control shows a scope,
it tells you where the change applies.
**Files and attachments** and **Daily notes and templates** use
paths relative to each vault. Leave a note folder empty to use the vault
root. Press Return or leave a text field to save a valid entry.

## Find a keyboard shortcut

Search for the command name, its identifier or its current shortcut.
For example, if you assigned `cmd-alt-9` to **Search project**, try that
key combination as text, `open_project_search` or `Søk i prosjektet`.
In the palette, choose the **Keyboard shortcuts** result to edit the
binding. Choosing the command itself runs it.

**Record** waits for the next shortcut. Escape cancels recording.
**Unbind** leaves the command without a shortcut. **Reset** restores the
original binding. Open **Keyboard shortcuts** for **Reset all** and
**Reload**.

## Local files and tools

**General** changes the menu language. **Extensions** opens the extensions
folder and manages style snippets. **Agents and terminal** links to agent
setup and controls the terminal font and shell. Shell changes apply to new
tabs. See [Extensions and terminal](extensions.md) for local configuration.

**Advanced** opens the folder containing `settings.json` and, if you have
custom shortcuts, `keymap.json`. Quit Rísta before editing these files.
