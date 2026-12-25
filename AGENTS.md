# Rísta

Rísta is a local-first Markdown editor built with Rust and GPUI. Users open
a folder as a vault. Keep files portable. No accounts, telemetry or implicit
cloud access. Consult [the architecture](docs/ARCHITECTURE.md) for current
module boundaries and [the documentation index](docs/README.md) for features.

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

## Tech stack

| Layer | Technology |
|---|---|
| Language | Rust 2021 |
| UI framework | GPUI via `gpui-kit` (`gpui-component` + `gpui-base`) |
| Editor | `gpui_kit::component::input::Editor` (Rope + tree-sitter) |
| Markdown preview | `gpui_kit::component::text::TextView` + `markdown` crate, custom `MarkdownPlugin`s |
| File watching | `notify` crate, 100ms debounce for one note written in place, 250ms for a burst |
| Settings | `serde`/`serde_json` under `directories` config dir |
| Async | `smol` timers inside `cx.spawn` / `cx.spawn_in` |

Single Rust crate and GPUI binary; the previous web renderer is not part of the current app.

The packaged app is tested on Apple Silicon macOS and declares macOS 13 as its minimum. Not every OS version has been tested. Linux and Windows packages are experimental. [Native desktop candidates](docs/native-desktop.md) says what has been checked.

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

## Theme tokens

Defined in `src/theme.rs` as JSON theme packs (Zed-compatible shape):
`colors` = gpui-component semantic tokens, `highlight.syntax` = tree-sitter
palette. Never hardcode a color in UI code — always `cx.theme().<token>`.

`design/tokens.{json,css,ts}` are generated exports for non-Rust consumers.
Regenerate them after theme changes using [the design guide](DESIGN.md).

## Editing and verification

- Live blocks and pane state live in `src/live_editor.rs` and `src/editor_layout.rs`.
  Use the existing settings schema and preserve user overrides.
- Default shortcuts and overrides live in `src/hotkeys.rs`. Bootstrap and
  focus-specific bindings live in `src/main.rs`. Trace actions from
  `src/actions.rs` to workspace handlers in `src/app.rs`. For rendered changes
  use [Coast Journal](docs/rendered-checks.md) and the relevant test cases.
- For affected Rust code, use `cargo fmt --check`, `cargo clippy -- -D warnings` and
  `cargo test`. Launch with `cargo run -- /absolute/path` against a disposable
  vault. Check packaging with `cargo build --release` when relevant.
- Verify keyboard behavior on the target platform. macOS shortcuts do not
  establish Linux or Windows support.
- Use conventional commits, snake_case for Rust files and kebab-case for docs.
