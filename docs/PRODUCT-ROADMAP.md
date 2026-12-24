# Product roadmap

The six milestones group work by outcome. Open a milestone to see its issues
and their current status. The sequence describes priorities, with no release
dates attached.

| Milestone | What changes for a writer |
| --- | --- |
| [1 · Foundation and reliability](https://github.com/henrikogaard/rista/milestone/1) | Edit and search a whole note, reorganise files safely, use the keyboard and keep large vaults responsive. |
| [2 · Visual identity and personalization](https://github.com/henrikogaard/rista/milestone/2) | Adjust type, colour, spacing and focus behaviour directly, with predictable app, vault and note preferences. |
| [3 · Workspace and navigation](https://github.com/henrikogaard/rista/milestone/3) | Start a note quickly, navigate a long document, save a layout and recover hidden tools. |
| [4 · Productivity and migration](https://github.com/henrikogaard/rista/milestone/4) | Bring notes across, capture material, manage tasks and export finished work with clear compatibility limits. |
| [5 · Mobile and cross-platform](https://github.com/henrikogaard/rista/milestone/5) | Use the same files across devices and recover concurrent edits. The [sync review](optional-sync.md) recommends deferring a managed service. |
| [6 · Ecosystem and publishing](https://github.com/henrikogaard/rista/milestone/6) | Extend the app, share reusable configurations and choose which writing to publish. |

## Available in 0.8.0

[Live is the default](../README.md#start-writing). Source, Split and Preview
remain available, along with pane groups and multiple windows. The native
app includes vault search, local history, a graph, folder dashboards,
`.base` views, Canvas, a terminal and optional external tools.
Editing local Markdown needs no account.

You can [capture a draft from another Mac app](desktop-capture.md),
[plan recurring tasks](task-agenda.md) and [save a workspace layout](workspace-presets.md).
Export a [single document](document-export.md) or preview a
[local static site](static-site.md) before writing it to disk.
Settings, dialogs, databases and pages share one quieter design since 0.6.0.
Since 0.7.0 you change database cells, note tables and file names where they
stand, and tasks written for Obsidian's Tasks plugin are read as they are.
In 0.8.0 Settings opens in its own window beside the note, and what you type
stays in its place when another program changes the open file.

The [changelog](../CHANGELOG.md) records earlier releases. The
[architecture guide](ARCHITECTURE.md) describes the native runtime.
The [archive](archive/pre-gpui/README.md) preserves design and implementation
notes from the previous renderer.

## What still needs verification

- The [rendered walkthrough](rendered-checks.md) covers a small synthetic
  vault. Large-vault measurements and assistive-technology checks need
  separate evidence for each tested build.
- On macOS, the desktop checks for 0.8.0 used development builds on Apple Silicon
  with macOS 27. macOS 13 is the declared minimum. The Linux and Windows packages
  were used on one desktop each. See
  [what was not checked](native-desktop.md#not-checked-on-either-desktop) there.
- Check signing, installation and updates against the actual release
  artifacts under [#330](https://github.com/henrikogaard/rista/issues/330).
  Use the [release checklist](RELEASE-CHECKLIST.md) to record those results.
- Cross-editor fidelity of [document exports](document-export.md), especially DOCX layout and font substitution.
