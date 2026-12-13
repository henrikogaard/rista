# Folder pages

## Other files

Enable **Show non-Markdown files** in Settings to list images and other regular
files in the tree and folder dashboards. It is off by default; Markdown notes
and `.base` database views remain visible. Hiding files does not delete them,
close their open tabs, or prevent embedded images from rendering.

The folder sort control cycles through name, recently edited, and file type.
The tree sort control also offers file type; folders stay first. Gallery shows
image thumbnails. Non-note filenames retain their extensions.

Images open in the image viewer. UTF-8 text files up to 256 KB have a read-only
plain-text preview with Copy text. Binary, unsupported, and larger files get an
**Open in default app** action. On macOS, **Quick Look** opens the system preview
for formats such as PDF, office documents, audio, and video when a system
preview provider is available. These are not inline document editors. Other
files are not added to the Markdown task, tag, or link indexes.

## Browse attachments

Open a vault and choose **Browse attachments…** in the command palette
(`⌘K`). This lists saved attachments largest first, even when the tree hides
them. Combine path words with a type and size range. For example,
`assets type:pdf >500kb <2mb` finds PDFs under paths containing “assets”.
Use `type:image` for all supported image extensions or `type:png` for one.
Sizes use powers of 1024. A number without a unit means bytes.

Select a file with ↑ or ↓ and press Enter to preview it in a tab. Choose a
referring note to jump to its first matching line or a board to reveal the
matching card. Each source is listed once. The browser refreshes after vault
changes. Use **Refresh** for a new scan of saved files.

- **Used** means at least one saved reference resolved to this file.
- **Unused** means the scan found no supported references. **Unused attachments…**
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

Choose **Rename / move…**, enter the complete vault-relative destination
including the original extension, then choose **Review changes**. A bare
filename here means the vault root. Check the affected files before choosing
**Move and update links**. Existing destinations, ambiguous references,
conflicting edits and changed plans stop the move. Use **Undo last move**
in the file explorer during the same session to restore the path and the
original reference bytes.

## Dashboard

Click a folder name to open its dashboard; use the disclosure arrow separately.
The page reads ordinary child folders, Markdown notes, `.base` databases, and
images. It refreshes when vault files change. Single-click previews a note;
double-click keeps its tab, and Cmd-click opens a separate tab.

**Customize page** opens `<folder-name>.md`, or `README.md` when that already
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

`layout` is `list`, `cards` (default), or `gallery`; `sort` is `name` (default) or
`modified`. The layout, sort, tag/status filters, and pin buttons save these
preferences into the introduction's frontmatter, creating the file if needed.
Search is temporary. Pinned notes keep their configured order regardless of
sorting. Pins refer to direct child Markdown notes by filename; they do not
modify sidebar stars or tab pins. Filters apply to all object groups, including
pinned notes, and are reset with **Clear filters**.

Cards use frontmatter `title`, `icon`, `description`, `cover`/`banner`, `tags`, and
`status`. A heading/filename and a short text excerpt supply useful defaults.
Tags may be a YAML list or a comma-separated string. Folder cards show a recursive
page count from the vault index. The live open-tasks section shows up to five
unchecked tasks below the folder and opens their source note. Database cards open
the existing `.base` renderer; there is no second database format.

An open introduction is edited through its existing buffer (undoable and subject
to normal autosave/conflict detection). Invalid frontmatter and known conflicts
block view saving rather than silently replacing the header. Disk writes use a
read/check/write guard, not atomic compare-and-swap; normal concurrent-writer
limitations still apply.
