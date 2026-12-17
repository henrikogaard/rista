# AGENTS.md — Rista

Handoff document for coding agents. Read this before touching any file.

---

## Agent operating rules

These rules apply before any code change.

- **Think before coding** — state assumptions when the request is ambiguous. If there are multiple reasonable interpretations, name them before choosing. Ask when the wrong assumption would cause rework.
- **Simplicity first** — implement the smallest change that solves the request. Do not add speculative abstractions, configurability, or extra features.
- **Surgical changes** — touch only files and lines needed for the task. Match the existing style. Do not refactor adjacent code, reformat unrelated sections, or delete pre-existing dead code unless explicitly asked.
- **Fix bugs you find; don't file issues for them** — real bugs, review findings, and failing or flaky tests encountered during work are exceptions to scope-locking: fix them immediately (on the current branch when small, in-area, or CI-blocking, or on an immediate separate branch and PR with no GitHub issue first). File a new issue only when Henrik asks, or after asking him in chat when blocked on an unresolved decision. Leave non-bug cleanup as a brief handoff note rather than an issue.
- **Clean up your own trail** — remove imports, variables, functions, or tests made obsolete by your own change. Leave unrelated existing cleanup as a note, not an edit or a filed issue.
- **Verify the goal** — for each non-trivial task, define what proves success before or while implementing. Prefer tests for logic changes, builds for integration changes, and rendered checks for UI changes.
- **Every changed line must justify itself** — if a line cannot be traced back to the user request, a real bug found during the task, the repo's conventions, or required verification, do not change it.

---

## What is Rísta

A **local-first, MIT-licensed Markdown editor** written in Rust on GPUI.
The design language is Nordic/Scandinavian — dark, minimal, purposeful.

Users open a folder. All `.md` files in that folder become a "vault".
No cloud. No accounts. No telemetry. Files are just files.

---

## Design principles

- **Paired palettes** — Graphite, Slate, Fjord, Rose, Mono, Gruvbox, Nord,
  Solarized, and Catppuccin Night/Day, defined in `src/theme.rs`, with user JSON
  themes. All colors are theme tokens.
- **Compact density** — tight spacing, small type (11–14px), nothing wastes vertical space.
- **No gradients in UI chrome** — flat mineral surfaces only.
- **Quiet chrome** — borderless toolbar controls, one-pixel separators, text-only status bar.
- **No accent stripes** — never mark selection, focus, drops or callouts with
  a thick side border. Use a flat fill and a heavier label for selection.
  Focus must trace all four edges evenly, including inside clipped dialogs.
- **Core by default** — writing workflows come first. The shipped native baseline also includes the note/link graph and calendar `.base` views; treat the current architecture documentation as the source of truth for shipped modules.

---

## Tech stack

| Layer | Technology |
|---|---|
| Language | Rust 2021 |
| UI framework | GPUI via `gpui-kit` (`gpui-component` + `gpui-base`) |
| Editor | `gpui_kit::component::input::Editor` (Rope + tree-sitter) |
| Markdown preview | `gpui_kit::component::text::TextView` + `markdown` crate, custom `MarkdownPlugin`s |
| File watching | `notify` crate, 250ms debounce |
| Settings | `serde`/`serde_json` under `directories` config dir |
| Async | `smol` timers inside `cx.spawn` / `cx.spawn_in` |

Single Rust crate and GPUI binary; the previous web renderer is not part of the current app.

The packaged app is tested on Apple Silicon macOS and declares macOS 13 as its minimum. Not every OS version has been tested. Linux and Windows are intended targets, but their builds, packages, and keyboard mappings are not verified.

---

## Project structure

```
rista/
├── src/
│   ├── main.rs            # Bootstrap, menus, key bindings, file URLs, reopen
│   ├── app.rs             # Workspace, tabs, vault UI, and interactions
│   ├── workspace_design.rs # Spacing, type sizes and shared controls
│   ├── workspace_menus.rs # File, tab, notes and vault menus
│   ├── dialogs.rs         # The frame, prompts and rows every dialog uses
│   ├── menus.rs           # Menu rows with icons and shortcuts
│   ├── date_field.rs      # Typed or clicked dates
│   ├── document.rs        # Editor, dirty baseline, conflicts, autosave/preview
│   ├── live_editor.rs     # Live Markdown blocks, focused editor and toolbar
│   ├── editor_layout.rs   # Pane groups, tabs and view modes
│   ├── windows.rs         # Window management and session persistence
│   ├── hotkeys.rs         # Commands, default bindings and user overrides
│   ├── vault.rs           # Indexes, aliases, and filesystem watcher
│   ├── preview.rs         # Markdown preview and MarkdownPlugin pipeline
│   ├── bases.rs           # .base queries, formulas, views, relations, rollups
│   ├── properties.rs      # Frontmatter properties
│   ├── history.rs         # .rista/history and trash
│   ├── graph.rs           # Note/link graph
│   ├── slash.rs           # Slash-command completions
│   ├── emoji.rs           # Emoji support
│   ├── decorations.rs     # Editor decorations
│   ├── settings.rs        # Persisted and runtime settings
│   ├── settings_panel.rs  # Settings UI
│   ├── theme.rs           # Theme packs and theme helpers
│   └── actions.rs         # Keyboard action types
├── design/                # Generated tokens.json / tokens.css / tokens.ts
├── public/                # App icon and brand assets
├── Cargo.toml
├── DESIGN.md
├── README.md
└── docs/README.md         # Active documentation index and legacy inventory
```

On macOS, settings are stored at `~/Library/Application Support/no.ogard.rista/settings.json`. Pane modes are Live (default), Source, Split and Preview.

See [docs/README.md](docs/README.md) for current references and the disposition of superseded documents.

---

## GPUI conventions in this codebase

- All GPUI surface comes through the umbrella crate: `use gpui_kit::*;` plus
  targeted `use gpui_kit::{base, component, prelude}` imports.
- Theme access needs `use gpui_kit::component::ActiveTheme;` → `cx.theme()`.
- Text emphasis needs `use gpui_kit::base::StyledExt;` (`.font_semibold()` etc.).
- Button variants need `use gpui_kit::component::button::ButtonVariants as _;`,
  sizes need `component::Sizable`, builder conditionals need `prelude::FluentBuilder`.
- Async: `cx.spawn(async move |this: WeakEntity<T>, cx| { ... })` —
  the closure itself is `async`, and update via `this.update(&mut *cx, ...)`.
  When you need `&mut Window` after an await (file pickers, opening docs):
  `cx.spawn_in(window, async move |view, window| { window.update(|w, cx| ...) })`.
- Overlays: `window.open_dialog(cx, Fn(Dialog,..))`, `open_alert_dialog`,
  `open_sheet_at(Placement::Right, cx, Fn(Sheet,..))` — overlay closures are
  `Fn`, so clone captured values inside.
- Every focusable root implements `Focusable` (`focus_handle`) and renders
  `.track_focus(&handle).key_context("...")` with `.on_action` handlers.

---

## Theme tokens

Defined in `src/theme.rs` as JSON theme packs (Zed-compatible shape):
`colors` = gpui-component semantic tokens, `highlight.syntax` = tree-sitter
palette. Never hardcode a color in UI code — always `cx.theme().<token>`.

`design/tokens.{json,css,ts}` are generated exports for non-Rust consumers
(marketing site); regenerate them when the theme packs change (see DESIGN.md).

---

## Keyboard shortcuts

The verified bindings are macOS command-key shortcuts. Linux and Windows mappings have not been verified.

| Action | macOS |
|---|---|
| Save | `⌘S` |
| Save as | `⌘⇧S` |
| Toggle sidebar | `⌘B` |
| Live / Source / Split / Preview | `⌘1` / `⌘2` / `⌘3` / `⌘4` |
| Find in note | `⌘F` |
| Project search | `⌘⇧F` |
| Command palette | `⌘K` |
| Settings | `⌘,` |
| Daily note | `⌘⇧D` |
| New file | `⌘N` |
| Open standalone file (notes or read-only attachment preview) | `⌘O` |
| Open vault | `⌘⇧O` |
| Zen mode | `⌘⇧Enter` |

Default shortcuts and overrides live in `src/hotkeys.rs`. Bootstrap and
focus-specific bindings live in `src/main.rs`. Trace actions from
`src/actions.rs` to workspace handlers in `src/app.rs`. For rendered changes
use [Coast Journal](docs/rendered-checks.md) and the relevant test cases.

## Running locally

```bash
cargo run -- /absolute/path
cargo build --release
cargo fmt --check
cargo clippy
cargo test
```

## Contribution conventions

- **Commits**: conventional commits — `feat:`, `fix:`, `style:`, `refactor:`
- **Rust style**: `cargo fmt` enforced; clippy warnings fixed, not allowed
- **File naming**: snake_case for Rust files, kebab-case for docs
- **Generated files**: `design/tokens.*` are generated — edit `src/theme.rs` instead
