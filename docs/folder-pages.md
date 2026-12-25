# Folder pages

## Return to your work

Open **Home** in the sidebar for the whole vault. Click a project folder for
the same tools scoped to that folder and its descendants. The file and card
groups show direct children. Inbox retains its own capture workflow.

- **Continue writing** opens the most recently visited Markdown note in scope
  for editing. If that note has a visible pinned card, **Continue writing**
  appears on the card. **Recent notes** shows up to five other notes, skipping
  visible pins. Hiding Continue writing puts the newest unpinned note back in
  the recent list. Rísta remembers up to 48 paths
  per vault on this device. In-app moves update them. A missing or ignored path
  is skipped, so an external rename never opens a same-named substitute.
- **Favourites** shows up to five bookmarked Markdown files in sidebar order.
  **Pinned pages** follows the shared list in the introduction.
- **Today’s tasks** shows up to five unchecked items in the configured daily
  note for today, when that note is in scope. **Open tasks** shows up to five
  from other notes, and includes today’s note if you hide Today’s tasks.
  Selecting a task opens its source line.

## My view

Choose **List**, **Cards**, **Gallery** or **Files** separately for each folder.
List uses compact rows. Gallery shows thumbnails where available. Files uses a
sortable table with the explorer’s file filter. Changing the table sort leaves
the sidebar sort unchanged.

Open **Sections** to show or hide groups with the eye and move them with the
arrows. Empty groups collapse automatically. Use Tab to move between controls
and Space to activate one. **Reset my view** removes this folder’s overrides,
restoring the shared layout, default section order and visibility, and inherited
Files and sort preferences. These choices stay in local settings and never
create or edit a note.

## Shared folder content

Click a folder name to open its dashboard; use the disclosure arrow separately.
The page reads ordinary child folders, Markdown notes, `.base` databases, and
images. It refreshes when vault files change. Single-click previews a note;
double-click keeps its tab, and Cmd-click opens a separate tab.

**Edit shared introduction** opens `<folder-name>.md`, or `README.md` when that already
serves as the introduction. Edit its Markdown freely, including existing `.base`
embeds such as `![[Projects.base]]`. A leading H1 matching the page title is hidden
on the dashboard so the title is not repeated; the source remains unchanged.

```yaml
---
title: Studio
icon: LiPalette
description: Projects, references, and work in progress.
cover: attachments/studio.jpg
dashboard:
  layout: gallery
  sort: modified
  pinned:
    - Weekly plan.md
    - Ideas.md
  tag: ""
  status: ""
---
```

`layout` sets the shared default to `list`, `cards` (default) or `gallery`.
`sort` accepts `name` (default), `modified` or `type`. The shared sort, tag and
status filters, and pin controls write to the introduction’s frontmatter,
creating the file if needed. Shared edits can reformat YAML. Pin direct child
Markdown notes by filename. They keep their configured order independently of
sorting, bookmarks and tab pins.

Search is temporary. Choose **Sort and filter** beside the search field to
reveal the shared controls. The number beside the button counts active tag
and status filters. Search and shared filters narrow the object groups,
including pinned pages, and hide personal links and task lists. Clear the search
field and use **Clear filters** to restore the full dashboard.

Cards use frontmatter `title`, `icon`, `description`, `cover`/`banner`, `tags`, and
`status`. A heading/filename and a short text excerpt supply useful defaults.
Tags may be a YAML list or a comma-separated string. Folder cards show a recursive
page count from the vault index. Database cards open the existing `.base` renderer.

An open introduction is edited through its existing buffer (undoable and subject
to normal autosave/conflict detection). Invalid frontmatter and known conflicts
block view saving rather than silently replacing the header. Disk writes use a
read/check/write guard, not atomic compare-and-swap; normal concurrent-writer
limitations still apply.

## Other files

Enable **Show non-Markdown files** in Settings to list images and other regular
files in the tree and folder dashboards. It is off by default; Markdown notes
and `.base` database views remain visible. Hiding files does not delete them,
close their open tabs, or prevent embedded images from rendering.

The folder sort control cycles through name, recently edited, and file type.
The tree sort control also offers file type; folders stay first. Gallery shows
image thumbnails. Non-note filenames retain their extensions.

Images open in the image viewer, which shows the picture whole, zooms it and
steps through the other pictures in the folder. UTF-8 text files up to 256 KB have a read-only
plain-text preview with Copy text. Binary, unsupported, and larger files get an
**Open in default app** action. On macOS, **Quick Look** opens the system preview
for formats such as PDF, office documents, audio, and video when a system
preview provider is available. These are not inline document editors. Other
files are not added to the Markdown task, tag, or link indexes.

## Browse attachments

Open a vault and choose **Browse attachments** in the command palette
(`⌘K`). It opens **Attachments** on the [Maintenance page](#maintenance) and
lists saved attachments largest first, even when the tree hides them. Combine
path words with a type and size range. For example,
`assets type:pdf >500kb <2mb` finds PDFs under paths containing “assets”.
Use `type:image` for all supported image extensions or `type:png` for one.
Sizes use powers of 1024. A number without a unit means bytes.

Select a file with ↑ or ↓ and press Enter, or choose **Open**, to see it in a
tab. Choose a referring note to jump to its first matching line or a board to
reveal the matching card. Each source is listed once. The list refreshes after
vault changes. Use **Check again** for a new scan of saved files.

- **Used** means at least one saved reference resolved to this file.
- **Unused** means the scan found no supported references. **Unused attachments**
  selects this filter and `type:image`. No files are deleted.
- **Unknown** means a link could point to more than one file or part of the
  scan failed. Known references stay visible. Moving is disabled for files
  whose reference list may be incomplete.

The scan includes Markdown links, images and definitions, local file URLs,
wiki links and embeds (including PDFs), Canvas file cards, group backgrounds
and text cards. It checks frontmatter image properties, including custom
Cards cover keys. It excludes hidden and ignored paths, symlinks, unsaved
changes, arbitrary HTML, plugin data and other file formats. Check those
sources separately before relying on an unused result.

Choose **Rename or move…**, enter the complete vault-relative destination
including the original extension, then choose **Review changes**. A bare
filename here means the vault root. Check the affected files before choosing
**Move and update links**. Existing destinations, ambiguous references,
conflicting edits and changed plans stop the move. Use **Undo last move**
in the file explorer during the same session to restore the path and the
original reference bytes.

## Maintenance

The **Maintenance** page keeps the vault's upkeep in one place. It opens
beside your notes, like Home, and stays open while you work through a list.
Each command below opens the page on its part. The parts show a count once
they have been checked.

| Part | Palette command | What it shows |
| --- | --- | --- |
| **Links** | **Check links** | Links whose target is missing, and notes that nothing links to. Select a row to open the note. **Check again** rereads the vault. |
| **Attachments** | **Browse attachments**, **Unused attachments** | The list described above. |
| **Compatibility** | **Check vault compatibility** | The [compatibility check](vault-settings-import.md#check-compatibility) with its three totals. **Settings from this vault** lists what can be imported and imports what you leave ticked. It stands above the findings while it has something to bring in. |
| **Deleted files** | **Restore deleted files** | Files moved to the vault trash, newest first, with the folder they came from, the day they went and their first words. **Restore** puts one back where it was, or at the top of the vault if its folder is not known. |

If a file cannot be restored, for example because its old place is taken, it
stays in the trash and the status bar says so. Nothing on this page deletes a
file.
