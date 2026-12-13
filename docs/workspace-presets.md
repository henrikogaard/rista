# Workspace presets

Open a vault, then choose **Workspace presets** from the command palette (⌘K) or the **Workspace layouts** menu. Each vault has its own presets. Use **Load workspace layout** instead when you want to reopen a saved set of tabs.

| Preset | Starting point |
|---|---|
| Writer | Live editing, both side panels closed and fewer toolbar buttons |
| Knowledge | Outline and links together in the inspector, with properties on a tab |
| Journal | Calendar near the top of the sidebar, with Quick capture in navigation |
| Projects | Home dashboard in navigation and tasks first in the inspector |
| Developer | Source mode and developer controls available |

Select a name to preview the arrangement. Change the focused pane’s note view, choose which controls to show, and adjust folder icons, folder colors and sidebar spacing. The miniature shows the panel arrangement and the number of pinned controls. At smaller sizes some controls move into overflow menus.

**Apply** switches to a preset. **Save and apply** updates the selected preset and switches to it. To keep both versions, enter a new name and choose **Save and use copy**. **Cancel** or Escape leaves the workspace unchanged.

For a more detailed arrangement, use **Arrange panels** and the toolbar settings first. In the picker, select a preset and choose **Use current layout** to capture panel order, tabs, sizes, toolbar pins and their order, visibility, the current note view and sidebar styling. Save a copy to keep your original preset.

**Reset preset** puts the starting arrangement back in the preview. You can still cancel. **Undo last apply** restores both the previous arrangement and the changed preset, including after a restart. Undoing creation of a copy removes that copy. There is one undo step per vault.

## What stays open

A preset affects the current window and changes the view only in the focused pane. Other splits and tabs stay in place. Each view keeps its own scroll position. Your choice of expanded, collapsed or hidden note properties stays in effect. Switching leaves note contents, editor history and the ordinary autosave schedule alone. Open Home, Quick capture, the terminal or another tool explicitly when needed.

Presets are stored under `workspace_presets` in the local settings file, keyed by vault path. The catalog does not contain note contents or tab paths. The existing `workspace_layouts` catalog is separate. If another window changes the same vault’s presets while the picker is open, reopen it before applying changes.
