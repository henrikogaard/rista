# Documentation

Start with [your first note](../README.md#start-writing) or
[open Coast Journal](rendered-checks.md), a self-contained sample vault.
The guides describe the native Rust and GPUI app. The [changelog](../CHANGELOG.md)
records what shipped in each release, including the four modes in 0.4.0.

## Current references

- [README](../README.md) — product overview and getting started.
- [Website assets](../public/README.md) — desktop screenshots, mobile previews, artwork and image descriptions.
- [Rísta Vault skill](../skills/rista-vault/SKILL.md) — assess a Markdown folder, adapt an Obsidian copy or author a native dashboard.
- [DESIGN.md](../DESIGN.md) — visual system and design tokens.
- [Style snippets](style-snippets.md) — typography, readable width and colours for one note or all notes.
- [CHANGELOG.md](../CHANGELOG.md) — native release history.
- [AGENTS.md](../AGENTS.md) — repository and engineering guidance.
- [Architecture](ARCHITECTURE.md) — current runtime structure and file behavior.
- [Optional encrypted sync](optional-sync.md) — storage choices, recovery and the recommendation to defer a managed service.
- [Theme editor](theme-editor.md) — preview, save and exchange a pair of palettes.
- [Theme gallery](theme-gallery.md) — try palettes across open notes, install updates and revert a change.
- [Structured reports](structured-reports.md) — Bases and Dataview compatibility, task queries and examples.
- [Advanced search](advanced-search.md) — query operators, scopes, and embedded query blocks.
- [Prose assistance / Skrivehjelp](prose-assistance.md) — punctuation, spelling and grammar in English and Norwegian.
- [Sentence focus](sentence-focus.md) — dimming, typewriter scrolling and Zen.
- [Vim mode](vim-mode.md) — the optional modal editing command subset and limitations.
- [Export a note / Eksporter et notat](document-export.md) — PDF, offline HTML, DOCX and privacy limits.
- [Writing typography](typography.md) — fonts, heading levels, spacing, page layout and reusable styles.
- [Note text size and zoom](note-zoom.md) — sizing, wrapping and style overrides in Live, Source, Preview and Split.
- [Command-line interface](cli.md) — local commands, URL actions, and installation.
- [Keyboard and screen readers](accessibility.md) — writing, navigation, focus, what a screen reader is told, and macOS test evidence.
- [Desktop Capture on macOS](desktop-capture.md) — share text, links and attachments or capture from the menu bar.
- [iPhone](iphone.md) and [iPad](ipad.md) — offline notes, Inbox capture, multitasking and split editing.
- [Web clipper · Nettutklipp](web-clipper.md) — browser setup, local handoff, image limits and cancellation.
- [Android](../android/README.md) — document access, offline drafts, sharing and recovery.
- [JSON Canvas](canvas.md) — native boards, supported controls, preservation, and current limitations.
- [Writing goals and statistics / Skrivemål og statistikk](writing-goals.md) — local document and session targets, selections and Zen mode.
- [Settings](settings.md) — a window beside the note: search preferences and shortcuts, preview changes and restore defaults.
- [Transfer preferences](personal-profile.md) — review app and vault settings before applying or restoring a profile.
- [Task agenda](task-agenda.md) — checkbox dates, priorities, repeats, reminders, moves and Undo.
- [Folder pages](folder-pages.md) — personal views, shared introductions, pins, filters and the [attachment browser](folder-pages.md#browse-attachments).
- [External file recovery](external-file-recovery.md) — compare edits, keep both versions, repair links after moves and share a vault with Syncthing.
- [Workspace design](workspace-design.md) — density, controls and the light and dark visual reference.
- [Workspace presets](workspace-presets.md) — preview, customize and restore per-vault arrangements without replacing tabs.
- [Import note collections / Importer notatsamlinger](collection-import.md) — local Markdown exports from Notion, Bear and Apple Notes.
- [Publish one note](publish-note.md) — review the exact local HTML, update a page or withdraw it.
- [Static site / Statisk nettsted](static-site.md) — select pages, preview a garden offline and rebuild a local folder.
- [Template workflows / Maler og regler](template-workflows.md) — preview a note and manage folder or periodic rules.
- [Vault settings import](vault-settings-import.md) — read-only preview and explicit import of compatible vault preferences.
- [Extensions and terminal](extensions.md) — JSON API v1, local tool launchers, and process permissions.
- [Plugin directory / Utvidelseskatalog](plugin-directory.md) — compare local API v2 releases, review permissions, update and recover offline.
- [Release checklist](RELEASE-CHECKLIST.md) — per-candidate release checks; items are intentionally not marked complete.
- [Performance checks](performance.md) — synthetic vaults, native editor measurements and regression limits.
- [Test cases](TEST-CASES.md) — manual regression checklist; items are intentionally not marked complete.
- [Physical checks](physical-checks.md) — trackpad, Finder, two Macs, iPhone, iPad and Android: what to do, what is recorded and when it passes.
- [Product roadmap](PRODUCT-ROADMAP.md) — the six milestones, their scope and remaining verification.
- [Linux and Windows](native-desktop.md) — automated checks, experimental packages, installation, publishing and desktop checks.
- [iPhone and iPad beta](testflight.md) — scope, one-time setup, approvals, tester notes and withdrawal for TestFlight.
- [Android beta](play-testing.md) — scope, one-time setup, approvals, privacy answers and recovery for Google Play.

For UI changes, [run the rendered checks](rendered-checks.md#start-a-repeatable-check)
and keep the results with the tested revision. See the
[screenshot record](rendered-checks.md#screenshot-record) for the README captures.

## Legacy document inventory

The table records the original migration to the native app. The
[pre-GPUI archive](archive/pre-gpui/README.md) preserves the previous renderer's history.

| Previous path | Disposition |
| --- | --- |
| `AGENTS.md` | Retained and updated as active repository guidance. |
| `CHANGELOG.md` | Former log moved to `docs/archive/pre-gpui/CHANGELOG.md`. The root changelog covers native releases. |
| `DESIGN.md` | Retained as the design-system document. |
| `README.md` | Retained as the root product overview. |
| `WORKLOG.md` | Moved to `docs/archive/pre-gpui/WORKLOG.md`. |
| `design-qa.md` | Moved to `docs/archive/pre-gpui/design-qa.md`. |
| `docs/ARCHITECTURE-PLAN.md` | Moved to `docs/archive/pre-gpui/ARCHITECTURE-PLAN.md`; no active plan replaces it. |
| `docs/ARCHITECTURE.md` | Former architecture moved to `docs/archive/pre-gpui/ARCHITECTURE.md`; replaced by the active native architecture reference. |
| `docs/NEXT-SPRINT.md` | Moved to `docs/archive/pre-gpui/NEXT-SPRINT.md`; no active sprint plan replaces it. |
| `docs/PRODUCT-ROADMAP.md` | Former roadmap moved to `docs/archive/pre-gpui/PRODUCT-ROADMAP.md`; replaced by the consolidated active roadmap. |
| `docs/PROJECT-BOARD.md` | Moved to `docs/archive/pre-gpui/PROJECT-BOARD.md`; no separate active board replaces it. |
| `docs/RELEASE-CHECKLIST.md` | Former checklist moved to `docs/archive/pre-gpui/RELEASE-CHECKLIST.md`; replaced by the native release checklist. |
| `docs/TEST-CASES.md` | Former cases moved to `docs/archive/pre-gpui/TEST-CASES.md`; replaced by the native regression checklist. |
| `docs/superpowers/plans/2026-05-13-d2-mermaid-diagram-support.md` | Moved to `docs/archive/pre-gpui/superpowers/plans/2026-05-13-d2-mermaid-diagram-support.md`. |
| `docs/superpowers/plans/2026-05-13-fjordmark-product-vision.md` | Moved to `docs/archive/pre-gpui/superpowers/plans/2026-05-13-fjordmark-product-vision.md`. |
| `docs/superpowers/plans/2026-05-13-renderer-refactor.md` | Moved to `docs/archive/pre-gpui/superpowers/plans/2026-05-13-renderer-refactor.md`. |
| `docs/superpowers/plans/2026-05-27-markdown-ide-polish.md` | Moved to `docs/archive/pre-gpui/superpowers/plans/2026-05-27-markdown-ide-polish.md`. |
| `docs/superpowers/specs/2026-05-13-command-palette-session-restore-design.md` | Moved to `docs/archive/pre-gpui/superpowers/specs/2026-05-13-command-palette-session-restore-design.md`. |
| `docs/superpowers/specs/2026-05-13-d2-mermaid-diagram-support-design.md` | Moved to `docs/archive/pre-gpui/superpowers/specs/2026-05-13-d2-mermaid-diagram-support-design.md`. |
| `docs/superpowers/specs/2026-05-13-fjordmark-product-vision-design.md` | Moved to `docs/archive/pre-gpui/superpowers/specs/2026-05-13-fjordmark-product-vision-design.md`. |
| `docs/superpowers/specs/2026-05-27-markdown-ide-polish-design.md` | Moved to `docs/archive/pre-gpui/superpowers/specs/2026-05-27-markdown-ide-polish-design.md`. |
