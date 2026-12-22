# Workspace presets

Open a vault, then choose **Workspace presets** from the command palette (⌘K), or open **Settings → Workspace → Workspace presets → Choose…**. The presets are a page of [Settings](settings.md). Each vault has its own presets. Use **Saved layouts** on the Workspace page instead when you want to reopen a saved set of tabs. The layouts button in the toolbar and **Load workspace layout** in the command palette open that list.

| Preset | Starting point |
|---|---|
| Writer | Live editing, both side panels closed and fewer toolbar buttons |
| Knowledge | Outline and links together in the inspector, with properties on a tab |
| Journal | Calendar near the top of the sidebar, with Quick capture in navigation |
| Projects | Home dashboard in navigation and tasks first in the inspector |
| Developer | Source mode and developer controls available |

Each preset is a card with a small picture of its layout. Select a card to preview the arrangement at the width of the workspace window. The miniature shows the sidebar sections, the focused pane’s view and the inspector’s groups and active tabs. Heights of panels that grow with note content are approximate. The preview lists which controls will appear or disappear. At smaller sizes, some controls move into overflow menus and the sidebar may fold away.

**Apply** switches to a preset and the page stays open, with **Applied to the workspace window** beside the button. Adjust the view, controls or sidebar style and choose **Save and apply** to update it. To keep both versions, open **Manage**, enter a new name and choose **Save and use copy**. Leaving the page or closing Settings with Escape before applying leaves the workspace unchanged.

For a more detailed arrangement, use the **Panels** and **Toolbars and status bar** pages first. Back on the presets page, select a preset and choose **Use current layout** to capture panel order, tabs, sizes, toolbar pins and their order, visibility, the current note view and sidebar styling. Save a copy to keep your original preset.

**Reset preset** puts the starting arrangement back in the preview. Nothing changes until you apply it. **Undo last apply** restores both the previous arrangement and the changed preset, including after a restart. Undoing creation of a copy removes that copy. There is one undo step per vault.

## Share a setup

1. Select a preset or choose **Use current layout** and adjust the preview. Open **Manage**. Enter a public name in **Name for a copy or export** or leave it blank to use the selected name. Public names may contain up to 80 letters, numbers, spaces, hyphens, underscores or parentheses.
2. Optionally select **Include current theme names**. This shares the names of the current dark and light themes. Theme files and fonts stay on your machine.
3. Choose **Export setup…**. Inspect the exact JSON, especially names that could identify a project. **Back** lets you change the draft. **Export file…** saves a new local `.json` file without overwriting an existing file or applying the draft.

The file carries the preset kind, note view, sidebar order, visibility, expansion and styling, inspector tabs and sizes, toolbar pins, status bar and Zen figures. The file path control is just a button identifier. No notes, paths, session history, machine IDs, credentials, permissions, commands, developer controls or plugin configuration travel with it. Personal settings such as shortcuts, fonts and style snippets stay local.

## Import a copy

Choose **Manage → Import setup…** in the destination vault. Review the miniature and warnings before choosing **Save and use copy**. The preview follows the size of the workspace window, not of Settings. Rísta skips unavailable panels, limits heights and widths, and closes the inspector and then the sidebar if the page needs the space. You can reopen panels later. Developer controls are hidden in the copy. Nothing is installed, granted access or started.

If both named themes and their required fonts are installed, select **Use themes in this vault** to apply the pair. Otherwise the current themes stay in place. The app's default themes and the light or dark appearance selection stay unchanged.

The suggested name avoids built-ins, existing presets and saved layouts. Repeated imports get separate names. **Back** returns to the presets and leaves the vault alone, and so does closing Settings with Escape. To reverse an import after applying it, reopen **Workspace presets** and choose **Undo last apply**. This removes only the new copy and restores the previous arrangement and any themes the import changed.

### Compatibility and local checks

The file format is `rista-workspace-1` with a 64 KiB limit. Unknown fields, unsupported versions and nonportable toolbar controls are rejected. Unknown inspector IDs are shown as skipped and discarded. [Research](fixtures/workspace-setup/research.json) is a sample with a missing panel and theme pair.

For a repeatable check, use a scratch copy of [Private Archive](fixtures/workspace-setup/Private%20Archive) including its hidden `.rista` folder. It contains a synthetic draft and a launcher for a nonexistent program. Export under a public name, compare the file to the preview and check that neither the draft nor the launcher's identifiers appear. In a second scratch profile, import the sample in a narrow window, cancel, then import twice. Restart and undo the second import. Confirm that the first copy, open notes and saved layouts remain. Repeat with light and dark appearances, English and Norwegian, and Tab, Shift-Tab, Space and Escape.

## What stays open

A preset affects the workspace window Settings belongs to and changes the view only in the focused pane. Other splits and tabs stay in place. Each view keeps its own scroll position. Your choice of expanded, collapsed or hidden note properties stays in effect. Switching leaves note contents, editor history and the ordinary autosave schedule alone. Open Home, Quick capture, the terminal or another tool explicitly when needed.

Presets are stored under `workspace_presets` in the local settings file, keyed by vault path. The catalog does not contain note contents or tab paths. The existing `workspace_layouts` catalog is separate. If another window changes the same vault’s presets while the page is open, open it again before applying changes.
