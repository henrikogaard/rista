//! Document: one open note — editor, preview state, autosave, disk sync.

mod edit;

use crate::actions::{SpellCorrection, SpellIgnore, SpellLearn};
use crate::canvas_history::CanvasHistory;
use crate::external_file::{self, Reconcile, State as FileState};
use crate::history;
use crate::line_ends::{place_with_any, LineEditor, LineEnds};
use crate::preview;
use crate::sentence_focus::{Dimming, FocusLayer, Typewriter};
use crate::settings::Settings;
use crate::spellcheck::{self, Analysis, Projection, SpellChecker};
use crate::vim::{Effect as VimEffect, Key as VimKey, Outcome as VimOutcome, VimState};
use crate::windows::{observe_here, subscribe_here};
use crate::writing::{word_stats, SessionGoal};
use gpui_kit::component::input::{
    EditorState, InputEvent, RopeExt, TabSize, TextDecoration, TextDecorationCollection,
};
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use std::ffi::OsStr;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;
use unicode_segmentation::UnicodeSegmentation;

type SpellRequestKey = (u64, String, Vec<std::ops::Range<usize>>);
pub(crate) type ComposerFileChange = crate::note_composer::ComposerTransactionChange;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComposerHistoryDirection {
    Undo,
    Redo,
}

struct ComposerHistoryEntry {
    before: Vec<u8>,
    after: Vec<u8>,
    changes: Vec<ComposerFileChange>,
    path_references: ComposerPathReferenceDelta,
}

#[derive(Clone, Default)]
pub(crate) struct ComposerPathReferenceDelta {
    pub(crate) workspaces: Vec<ComposerWorkspacePathReferenceDelta>,
}

#[derive(Clone)]
pub(crate) struct ComposerWorkspacePathReferenceDelta {
    pub(crate) window_id: u64,
    pub(crate) bookmarks: Vec<(
        u64,
        crate::bookmarks::BookmarkKind,
        crate::bookmarks::BookmarkKind,
    )>,
    pub(crate) pinned_tabs: Vec<ComposerPathValueChange<String>>,
    pub(crate) recent: Vec<ComposerPathValueChange<PathBuf>>,
    pub(crate) closed_tabs: Vec<ComposerPathValueChange<PathBuf>>,
    pub(crate) navigation: Vec<ComposerPathValueChange<PathBuf>>,
}

#[derive(Clone)]
pub(crate) struct ComposerPathValueChange<T> {
    pub(crate) index: usize,
    pub(crate) before: T,
    pub(crate) after: T,
}

struct PendingComposerHistory {
    token: u64,
    direction: ComposerHistoryDirection,
    expected: Vec<u8>,
}

fn composer_history_boundary_matches(
    direction: ComposerHistoryDirection,
    current: &[u8],
    before: &[u8],
    after: &[u8],
) -> bool {
    match direction {
        ComposerHistoryDirection::Undo => current == after,
        ComposerHistoryDirection::Redo => current == before,
    }
}

pub(crate) fn composer_history_buffer_conflicts(
    expected: Option<&[u8]>,
    current: &[u8],
    baseline: Option<&[u8]>,
    dirty: bool,
    conflict: bool,
) -> bool {
    let Some(expected) = expected else {
        return true;
    };
    dirty || conflict || current != expected || baseline != Some(expected)
}

fn composer_files_match(root: &Path, changes: &[ComposerFileChange], reverse: bool) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    changes.iter().all(|(path, before, after)| {
        let expected = if reverse { after } else { before };
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return expected.is_none()
                    && path
                        .parent()
                        .and_then(|parent| parent.canonicalize().ok())
                        .is_some_and(|parent| parent.starts_with(&root));
            }
            Err(_) => return false,
        };
        if metadata.file_type().is_symlink()
            || metadata.len() > crate::note_composer::MAX_NOTE_BYTES as u64
        {
            return false;
        }
        let Ok(canonical) = path.canonicalize() else {
            return false;
        };
        if !canonical.starts_with(&root) {
            return false;
        }
        std::fs::read(canonical).ok().as_ref() == expected.as_ref()
    })
}

#[derive(Clone)]
pub(crate) struct SpellMenuContext {
    pub(crate) revision: u64,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) word: String,
    pub(crate) suggestions: Vec<String>,
}

/// What the source editor's right-click menu shows for the clicked spot.
pub(crate) struct SourceMenuContext {
    pub(crate) on_task: bool,
    pub(crate) spelling: Option<SpellMenuContext>,
}

pub type ImageResolver = Rc<dyn Fn(&str) -> Option<PathBuf>>;

pub enum DocumentEvent {
    /// Content changed (dirty flag may have toggled).
    Changed,
    /// Saved to disk.
    Saved,
    /// The text is another program's version, or gets other properties. A view
    /// that keeps places in the text must find them again before it writes.
    /// `from_top` says that the caret stood before all text, where a note opens.
    Reloaded {
        from_top: bool,
    },
    /// A companion-file undo/redo could not be applied without overwriting
    /// changes made outside the composer.
    ComposerHistoryConflict,
    ComposerHistoryApplied {
        direction: ComposerHistoryDirection,
        changes: Vec<ComposerFileChange>,
        path_references: ComposerPathReferenceDelta,
    },
    /// Caret or selection changed.
    Selection,
    Statistics,
    SourceScrolled,
}

impl EventEmitter<DocumentEvent> for Document {}

/// What was typed in a table or database cell of a note.
pub(crate) struct UnsavedCell {
    typed: String,
    /// The database it was typed in. A table in the note has none.
    pub(crate) database: Option<EntityId>,
    /// The note with it in, when nothing else in the note was unsaved.
    alone: Option<SharedString>,
}

pub struct Document {
    /// Empty only for an in-memory note before its first successful save.
    /// Never use a suggested filename as a filesystem identity.
    pub path: PathBuf,
    pub(crate) is_canvas: bool,
    /// The note's title, shared with its `/` completions so template
    /// items expand `{{title}}` — kept in step by `set_path`.
    completion_title: Rc<std::cell::RefCell<String>>,
    completion_path: Rc<std::cell::RefCell<PathBuf>>,
    /// Image file — the editor stays empty and the workspace renders
    /// the picture itself instead of the source/preview panes.
    pub is_image: bool,
    pub file_preview: Option<crate::file_preview::Preview>,
    pub pdf: Option<Entity<crate::pdf::PdfView>>,
    pub(crate) canvas_view: Option<Entity<crate::canvas_view::CanvasView>>,
    pub editor: Entity<EditorState>,
    /// The suggestions under the caret of `editor`.
    pub(crate) completion_menu: Entity<crate::completion_menu::CompletionMenu>,
    /// Collapsible-callout fold state, keyed by callout source offset.
    pub callout_folds: preview::CalloutFolds,
    /// ```` ```base ```` embeds in this note's preview — spec-hash → live view.
    pub base_embeds: preview::EmbedViews,
    pub query_embeds: preview::QueryEmbedViews,
    pub pdf_embeds: preview::PdfEmbedViews,
    pub(crate) image_preview: crate::image_resize::ImagePreview,
    pub preview: Entity<TextViewState>,
    pub(crate) preview_focus: FocusHandle,
    pub dirty: bool,
    /// Existing consumers treat all blocked files as unsafe to modify.
    pub conflict: bool,
    pub(crate) file_state: Option<FileState>,
    pub(crate) draft_failed: bool,
    /// The cell last written in this note, until the note is saved.
    pub(crate) unsaved_cell: Option<UnsavedCell>,
    /// An edit was blocked, and waits for the person to save it.
    pub(crate) held: bool,
    checkpoint: Option<PathBuf>,
    disk_bytes: Option<Vec<u8>>,
    /// Stamp (mtime, size) of the bytes last seen on disk — lets
    /// `check_external` skip the full read when nothing changed.
    disk_stamp: Option<(SystemTime, u64)>,
    reloading: bool,
    mtime: Option<SystemTime>,
    pub(crate) revision: u64,
    pub(crate) content_revision: u64,
    pub(crate) canvas_history: CanvasHistory,
    /// Vault root — history snapshots live under `<root>/.rista/`.
    pub vault_root: Option<PathBuf>,
    save_task: Option<Task<()>>,
    preview_task: Option<Task<()>>,
    image_resolver: ImageResolver,
    /// Frontmatter banner (`banner:`/`cover:`), refreshed with the preview.
    pub banner: Option<preview::BannerSpec>,
    /// `cssclasses:`/`cssclass:` frontmatter — per-note styling hook;
    /// `wide` lifts the readable-width cap, `narrow`/`readable` forces it.
    pub css_classes: Vec<String>,
    /// Immutable style snapshot for this note's preview and editor.
    pub resolved_style: std::sync::Arc<crate::style_snippets::ResolvedStyle>,
    enabled_style_snippets: Vec<String>,
    /// Cached `(words, chars)` refreshed with the preview.
    pub stats: (usize, usize),
    pub(crate) session_goal: Option<SessionGoal>,
    /// Live-preview emphasis layer over the source editor — bold,
    /// italic, dimmed markers. Lazily created on first refresh.
    decorations: Option<TextDecorationCollection>,
    spell_decorations: Option<TextDecorationCollection>,
    pub(crate) spell_checker: Rc<dyn SpellChecker>,
    spell_enabled: bool,
    spell_languages: Vec<String>,
    spell_analysis: Option<(u64, Arc<Analysis>)>,
    spell_diagnostics: Vec<std::ops::Range<usize>>,
    spell_generation: u64,
    spell_task: Option<Task<()>>,
    spell_request_key: Option<SpellRequestKey>,
    spell_request_pending: bool,
    spell_menu_context: Option<SpellMenuContext>,
    menu_on_task: bool,
    composer_undo: Vec<ComposerHistoryEntry>,
    composer_redo: Vec<ComposerHistoryEntry>,
    composer_history_token: u64,
    pending_composer_history: Option<PendingComposerHistory>,
    composer_rollback_action: Option<ComposerHistoryDirection>,
    native_history_action: Option<u64>,
    selection_history: edit::SelectionHistory,
    focus_layer: FocusLayer,
    pub(crate) dimming: Option<Dimming>,
    typewriter: Typewriter,
    pub(crate) typewriter_mode: bool,
    caret_line_start: Option<usize>,
    /// A selection can collapse without moving the caret.
    status_cursor: Option<(usize, std::ops::Range<usize>)>,
    source_scroll_offset: Point<Pixels>,
    /// Vault for link-graph lookups (linked mentions). Absent for
    /// documents opened outside a vault.
    vault: Option<Entity<crate::vault::Vault>>,
    /// Notes linking here — refreshed on open and vault changes.
    pub linked_mentions: Vec<PathBuf>,
    /// What this note links at — `[[wiki]]`, `![[embed]]`,
    /// `[label](path)`; refreshed with the preview debounce.
    pub outgoing_links: Vec<PathBuf>,
    /// `[[targets]]` that don't resolve — shown dimmed.
    pub outgoing_unresolved: Vec<String>,
    preview_line_offsets: Vec<usize>,
    pub(crate) preview_blocks: preview::Navigation,
    preview_locations: Vec<(usize, usize)>,
    /// The line Preview was sent to, and where the page stood when the reader
    /// last took hold of it.
    preview_sent: Option<(usize, Option<gpui_kit::ListOffset>)>,
    mapped_preview: Option<gpui_kit::component::text::RenderedText>,
    _subscriptions: Vec<Subscription>,
    vim: VimState,
    vim_enabled: bool,
    vim_internal_text: Option<String>,
    vim_insert_keystroke_pending: bool,
}

#[derive(Default)]
pub(crate) struct InitialDocument {
    pub(crate) path: PathBuf,
    content: String,
    disk_bytes: Option<Vec<u8>>,
    mtime: Option<SystemTime>,
    is_image: bool,
    file_preview: Option<crate::file_preview::Preview>,
}

/// `(modified, len)` of a file on disk — the cheap "did the bytes
/// change" check for `check_external`. Size backs up mtime so a
/// same-timestamp write that changed length still re-reads.
fn file_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || external_file::dataless(&meta) {
        return None;
    }
    Some((meta.modified().ok()?, meta.len()))
}

/// Whether a vault path can change what a document's preview resolves
/// — any non-note, non-base file (images, PDFs, attachments).
fn is_embed_source_path(path: &Path) -> bool {
    !matches!(
        crate::file_preview::extension(path).as_str(),
        "md" | "markdown" | "canvas" | "base"
    )
}

/// Whether a vault path is note content whose `[[links]]` can change —
/// markdown notes and canvases.
fn is_note_like_path(path: &Path) -> bool {
    matches!(
        crate::file_preview::extension(path).as_str(),
        "md" | "markdown" | "canvas"
    )
}

/// Separate preview preprocessing from link resolution after a vault
/// change. Returns `(preview, outgoing, mentions)` refresh decisions.
fn vault_change_effects(
    source: &Path,
    outgoing: &[PathBuf],
    changed: Option<&[PathBuf]>,
) -> (bool, bool, bool) {
    match changed {
        None => (true, true, true),
        Some(paths) => {
            let preview = paths.iter().any(|path| {
                path == source || is_embed_source_path(path) || outgoing.contains(path)
            });
            let mentions = paths.iter().any(|path| is_note_like_path(path));
            // Any note may gain or lose an alias. Re-resolve outgoing
            // links even if that note wasn't a resolved target before.
            (preview, preview || mentions, mentions)
        }
    }
}

impl Document {
    pub(crate) fn load_initial(path: &Path) -> io::Result<InitialDocument> {
        if let Some(state) = external_file::state(path) {
            return Err(state.error());
        }
        let is_image = crate::vault::is_image_file(path);
        let is_canvas = crate::canvas::is_canvas(path);
        let mtime = std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok();
        if !std::fs::metadata(path)?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a regular file",
            ));
        }
        if is_image || (!crate::file_preview::is_document(path) && !is_canvas) {
            return Ok(InitialDocument {
                path: path.to_path_buf(),
                content: String::new(),
                disk_bytes: None,
                mtime,
                is_image,
                file_preview: if is_image {
                    None
                } else {
                    Some(crate::file_preview::load(path)?)
                },
            });
        }
        let disk_bytes = std::fs::read(path)?;
        let content = String::from_utf8(disk_bytes.clone())
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Ok(InitialDocument {
            path: path.to_path_buf(),
            content,
            disk_bytes: Some(disk_bytes),
            mtime,
            is_image,
            file_preview: None,
        })
    }

    pub fn open(
        vault_root: Option<PathBuf>,
        settings: &Settings,
        image_resolver: ImageResolver,
        vault: Option<Entity<crate::vault::Vault>>,
        initial: InitialDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let InitialDocument {
            path,
            content,
            disk_bytes,
            mtime,
            is_image,
            file_preview,
        } = initial;

        let is_canvas = crate::canvas::is_canvas(&path);
        let completions_vault = vault.clone();
        let title = if path.as_os_str().is_empty() {
            settings
                .language
                .text("Untitled", "Uten tittel")
                .to_string()
        } else {
            note_title(&path)
        };
        let completion_title = Rc::new(std::cell::RefCell::new(title));
        let completions_title = completion_title.clone();
        let completion_path = Rc::new(std::cell::RefCell::new(path.clone()));
        let completions_path = completion_path.clone();
        let menu_slot = crate::slash::MenuSlot::default();
        let completions_menu = menu_slot.clone();
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(if is_canvas { "json" } else { "markdown" })
                .line_number(settings.show_line_numbers)
                .soft_wrap(settings.soft_wrap)
                .folding(true)
                .tab_size(TabSize {
                    tab_size: settings.tab_size,
                    hard_tabs: false,
                })
                // Only raw base YAML uses the built-in overlay. Markdown
                // delegates Find to the pane, even with the editor focused.
                .searchable(crate::app::is_base(&path));
            if !is_canvas {
                state.lsp_mut().completion_provider =
                    Some(Rc::new(crate::slash::VaultCompletions::new(
                        completions_vault,
                        completions_title,
                        completions_path,
                        completions_menu,
                    )));
            }
            state.set_value(content.clone(), window, cx);
            state
        });
        let completion_menu = crate::completion_menu::CompletionMenu::new(
            editor.clone(),
            "source-editor",
            window,
            cx,
        );
        *menu_slot.borrow_mut() = Some(completion_menu.downgrade());
        if !is_canvas {
            crate::pairs::follow(&editor, window, cx);
        }

        let doc_dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let (preview_text, preview_line_offsets, image_spans) = if is_canvas {
            (String::new(), Vec::new(), Vec::new())
        } else {
            preview::preprocess_with_images(
                &content,
                &path,
                vault_root.as_deref(),
                &*image_resolver,
                &preview::MarkColors::from_theme(cx.theme()),
            )
        };
        let preview = cx.new(|cx| TextViewState::markdown(&preview_text, cx));
        let banner = (!is_canvas)
            .then(|| preview::banner_spec(&content, &doc_dir, &*image_resolver))
            .flatten();
        let spell_checker = spellcheck::create_checker(cx);
        let disk_stamp = file_stamp(&path);
        let pdf = (crate::file_preview::extension(&path) == "pdf").then(|| {
            cx.new(|cx| crate::pdf::PdfView::new(path.clone(), 0, settings.language, window, cx))
        });

        let mut this = Self {
            preview_blocks: preview::navigation_blocks(&preview_text, &preview_line_offsets),
            preview_locations: Vec::new(),
            preview_sent: None,
            mapped_preview: None,
            preview_line_offsets,
            is_canvas,
            is_image,
            file_preview,
            pdf,
            canvas_view: None,
            path,
            completion_title,
            completion_path,
            editor,
            completion_menu,
            callout_folds: preview::CalloutFolds::default(),
            base_embeds: preview::EmbedViews::default(),
            query_embeds: preview::QueryEmbedViews::default(),
            pdf_embeds: preview::PdfEmbedViews::default(),
            image_preview: crate::image_resize::ImagePreview::new(
                cx.weak_entity(),
                &content,
                0,
                image_spans,
            ),
            preview,
            preview_focus: cx.focus_handle(),
            dirty: false,
            conflict: false,
            file_state: None,
            draft_failed: false,
            unsaved_cell: None,
            held: false,
            checkpoint: None,
            disk_bytes,
            disk_stamp,
            reloading: false,
            mtime,
            revision: 0,
            content_revision: 0,
            canvas_history: CanvasHistory::default(),
            vault_root,
            save_task: None,
            preview_task: None,
            image_resolver,
            banner,
            stats: word_stats(&content),
            session_goal: None,
            css_classes: crate::properties::frontmatter_cssclasses(&content),
            resolved_style: std::sync::Arc::new(crate::style_snippets::ResolvedStyle::default()),
            enabled_style_snippets: settings.enabled_style_snippets.clone(),
            decorations: None,
            spell_decorations: None,
            spell_checker,
            spell_enabled: settings.spellcheck_enabled,
            spell_languages: settings.spellcheck_languages.clone(),
            spell_analysis: None,
            spell_diagnostics: Vec::new(),
            spell_generation: 0,
            spell_task: None,
            spell_request_key: None,
            spell_request_pending: false,
            spell_menu_context: None,
            menu_on_task: false,
            composer_undo: Vec::new(),
            composer_redo: Vec::new(),
            composer_history_token: 0,
            pending_composer_history: None,
            composer_rollback_action: None,
            native_history_action: None,
            selection_history: edit::SelectionHistory::default(),
            focus_layer: Default::default(),
            dimming: None,
            caret_line_start: None,
            typewriter_mode: false,
            typewriter: Default::default(),
            status_cursor: None,
            source_scroll_offset: Point::default(),
            vault,
            linked_mentions: Vec::new(),
            outgoing_links: Vec::new(),
            outgoing_unresolved: Vec::new(),
            _subscriptions: Vec::new(),
            vim: VimState::new(),
            vim_enabled: settings.vim_mode && !is_canvas,
            vim_internal_text: None,
            vim_insert_keystroke_pending: false,
        };

        let initial_text = this.editor.read(cx).value();
        this.refresh_decorations(&initial_text, cx);
        this.refresh_linked_mentions(cx);
        this.refresh_outgoing(&initial_text, cx);
        let weak_document = cx.weak_entity();
        let vim_subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let modifiers = &event.keystroke.modifiers;
            if modifiers.platform || modifiers.alt || modifiers.function {
                return;
            }
            let key = normalize_vim_key(&event.keystroke);
            let Some(key) = key else {
                return;
            };
            let Ok((enabled, read_only, focus, wants_clipboard, insert_mode)) = weak_document
                .update(cx, |document, cx| {
                    (
                        document.vim_enabled,
                        document.is_read_only(),
                        document.editor.read(cx).focus_handle(cx).clone(),
                        document.vim.wants_clipboard(&key),
                        document.vim.is_insert(),
                    )
                })
            else {
                return;
            };
            if !enabled || read_only || !focus.is_focused(window) {
                return;
            }
            if insert_mode && !matches!(key, VimKey::Escape | VimKey::CtrlR) {
                let is_text = matches!(key, VimKey::Text(_))
                    && event
                        .keystroke
                        .key_char
                        .as_deref()
                        .is_some_and(|value| !value.is_empty());
                let is_edit_key = matches!(key, VimKey::Backspace | VimKey::Delete | VimKey::Enter)
                    && !modifiers.control
                    && !modifiers.shift;
                if is_text || is_edit_key {
                    let _ = weak_document.update(cx, |document, _| {
                        document.vim_insert_keystroke_pending = true;
                    });
                }
                return;
            }
            let clipboard = wants_clipboard
                .then(|| cx.read_from_clipboard())
                .flatten()
                .and_then(|item| item.text());
            // The first Escape puts an open menu away and stays in Insert.
            if matches!(key, VimKey::Escape)
                && weak_document
                    .update(cx, |document, cx| {
                        document
                            .completion_menu
                            .update(cx, |menu, cx| menu.dismiss(cx))
                    })
                    .unwrap_or(false)
            {
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            // With nothing to leave, Escape goes on to the rest of the window.
            if event.keystroke.key == "escape"
                && weak_document
                    .update(cx, |document, cx| {
                        document.vim.is_idle()
                            && document.editor.read(cx).selected_range().is_empty()
                    })
                    .unwrap_or(false)
            {
                return;
            }
            let Ok(outcome) = weak_document.update(cx, |document, cx| {
                document.handle_vim_key(key, clipboard.as_deref(), window, cx)
            }) else {
                return;
            };
            if !outcome.handled {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();
            for effect in outcome.effects {
                match effect {
                    VimEffect::Undo => {
                        window.dispatch_action(Box::new(gpui_kit::component::input::Undo), cx)
                    }
                    VimEffect::Redo => {
                        window.dispatch_action(Box::new(gpui_kit::component::input::Redo), cx)
                    }
                    VimEffect::Save => {
                        window.dispatch_action(Box::new(crate::actions::SaveFile), cx)
                    }
                    VimEffect::ClipboardWrite(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    VimEffect::Move { .. } | VimEffect::Replace(_) => {}
                }
            }
        });
        let editor_focus = this.editor.read(cx).focus_handle(cx).clone();
        let vim_blur_subscription = cx.on_blur(&editor_focus, window, |this, _window, cx| {
            if !this.vim_enabled {
                return;
            }
            let clear_selection = matches!(
                this.vim.mode(),
                crate::vim::Mode::Visual | crate::vim::Mode::VisualLine
            );
            let cursor = this.editor.read(cx).cursor();
            this.vim.suspend();
            if clear_selection {
                this.editor.update(cx, |editor, cx| {
                    editor.set_selected_range(cursor..cursor, cx);
                });
            }
            this.vim_internal_text = None;
            this.vim_insert_keystroke_pending = false;
            cx.emit(DocumentEvent::Selection);
        });
        this._subscriptions = vec![
            vim_subscription,
            vim_blur_subscription,
            subscribe_here(&this.editor, window, cx, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let is_vim_edit = if this.vim_enabled {
                        let current = this.editor.read(cx).value().to_string();
                        this.vim_internal_text
                            .take()
                            .is_some_and(|expected| expected == current)
                    } else {
                        this.vim_internal_text = None;
                        false
                    };
                    let is_insert_keystroke =
                        std::mem::take(&mut this.vim_insert_keystroke_pending);
                    if !is_vim_edit && !is_insert_keystroke {
                        this.vim.invalidate_external_edit();
                    }
                    this.focus_layer.invalidate();
                    this.refresh_focus(cx);
                    this.on_edited(window, cx);
                }
            }),
            // gpui-base never clears `completion.trigger_start_offset`, so a
            // later '/' at an earlier offset would be ignored. While the menu
            // is closed, keep the trigger anchor pinned to the cursor instead.
            observe_here(&this.editor, window, cx, |this, editor, window, cx| {
                let offset = editor.read(cx).scroll_offset();
                if this.source_scroll_offset != offset {
                    this.source_scroll_offset = offset;
                    cx.emit(DocumentEvent::SourceScrolled);
                }
                let cursor = editor.update(cx, |editor, cx| {
                    let menu = editor.completion_menu_state();
                    let cursor = editor.cursor();
                    if menu.open || menu.trigger_start_offset == Some(cursor) {
                        return cursor;
                    }
                    editor.present_completion_items(cursor, "", vec![], cx);
                    cursor
                });
                if !this.is_canvas {
                    let state = editor.read(cx);
                    let text = state.text();
                    let line_start = text.line_start_offset(text.offset_to_point(cursor).row);
                    if this.caret_line_start != Some(line_start) {
                        this.caret_line_start = Some(line_start);
                        let raw = state.value();
                        this.refresh_decorations(&raw, cx);
                    }
                    this.refresh_focus(cx);
                    if this.typewriter_mode
                        && editor.read(cx).focus_handle(cx).is_focused(window)
                        && !editor.read(cx).search_session().is_active()
                    {
                        this.typewriter.follow(&editor, None, cx);
                    }
                }
                let status = (cursor, editor.read(cx).selected_range());
                if this.status_cursor.as_ref() != Some(&status) {
                    this.status_cursor = Some(status);
                    cx.emit(DocumentEvent::Selection);
                }
                if !this.is_canvas {
                    this.schedule_spellcheck(cx);
                }
            }),
        ];

        this.refresh_style(cx);
        if !this.is_canvas {
            this.schedule_spellcheck(cx);
        }
        this
    }

    fn handle_vim_key(
        &mut self,
        key: VimKey,
        clipboard: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> VimOutcome {
        let (ends, text, cursor, selection) = self.edit_lines(cx, |editor, _| {
            (
                editor.ends,
                editor.value().to_string(),
                editor.cursor(),
                editor.selected_range(),
            )
        });
        let clipboard = clipboard.map(|text| ends.of_other().read(text));
        let outcome = self
            .vim
            .handle(&text, cursor, selection, key, clipboard.as_deref());
        let mut expected = text;
        for effect in &outcome.effects {
            match effect {
                VimEffect::Move { selection, .. } => {
                    self.editor.update(cx, |editor, cx| {
                        LineEditor::new(editor, ends).set_selected_range(selection.clone(), cx);
                    });
                }
                VimEffect::Replace(edit) => {
                    expected.replace_range(edit.range.clone(), &edit.replacement);
                    self.vim_internal_text = Some(ends.write(&expected).into_owned());
                    self.editor.update(cx, |editor, cx| {
                        let mut editor = LineEditor::new(editor, ends);
                        editor.set_selected_range(edit.range.clone(), cx);
                        editor.replace(edit.replacement.clone(), window, cx);
                        editor.set_selected_range(edit.cursor..edit.cursor, cx);
                    });
                }
                VimEffect::Undo
                | VimEffect::Redo
                | VimEffect::Save
                | VimEffect::ClipboardWrite(_) => {}
            }
        }
        if outcome.state_changed {
            cx.emit(DocumentEvent::Selection);
            cx.notify();
        }
        outcome
    }

    fn reset_vim(&mut self, cx: &mut Context<Self>) {
        let cursor = self.edit_lines(cx, |editor, _| editor.cursor());
        self.vim.reset(cursor);
    }

    pub fn vim_status(&self, language: crate::settings::Language) -> Option<String> {
        if !self.vim_enabled || self.is_read_only() {
            return None;
        }
        let norwegian = matches!(language, crate::settings::Language::Norwegian);
        let mode = match self.vim.mode() {
            crate::vim::Mode::Normal => "NORMAL",
            crate::vim::Mode::Insert => {
                if norwegian {
                    "SETT INN"
                } else {
                    "INSERT"
                }
            }
            crate::vim::Mode::Visual => {
                if norwegian {
                    "VISUELL"
                } else {
                    "VISUAL"
                }
            }
            crate::vim::Mode::VisualLine => {
                if norwegian {
                    "VISUELL LINJE"
                } else {
                    "V-LINE"
                }
            }
            crate::vim::Mode::Command => {
                if norwegian {
                    "KOMMANDO"
                } else {
                    "COMMAND"
                }
            }
            crate::vim::Mode::Search => {
                if norwegian {
                    "SØK"
                } else {
                    "SEARCH"
                }
            }
        };
        let mut parts = vec![format!("Vim {mode}")];
        if let Some(entry) = self.vim.entry_text() {
            parts.push(entry);
        }
        if let Some(status) = self.vim.status_text(norwegian) {
            parts.push(status);
        }
        Some(parts.join(" · "))
    }

    pub fn title(&self) -> String {
        self.completion_title.borrow().clone()
    }

    pub(crate) fn is_untitled(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    /// Point the document at a renamed/moved/saved-as file.
    pub fn set_path(&mut self, path: PathBuf) {
        *self.completion_title.borrow_mut() = note_title(&path);
        self.is_canvas = crate::canvas::is_canvas(&path);
        *self.completion_path.borrow_mut() = path.clone();
        self.path = path;
        self.checkpoint = None;
        self.disk_stamp = None;
    }

    /// Autosave waits on a real clock, which a slow test can run past.
    #[cfg(test)]
    pub(crate) fn hold_autosave(&mut self) {
        self.save_task.take();
    }

    pub fn file_name(&self) -> String {
        if self.is_untitled() {
            return format!("{}.md", self.title());
        }
        self.path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string()
    }

    pub(crate) fn on_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reloading || self.is_read_only() {
            return;
        }
        let native_history_action = self.native_history_action.take().is_some();
        if native_history_action {
            if let Some(range) = self
                .selection_history
                .restored(&self.editor.read(cx).value())
            {
                self.editor
                    .update(cx, |ed, cx| ed.set_selected_range(range, cx));
            }
        }
        if self.composer_rollback_action.take().is_some() {
            let current = self.editor.read(cx).value().to_string().into_bytes();
            self.dirty = self.disk_bytes.as_ref() != Some(&current);
            self.save_task.take();
            self.revision += 1;
            self.spell_analysis = None;
            self.spell_request_key = None;
            self.clear_spellcheck(cx);
            self.schedule_spellcheck(cx);
            self.sync_preview(cx);
            cx.emit(DocumentEvent::Changed);
            cx.notify();
            return;
        }
        if !self.dirty
            && self
                .disk_bytes
                .as_ref()
                .is_some_and(|bytes| bytes.as_slice() == self.editor.read(cx).value().as_bytes())
        {
            return;
        }
        if !native_history_action {
            self.composer_redo.clear();
        }
        self.dirty = true;
        self.revision += 1;
        self.content_revision = self.content_revision.wrapping_add(1);
        if !self.is_canvas {
            self.spell_analysis = None;
            self.spell_request_key = None;
            self.clear_spellcheck(cx);
            self.schedule_spellcheck(cx);
        }
        let revision = self.revision;
        cx.emit(DocumentEvent::Changed);

        // Preview refresh — short debounce so typing bursts parse once.
        self.preview_task = Some(cx.spawn(async move |this: WeakEntity<Document>, cx| {
            smol::Timer::after(std::time::Duration::from_millis(150)).await;
            let _ = this.update(&mut *cx, |this, cx| {
                if this.revision == revision {
                    this.sync_preview(cx);
                }
            });
        }));

        // Autosave — quiet, after the pause.
        self.save_task = (!self.is_untitled()).then(|| {
            cx.spawn(async move |this: WeakEntity<Document>, cx| {
                smol::Timer::after(std::time::Duration::from_millis(800)).await;
                let _ = this.update(&mut *cx, |this, cx| {
                    if this.revision == revision && this.dirty {
                        if this.conflict {
                            let _ = this.preserve_draft(cx);
                        } else {
                            let _ = this.save(cx);
                        }
                    }
                });
            })
        });
        self.complete_composer_history_action(window, cx);
        cx.notify();
    }

    pub(crate) fn record_composer_edit(
        &mut self,
        before: Vec<u8>,
        after: Vec<u8>,
        changes: Vec<ComposerFileChange>,
        path_references: ComposerPathReferenceDelta,
    ) {
        self.pending_composer_history = None;
        self.composer_redo.clear();
        self.composer_undo.push(ComposerHistoryEntry {
            before,
            after,
            changes,
            path_references,
        });
        if self.composer_undo.len() > 64 {
            self.composer_undo.remove(0);
        }
    }

    pub(crate) fn composer_history_changes_for_action(
        &self,
        direction: ComposerHistoryDirection,
        cx: &App,
    ) -> Vec<ComposerFileChange> {
        let current = self.editor.read(cx).value().to_string().into_bytes();
        match direction {
            ComposerHistoryDirection::Undo => self.composer_undo.last().filter(|entry| {
                composer_history_boundary_matches(direction, &current, &entry.before, &entry.after)
            }),
            ComposerHistoryDirection::Redo => self.composer_redo.last().filter(|entry| {
                composer_history_boundary_matches(direction, &current, &entry.before, &entry.after)
            }),
        }
        .map(|entry| entry.changes.clone())
        .unwrap_or_default()
    }

    pub(crate) fn composer_rollback_action(&self, direction: ComposerHistoryDirection) -> bool {
        self.composer_rollback_action == Some(direction)
    }

    pub(crate) fn prepare_composer_history_action(
        &mut self,
        direction: ComposerHistoryDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.editor.read(cx).value().to_string().into_bytes();
        let candidate = match direction {
            ComposerHistoryDirection::Undo => self.composer_undo.last().filter(|entry| {
                composer_history_boundary_matches(direction, &current, &entry.before, &entry.after)
            }),
            ComposerHistoryDirection::Redo => self.composer_redo.last().filter(|entry| {
                composer_history_boundary_matches(direction, &current, &entry.before, &entry.after)
            }),
        };
        let candidate = candidate.map(|entry| {
            let expected = match direction {
                ComposerHistoryDirection::Undo => entry.before.clone(),
                ComposerHistoryDirection::Redo => entry.after.clone(),
            };
            (expected, entry.changes.clone())
        });
        self.pending_composer_history = None;
        if let Some((_, changes)) = &candidate {
            if self.conflict || self.flush_and_save(cx).is_err() {
                return false;
            }
            let Some(root) = self.vault_root.as_deref() else {
                return false;
            };
            if !composer_files_match(
                root,
                changes,
                matches!(direction, ComposerHistoryDirection::Undo),
            ) {
                return false;
            }
        }
        self.composer_history_token = self.composer_history_token.wrapping_add(1);
        let token = self.composer_history_token;
        self.selection_history
            .prepare(direction, &self.editor.read(cx).value());
        self.native_history_action = Some(token);
        if let Some((expected, _)) = candidate {
            self.save_task.take();
            self.pending_composer_history = Some(PendingComposerHistory {
                token,
                direction,
                expected,
            });
        }
        let weak = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            let _ = weak.update(cx, |doc, _| {
                if doc.native_history_action == Some(token) {
                    doc.native_history_action = None;
                }
                if doc
                    .pending_composer_history
                    .as_ref()
                    .is_some_and(|pending| pending.token == token)
                {
                    doc.pending_composer_history = None;
                }
            });
        });
        true
    }

    fn rollback_composer_history_action(
        &mut self,
        direction: ComposerHistoryDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_task.take();
        let rollback = match direction {
            ComposerHistoryDirection::Undo => ComposerHistoryDirection::Redo,
            ComposerHistoryDirection::Redo => ComposerHistoryDirection::Undo,
        };
        self.composer_rollback_action = Some(rollback);
        window.defer(cx, move |window, cx| match rollback {
            ComposerHistoryDirection::Undo => {
                window.dispatch_action(Box::new(gpui_kit::component::input::Undo), cx)
            }
            ComposerHistoryDirection::Redo => {
                window.dispatch_action(Box::new(gpui_kit::component::input::Redo), cx)
            }
        });
        cx.emit(DocumentEvent::ComposerHistoryConflict);
    }

    fn complete_composer_history_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_composer_history.take() else {
            return;
        };
        let current = self.editor.read(cx).value().to_string().into_bytes();
        if current != pending.expected {
            // Identical text can also occur at an unrelated native history
            // boundary. Only the atomic composer replacement owns its files.
            return;
        }
        let root = self.vault_root.as_deref();
        let Some(root) = root else {
            self.rollback_composer_history_action(pending.direction, window, cx);
            return;
        };
        let (entry, reverse) = match pending.direction {
            ComposerHistoryDirection::Undo => (self.composer_undo.last(), true),
            ComposerHistoryDirection::Redo => (self.composer_redo.last(), false),
        };
        let Some(entry) = entry else {
            self.rollback_composer_history_action(pending.direction, window, cx);
            return;
        };
        let history_changes = entry.changes.clone();
        let path_references = entry.path_references.clone();
        let changes = entry
            .changes
            .iter()
            .map(|(path, before, after)| {
                if reverse {
                    (path.clone(), after.clone(), before.clone())
                } else {
                    (path.clone(), before.clone(), after.clone())
                }
            })
            .collect::<Vec<_>>();
        if crate::note_composer::merge_transaction_changes(root, &changes).is_err() {
            self.rollback_composer_history_action(pending.direction, window, cx);
            return;
        }
        match pending.direction {
            ComposerHistoryDirection::Undo => {
                if let Some(entry) = self.composer_undo.pop() {
                    self.composer_redo.push(entry);
                }
            }
            ComposerHistoryDirection::Redo => {
                if let Some(entry) = self.composer_redo.pop() {
                    self.composer_undo.push(entry);
                }
            }
        }
        self.mark_composer_written(current, cx);
        cx.emit(DocumentEvent::ComposerHistoryApplied {
            direction: pending.direction,
            changes: history_changes,
            path_references,
        });
    }

    pub(crate) fn sync_preview(&mut self, cx: &mut Context<Self>) {
        // One buffer snapshot per sync — `value()` materialises the
        // whole rope, and a burst used to take three separate copies.
        let raw = self.editor.read(cx).value();
        if self.is_canvas {
            self.banner = None;
            self.stats = (0, 0);
            self.css_classes.clear();
            self.preview_line_offsets.clear();
            self.preview_blocks = Default::default();
            self.preview_locations.clear();
            self.mapped_preview = None;
            self.refresh_outgoing(&raw, cx);
            return;
        }
        if let Ok(mut views) = self.pdf_embeds.lock() {
            views.clear();
        }
        if let Ok(mut views) = self.query_embeds.lock() {
            for view in views.values() {
                view.update(cx, |view, _cx| view.cancel());
            }
            views.clear();
        }
        let (resolver, doc_dir) = (self.image_resolver.clone(), self.doc_dir());
        let (text, offsets, image_spans) = preview::preprocess_with_images(
            &raw,
            &self.path,
            self.vault_root.as_deref(),
            &*resolver,
            &preview::MarkColors::from_theme(cx.theme()),
        );
        if let Ok(mut views) = self.base_embeds.lock() {
            views.retain(|_, view| view.read(cx).still_embedded(&raw, &text));
        }
        self.preview_line_offsets = offsets;
        self.image_preview.refresh(&raw, self.revision, image_spans);
        self.preview_blocks = preview::navigation_blocks(&text, &self.preview_line_offsets);
        self.mapped_preview = None;
        self.banner = preview::banner_spec(&raw, &doc_dir, &*resolver);
        let stats = word_stats(&raw);
        if self.stats != stats {
            self.stats = stats;
            cx.emit(DocumentEvent::Statistics);
        }
        self.css_classes = crate::properties::frontmatter_cssclasses(&raw);
        self.refresh_style(cx);
        self.preview
            .update(cx, |state, cx| state.set_text(&text, cx));
        self.refresh_decorations(&raw, cx);
        self.refresh_outgoing(&raw, cx);
    }

    /// Re-resolve this note's outgoing links (editor content → vault
    /// paths) — runs on the preview debounce so typing updates the
    /// sidebar pane without scanning on every keystroke.
    fn refresh_outgoing(&mut self, raw: &str, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let (links, unresolved) = {
            if self.is_canvas {
                match crate::canvas::CanvasDocument::parse(raw) {
                    Ok(canvas) => vault.read(cx).canvas_outgoing_targets(
                        &canvas.vault_file_references(),
                        &canvas.text_link_targets(),
                        &self.doc_dir(),
                    ),
                    Err(_) => (Vec::new(), Vec::new()),
                }
            } else {
                vault.read(cx).outgoing_from(raw, &self.doc_dir())
            }
        };
        if self.outgoing_links != links || self.outgoing_unresolved != unresolved {
            self.outgoing_links = links;
            self.outgoing_unresolved = unresolved;
            cx.emit(DocumentEvent::Changed);
        }
    }

    pub(crate) fn set_writing_modes(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.dimming = settings.focus_mode.then_some(settings.focus_dimming);
        self.refresh_focus(cx);
        if self.typewriter_mode != settings.typewriter_mode {
            self.typewriter_mode = settings.typewriter_mode;
            self.typewriter.reset();
            if self.typewriter_mode {
                self.editor.update(cx, |_, cx| cx.notify());
            }
        }
        cx.notify();
    }

    fn refresh_focus(&mut self, cx: &mut Context<Self>) {
        let dimming = self
            .dimming
            .filter(|_| !self.editor.read(cx).search_session().is_active());
        self.focus_layer.update(&self.editor, dimming, cx);
    }

    fn refresh_decorations(&mut self, raw: &str, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        let items = crate::decorations::markdown_decorations_with_caret(
            raw,
            cx.theme(),
            Some(self.editor.read(cx).cursor()),
        );
        match &self.decorations {
            Some(collection) => collection.set(items, cx),
            None => {
                let collection = self.editor.update(cx, |state, cx| {
                    state.create_decorations_collection(items, cx)
                });
                self.decorations = Some(collection);
            }
        }
    }

    fn clear_spellcheck(&mut self, cx: &mut Context<Self>) {
        self.spell_menu_context = None;
        self.spell_generation = self.spell_generation.wrapping_add(1);
        self.spell_task.take();
        self.spell_request_key = None;
        self.spell_request_pending = false;
        let had_diagnostics = !self.spell_diagnostics.is_empty();
        self.spell_diagnostics.clear();
        if had_diagnostics {
            if let Some(collection) = &self.spell_decorations {
                collection.set(Vec::new(), cx);
            }
        }
    }

    fn refresh_spell_decorations(&mut self, cx: &mut Context<Self>) {
        if self.spell_diagnostics.is_empty() && self.spell_decorations.is_none() {
            return;
        }
        let style = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(cx.theme().danger),
                wavy: true,
            }),
            ..Default::default()
        };
        let decorations = self
            .spell_diagnostics
            .iter()
            .cloned()
            .map(|range| TextDecoration::new(range, style))
            .collect();
        match &self.spell_decorations {
            Some(collection) => collection.set(decorations, cx),
            None => {
                let collection = self.editor.update(cx, |state, cx| {
                    state.create_decorations_collection(decorations, cx)
                });
                self.spell_decorations = Some(collection);
            }
        }
    }

    fn schedule_spellcheck(&mut self, cx: &mut Context<Self>) {
        if self.is_canvas
            || self.is_read_only()
            || !self.spell_enabled
            || !spellcheck::is_supported()
        {
            self.clear_spellcheck(cx);
            return;
        }
        self.spell_generation = self.spell_generation.wrapping_add(1);
        let generation = self.spell_generation;
        self.spell_task.take();
        if self.spell_request_pending {
            self.spell_request_key = None;
            self.spell_request_pending = false;
        }
        self.spell_task = Some(cx.spawn(async move |this, cx| {
            smol::Timer::after(std::time::Duration::from_millis(350)).await;
            let Some((revision, text, cached)) = this
                .update(&mut *cx, |this, cx| this.prepare_spellcheck(generation, cx))
                .ok()
                .flatten()
            else {
                return;
            };
            let analysis = if let Some(analysis) = cached {
                analysis
            } else {
                cx.background_executor()
                    .spawn(async move { Arc::new(Analysis::new(text)) })
                    .await
            };
            let Some((receiver, key, projection)) = this
                .update(&mut *cx, |this, cx| {
                    this.start_spellcheck(generation, revision, analysis, cx)
                })
                .ok()
                .flatten()
            else {
                return;
            };
            let result = receiver.recv().await.ok();
            let _ = this.update(&mut *cx, |this, cx| {
                if this.spell_generation != generation
                    || this.revision != revision
                    || this.spell_request_key.as_ref() != Some(&key)
                {
                    return;
                }
                this.spell_request_pending = false;
                if let Some(Ok(results)) = result {
                    let diagnostics = projection.diagnostics(&results);
                    if diagnostics != this.spell_diagnostics {
                        this.spell_diagnostics = diagnostics;
                        this.refresh_spell_decorations(cx);
                    }
                } else {
                    this.spell_request_key = None;
                }
            });
        }));
    }

    fn reschedule_spellcheck_for_revision(&mut self, text_changed: bool, cx: &mut Context<Self>) {
        if text_changed {
            self.spell_analysis = None;
            self.clear_spellcheck(cx);
        } else if let Some((_, analysis)) = self.spell_analysis.take() {
            self.spell_analysis = Some((self.revision, analysis));
        }
        self.schedule_spellcheck(cx);
    }

    pub(crate) fn dictionary_changed(&mut self, cx: &mut Context<Self>) {
        self.clear_spellcheck(cx);
        self.schedule_spellcheck(cx);
    }

    fn visible_spell_words(&mut self, cx: &mut Context<Self>) -> Vec<std::ops::Range<usize>> {
        self.spell_analysis
            .as_ref()
            .map(|(_, analysis)| {
                self.editor.update(cx, |editor, _| {
                    let viewport = editor.input_bounds();
                    let line_height = editor.line_height().unwrap_or(px(16.));
                    spellcheck::visible_words(&analysis.words, viewport, line_height, |offset| {
                        editor
                            .range_to_bounds(&(offset..offset))
                            .map(|bounds| bounds.origin)
                    })
                })
            })
            .unwrap_or_default()
    }

    fn prepare_spellcheck(
        &mut self,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> Option<(u64, String, Option<Arc<Analysis>>)> {
        if generation != self.spell_generation
            || self.is_read_only()
            || !self.spell_enabled
            || !spellcheck::is_supported()
        {
            return None;
        }
        let analysis = self
            .spell_analysis
            .as_ref()
            .filter(|(revision, _)| *revision == self.revision)
            .map(|(_, analysis)| analysis.clone());
        let text = if analysis.is_some() {
            String::new()
        } else {
            self.editor.read(cx).value().to_string()
        };
        Some((self.revision, text, analysis))
    }

    fn start_spellcheck(
        &mut self,
        generation: u64,
        revision: u64,
        analysis: Arc<Analysis>,
        cx: &mut Context<Self>,
    ) -> Option<(spellcheck::SpellCheckReceiver, SpellRequestKey, Projection)> {
        if generation != self.spell_generation
            || revision != self.revision
            || self.is_read_only()
            || !self.spell_enabled
            || !spellcheck::is_supported()
        {
            return None;
        }
        self.spell_analysis = Some((self.revision, analysis));
        let words = self.visible_spell_words(cx);
        let projection = Projection::new(self.spell_analysis.as_ref()?.1.as_ref(), &words);
        if projection.text.is_empty() {
            self.spell_request_key = None;
            if !self.spell_diagnostics.is_empty() {
                self.spell_diagnostics.clear();
                self.refresh_spell_decorations(cx);
            }
            return None;
        }
        let key = (self.revision, projection.text.clone(), words);
        if self.spell_request_key.as_ref() == Some(&key) {
            return None;
        }
        self.spell_request_key = Some(key.clone());
        self.spell_request_pending = true;
        Some((
            self.spell_checker
                .check(projection.text.clone(), &self.spell_languages),
            key,
            projection,
        ))
    }

    fn doc_dir(&self) -> PathBuf {
        self.path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default()
    }

    /// Re-resolve embeds/banners after the vault index changed (e.g. an
    /// image appeared that an `![[embed]]` was waiting on). Safe on dirty
    /// docs — only the preview surface is touched.
    pub fn resync_preview(&mut self, cx: &mut Context<Self>) {
        self.sync_preview(cx);
        self.refresh_linked_mentions(cx);
    }

    /// Apply one vault change to this document. The changed set keeps
    /// untouched docs from re-parsing per watcher burst: the preview
    /// re-syncs for this file, for embed/banner sources, and for notes
    /// this document links at. Any note-content change re-resolves
    /// outgoing links and linked mentions because aliases may change.
    pub fn on_vault_files_changed(&mut self, changed: Option<&[PathBuf]>, cx: &mut Context<Self>) {
        let (resync, outgoing, mentions) =
            vault_change_effects(&self.path, &self.outgoing_links, changed);
        if resync {
            self.sync_preview(cx);
        } else if outgoing {
            let raw = self.editor.read(cx).value();
            self.refresh_outgoing(&raw, cx);
        }
        if mentions {
            self.refresh_linked_mentions(cx);
        }
    }

    pub fn refresh_preview_style(&mut self, cx: &mut Context<Self>) {
        self.sync_preview(cx);
    }

    /// Take the palette its window was just given. The theme is one global
    /// that every window swaps as it paints, so a note that followed the
    /// global would repaint its window for each paint of another one.
    pub(crate) fn retheme(&mut self, cx: &mut Context<Self>) {
        let raw = self.editor.read(cx).value();
        self.refresh_decorations(&raw, cx);
        self.refresh_spell_decorations(cx);
        self.schedule_spellcheck(cx);
        self.refresh_preview_style(cx);
        cx.notify();
    }

    /// Notes that `[[link]]` here — drives the preview's mentions footer.
    /// Only runs on open/vault events, not the typing debounce. Uses
    /// cached targets because inbound links only change elsewhere.
    fn refresh_linked_mentions(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let path = self.path.clone();
        self.linked_mentions = vault.read(cx).backlinks_to(&path);
    }

    /// Move the caret to the start of a 1-based line (outline jump).
    pub fn jump_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal_preview_line(line.saturating_sub(1), cx);
        self.editor.update(cx, |editor, cx| {
            let text = editor.value();
            let at = text
                .split_inclusive('\n')
                .take(line.saturating_sub(1))
                .map(|s| s.len())
                .sum::<usize>()
                .min(text.len());
            editor.set_selected_range(at..at, cx);
            editor.focus(window, cx);
        });
    }

    pub(crate) fn preview_line_range(&self, line: usize) -> Option<std::ops::Range<usize>> {
        Some(*self.preview_line_offsets.get(line)?..*self.preview_line_offsets.get(line + 1)?)
    }

    pub fn reveal_preview_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some(&source) = self.preview_line_offsets.get(line) else {
            return;
        };
        let rendered = self.preview.read(cx).rendered_text();
        if self.mapped_preview.as_ref() != Some(&rendered) {
            self.preview_locations =
                preview::match_navigation_blocks(&self.preview_blocks.blocks, rendered.as_str());
            self.mapped_preview = Some(rendered);
        }
        let Some(&(_, start)) = self
            .preview_locations
            .iter()
            .rev()
            .find(|(offset, _)| *offset <= source)
        else {
            return;
        };
        self.preview.update(cx, |preview, cx| {
            let _ = preview.reveal_range(start..start, cx);
        });
        self.preview_sent = Some((line + 1, None));
    }

    /// Goes to a place Preview was at before, for the 1-based `line` there.
    pub(crate) fn return_preview(&mut self, line: usize, top: gpui_kit::ListOffset, cx: &App) {
        self.preview.read(cx).list_state().scroll_to(top);
        self.preview_sent = Some((line, None));
    }

    pub(crate) fn preview_to_top(&mut self, cx: &App) {
        self.preview
            .read(cx)
            .list_state()
            .scroll_to(Default::default());
        self.preview_sent = None;
    }

    /// The reader turns the wheel or presses a button or a key. The line
    /// Preview was sent to counts until the page moves from here.
    pub(crate) fn hold_preview(&mut self, cx: &App) {
        let top = self.preview.read(cx).list_state().logical_scroll_top();
        self.preview_sent = self
            .preview_sent
            .filter(|(_, held)| held.is_none_or(|held| held == top))
            .map(|(line, _)| (line, Some(top)));
    }

    /// The 1-based line Preview is at: the one it was sent to, which need not
    /// be at the top, or else the first on show, and at the end the last.
    pub(crate) fn preview_line(&self, cx: &App) -> usize {
        let list = self.preview.read(cx).list_state();
        let top = list.logical_scroll_top();
        if let Some((line, held)) = self.preview_sent {
            if held.is_none_or(|held| held == top) {
                return line;
            }
        }
        let rows = &self.preview_blocks.rows;
        let at_end = list.is_scrolled_to_end() == Some(true) && top.item_ix > 0;
        let line = if at_end {
            rows.last()
        } else {
            rows.get(top.item_ix)
        };
        line.copied().unwrap_or(1)
    }

    pub fn follow_source_scroll(&mut self, cx: &mut Context<Self>) {
        let line = self
            .editor
            .read(cx)
            .visible_row_range()
            .map(|range| range.start);
        if let Some(line) = line {
            self.reveal_preview_line(line, cx);
        }
    }

    /// Change the text as if every line break in it is "\n", also in a note
    /// from Windows.
    fn edit_lines<R>(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut LineEditor, &mut Context<EditorState>) -> R,
    ) -> R {
        self.editor.update(cx, |editor, cx| {
            let ends = LineEnds::of(&editor.value());
            change(&mut LineEditor::new(editor, ends), cx)
        })
    }

    /// The text as `edit_lines` gives it.
    fn lines_text(&self, cx: &App) -> String {
        let note = self.editor.read(cx).value();
        LineEnds::of(&note).read(&note).into_owned()
    }

    /// Append `line` at end of buffer (a leading newline is inserted
    /// when the file doesn't end with one). The caret stays where it was. One
    /// on the empty last line goes below what is written, and so does one at the
    /// very top, where it is until someone puts it elsewhere; autosave persists
    /// the line.
    pub fn append_line(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        let untouched = self.has_no_caret(cx);
        let editor = self.editor.read(cx);
        let last = untouched || on_empty_last_line(&editor.value(), &editor.selected_range());
        if untouched {
            // Undo leaves it there.
            self.editor.update(cx, |editor, cx| {
                let end = editor.value().len();
                editor.set_selected_range(end..end, cx);
            });
        }
        self.keep_selection(cx, |editor, cx| {
            let ends = LineEnds::of(&editor.value());
            let mut editor = LineEditor::new(editor, ends);
            let text = editor.value();
            let len = text.len();
            editor.set_selected_range(len..len, cx);
            let prefix = if len == 0 || text.to_string().ends_with('\n') {
                ""
            } else {
                "\n"
            };
            editor.replace(format!("{prefix}{line}\n"), window, cx);
        });
        if last {
            self.caret_to_end(cx);
        }
    }

    /// Splice a blank `|  |  |…` row after 1-based source `line` —
    /// the rendered table's "+ New row" affordance.
    pub fn add_table_row(
        &mut self,
        line: usize,
        cols: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.keep_selection(cx, |editor, cx| {
            let ends = LineEnds::of(&editor.value());
            let mut editor = LineEditor::new(editor, ends);
            let text = editor.value().to_string();
            let mut start = 0usize;
            for (ix, l) in text.split_inclusive('\n').enumerate() {
                if ix + 1 == line {
                    let off = start + l.trim_end_matches('\n').len();
                    let mark = crate::table_edit::prefix(l);
                    let row = format!("\n{mark}|{}", "  |".repeat(cols.max(1)));
                    editor.set_selected_range(off..off, cx);
                    editor.replace(row, window, cx);
                    return;
                }
                start += l.len();
            }
        });
    }

    /// Append one cell to every source line in `start..=end` — the
    /// "+ column" affordance. `start + 1` is the GFM separator row and
    /// gets ` --- `; other rows get a blank cell. One edit, so one undo
    /// takes it back.
    pub fn add_table_col(
        &mut self,
        start: usize,
        end: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.keep_selection(cx, |editor, cx| {
            let text = editor.value().to_string();
            let rows = || text.split_inclusive('\n').take(end);
            let from: usize = rows().take(start.saturating_sub(1)).map(str::len).sum();
            let mut wider = String::new();
            for (ix, l) in rows().enumerate().skip(start.saturating_sub(1)) {
                let cell = if ix == start { "---" } else { " " };
                let content = l.trim_end();
                let closed = content.ends_with('|') && !content.ends_with("\\|");
                let bar = if closed { "" } else { " |" };
                wider += &format!("{content}{bar} {cell} |{}", &l[content.len()..]);
            }
            let to = rows().map(str::len).sum();
            editor.set_selected_range(from..to, cx);
            editor.replace(wider, window, cx);
        });
    }

    /// Add, move or remove a row or column of the table whose heading row
    /// is on 1-based `start` and whose last row is on `end`. The whole
    /// table is replaced in one edit, so one undo takes it back.
    pub fn change_table(
        &mut self,
        start: usize,
        end: usize,
        change: crate::table_edit::TableChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_canvas || start == 0 || end <= start {
            return false;
        }
        // The lines of `start..=end`, the last without its line break.
        self.keep_selection(cx, |editor, cx| {
            let text = editor.value().to_string();
            let mut from = None;
            let mut to = text.len();
            let mut lines = Vec::new();
            let mut at = 0usize;
            // A note with Windows line ends keeps them.
            let mut end_of_line = "\n";
            for (ix, line) in text.split_inclusive('\n').enumerate() {
                let number = ix + 1;
                if number == start {
                    from = Some(at);
                    if line.ends_with("\r\n") {
                        end_of_line = "\r\n";
                    }
                }
                if (start..=end).contains(&number) {
                    lines.push(line.trim_end_matches(['\n', '\r']));
                    to = at + line.trim_end_matches(['\n', '\r']).len();
                }
                at += line.len();
            }
            let Some(from) = from else {
                return false;
            };
            let Some(changed) = crate::table_edit::changed(&lines, change) else {
                return false;
            };
            editor.set_selected_range(from..to, cx);
            editor.replace(changed.join(end_of_line), window, cx);
            true
        })
    }

    /// Align the markdown table around the caret — pads every cell to
    /// its column's width and normalizes the `|---|` separator
    /// (Advanced Tables style). Returns false when the caret isn't in
    /// a table.
    pub fn format_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_canvas {
            return false;
        }
        self.edit_lines(cx, |editor, cx| {
            let text = editor.value().to_string();
            let caret = editor.selected_range().start.min(text.len());
            let Some((start, end, out)) = format_table_md(&text, caret) else {
                return false;
            };
            editor.set_selected_range(start..end, cx);
            editor.replace(out, window, cx);
            true
        })
    }

    /// Write the buffer to disk only if its loaded bytes are still current.
    pub fn save(&mut self, cx: &mut Context<Self>) -> std::io::Result<()> {
        self.save_inner(cx, true)
    }

    pub(crate) fn save_without_history(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        self.save_inner(cx, false)
    }

    /// Decisions made in a dialog apply only to the exact versions shown.
    pub(crate) fn resolve_comparison(
        &mut self,
        path: &Path,
        local: &str,
        disk: &str,
        choice: external_file::Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        if self.path != path
            || self.is_read_only()
            || self.editor.read(cx).value().as_bytes() != local.as_bytes()
            || external_file::read(path).as_deref() != Ok(disk)
        {
            self.invalidate_disk_stamp();
            self.check_external(window, cx);
            return Err(FileState::Conflict.error());
        }
        if let external_file::Choice::Both(suffix) = choice {
            let copy = external_file::keep_both(path, suffix, local.as_bytes())?;
            self.set_path(copy);
            self.mark_composer_written(local.as_bytes().to_vec(), cx);
        } else if choice == external_file::Choice::Local {
            if let Some(root) = &self.vault_root {
                history::snapshot_before_write_checked(
                    root,
                    path,
                    disk.as_bytes(),
                    local.as_bytes(),
                )?;
            } else {
                external_file::checkpoint(path, disk)?;
            }
            guarded_write(path, disk.as_bytes(), local.as_bytes())?;
            self.mark_composer_written(local.as_bytes().to_vec(), cx);
        } else {
            self.preserve_draft(cx)?;
            self.disk_stamp = None;
            self.load_observed(disk.to_owned(), window, cx);
        }
        Ok(())
    }

    /// Move the Markdown heading section starting at 1-based `heading_line`
    /// past its adjacent sibling section (up when `!down`, down when `down`).
    /// Returns the new 1-based line number of the moved heading on success.
    pub fn move_heading_section_in_editor(
        &mut self,
        heading_line: usize,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let raw = self.editor.read(cx).value();
        let (updated, next_line) = move_heading_section(&raw, heading_line, down)?;
        self.replace_live_range(0..raw.len(), &updated, window, cx);
        Some(next_line)
    }

    fn save_inner(
        &mut self,
        cx: &mut Context<Self>,
        snapshot_history: bool,
    ) -> std::io::Result<()> {
        let text = self.composer_source(cx);
        let Some(baseline) = self.disk_bytes.as_deref() else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let current = external_file::read(&self.path);
        if current.as_deref() == Ok(text.as_str()) {
            self.mark_composer_written(text.into_bytes(), cx);
            return Ok(());
        }
        if !matches!(&current, Ok(disk) if disk.as_bytes() == baseline) {
            let state = current.err().unwrap_or(FileState::Conflict);
            self.block_save(state, cx);
            return Err(state.error());
        }
        let result =
            external_file::publish(&crate::settings::config_dir(), &self.path, &text, || {
                if let Some(root) = self.vault_root.as_ref().filter(|_| snapshot_history) {
                    history::snapshot_before_write_checked(
                        root,
                        &self.path,
                        baseline,
                        text.as_bytes(),
                    )?;
                }
                guarded_write(&self.path, baseline, text.as_bytes())
            });
        if let Err((error, draft)) = result {
            self.checkpoint = draft;
            let state = match external_file::read(&self.path) {
                Ok(disk) if disk.as_bytes() != baseline => FileState::Conflict,
                Ok(_) => FileState::Unavailable,
                Err(state) => state,
            };
            self.block_save(state, cx);
            return Err(error);
        }
        self.mark_composer_written(text.into_bytes(), cx);
        Ok(())
    }

    pub(crate) fn cli_snapshot_before_write(
        &self,
        vault_root: &Path,
        replacement: &[u8],
    ) -> Result<(), crate::cli::CliError> {
        let baseline = self.disk_bytes.as_deref().ok_or_else(|| {
            crate::cli::CliError::new(
                "The open document cannot be saved as text",
                "Det åpne dokumentet kan ikke lagres som tekst",
            )
        })?;
        if crate::cli::read_bounded_bytes(&self.path)? != baseline {
            return Err(crate::cli::CliError::new(
                "The note changed on disk while appending; no changes were written",
                "Notatet ble endret på disk under tilføying; ingen endringer ble skrevet",
            ));
        }
        history::snapshot_before_write_checked(vault_root, &self.path, baseline, replacement)
            .map_err(|error| {
                crate::cli::CliError::new(
                    format!("Could not save the pre-append history snapshot: {error}"),
                    format!("Kunne ikke lagre historikkbildet før tilføying: {error}"),
                )
            })?;
        Ok(())
    }

    pub fn flush_and_save(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        if self.is_untitled() {
            return if self.editor.read(cx).text().len() == 0 {
                Ok(())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Choose a location for the new note first",
                ))
            };
        }
        if !self.is_read_only()
            && !self.dirty
            && self
                .disk_bytes
                .as_deref()
                .is_some_and(|bytes| bytes != self.editor.read(cx).value().as_bytes())
        {
            self.dirty = true;
            cx.emit(DocumentEvent::Changed);
            cx.notify();
        }
        if self.dirty {
            self.save(cx)
        } else {
            Ok(())
        }
    }

    /// Where Save as writes. A name without an ending gets the note's own.
    pub(crate) fn save_as_path(&self, typed: &Path) -> PathBuf {
        with_ending(typed, self.path.extension())
    }

    /// Save the current editor text to a new path; repoints the document at it.
    pub fn save_as(&mut self, typed: PathBuf, cx: &mut Context<Self>) -> std::io::Result<()> {
        let path = self.save_as_path(&typed);
        if self.is_read_only() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Read-only files cannot be saved as text",
            ));
        }
        if crate::canvas::rejects_canvas_kind_change(&self.path, &path, false) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Save As cannot convert between Canvas and text documents",
            ));
        }
        let text = self.editor.read(cx).value();
        let path = if self.is_untitled() {
            save_new_note(path, text.as_bytes())?
        } else {
            if same_existing_path(&self.path, &path) {
                return self.save(cx);
            }
            // The dialog asks before it replaces the name that was typed, and
            // not about the one that got an ending.
            let unasked = path != typed;
            let path = canonical_save_path(&path)?;
            if unasked || self.conflict || !path.exists() {
                crate::cli::write_new_file(&path, text.as_bytes())?;
            } else {
                let before = external_file::read(&path).map_err(FileState::error)?;
                guarded_write(&path, before.as_bytes(), text.as_bytes())?;
            }
            path
        };
        self.set_path(path);
        self.stats = word_stats(&text);
        self.disk_bytes = Some(text.as_bytes().to_vec());
        self.mtime = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        self.disk_stamp = file_stamp(&self.path);
        self.dirty = false;
        self.clear_block();
        self.revision += 1;
        self.reschedule_spellcheck_for_revision(false, cx);
        self.save_task.take();
        cx.emit(DocumentEvent::Saved);
        cx.notify();
        Ok(())
    }

    pub fn set_location_context(
        &mut self,
        vault_root: Option<PathBuf>,
        vault: Option<Entity<crate::vault::Vault>>,
        image_resolver: ImageResolver,
        cx: &mut Context<Self>,
    ) {
        self.vault_root = vault_root;
        self.vault = vault;
        self.image_resolver = image_resolver;
        if self.vault.is_none() {
            self.linked_mentions.clear();
            self.outgoing_links.clear();
            self.outgoing_unresolved.clear();
        }
        self.sync_preview(cx);
        self.refresh_linked_mentions(cx);
        cx.notify();
    }

    fn clear_block(&mut self) {
        self.conflict = false;
        self.file_state = None;
        self.draft_failed = false;
        self.unsaved_cell = None;
        self.held = false;
        self.checkpoint = None;
    }

    /// Remembers what was typed in a cell. `before` is the note without it.
    pub(crate) fn cell_written(
        &mut self,
        typed: &str,
        database: Option<EntityId>,
        before: &str,
        cx: &App,
    ) {
        let alone = self.disk_bytes.as_deref() == Some(before.as_bytes());
        self.unsaved_cell = Some(UnsavedCell {
            typed: typed.to_owned(),
            database,
            alone: alone.then(|| self.editor.read(cx).value()),
        });
    }

    /// What was typed in a cell, when that is all that is not saved.
    pub(crate) fn only_cell(&self, cx: &App) -> Option<&str> {
        let cell = self.unsaved_cell.as_ref()?;
        let alone = cell.alone.as_ref() == Some(&self.editor.read(cx).value());
        (alone && !cell.typed.is_empty()).then_some(&cell.typed)
    }

    pub(crate) fn preserve_draft(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        if self.is_read_only() {
            return Ok(());
        }
        let text = self.composer_source(cx);
        // A local draft may have been moved or modified since the last pause.
        // Check the actual bytes before allowing a reload or history restore.
        if self
            .checkpoint
            .as_deref()
            .is_some_and(|path| external_file::read(path).as_deref() == Ok(text.as_str()))
        {
            return Ok(());
        }
        let result = external_file::checkpoint(&self.path, &text);
        self.draft_failed = result.is_err();
        cx.notify();
        self.checkpoint = Some(result?);
        Ok(())
    }

    fn block_save(&mut self, state: FileState, cx: &mut Context<Self>) {
        self.save_task.take();
        self.disk_stamp = None;
        if let Some(base) = &self.disk_bytes {
            self.dirty = self.editor.read(cx).value().as_bytes() != base.as_slice();
            if self.dirty || matches!(state, FileState::Missing | FileState::Pending) {
                let _ = self.preserve_draft(cx);
            }
        }
        if self.file_state != Some(state) {
            self.file_state = Some(state);
            self.conflict = true;
            cx.emit(DocumentEvent::Changed);
            cx.notify();
        }
    }

    /// Load `text` into the editor as a user edit (dirty, syncs preview).
    /// Used to restore a history snapshot.
    pub fn restore_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        if self.is_canvas {
            let current = self.editor.read(cx).value().to_string();
            self.apply_canvas_snapshot(&current, &text, None, window, cx);
            return;
        }
        self.editor.update(cx, |editor, cx| {
            editor.replace_all(text, window, cx);
        });
    }

    /// Insert an expanded template at the caret, replacing any selection.
    /// Template frontmatter merges into the note's (see
    /// `templater::merge_into`) and only the body goes in at the caret;
    /// `cursor` (an offset into `expanded`) marks where the caret lands.
    /// `false`, with nothing inserted, when the note's own properties can't
    /// take more.
    pub fn insert_template(
        &mut self,
        expanded: &str,
        cursor: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_canvas {
            return true;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let doc = editor.value().to_string();
            // The template is a file too, with line breaks of its own.
            let ends = editor.ends.of_other();
            let cursor = cursor.map(|at| ends.place_read(expanded, at));
            let expanded = &*ends.read(expanded);
            let (frontmatter, body) = crate::templater::merge_into(&doc, expanded);
            if frontmatter
                .as_ref()
                .is_some_and(|edit| !crate::properties::keeps_properties(&doc, edit))
            {
                return false;
            }
            // `body` is a suffix of `expanded`.
            let skipped = expanded.len() - body.len();
            let sel = editor.selected_range();
            let (mut start, mut end) = (sel.start, sel.end);
            if let Some((range, text)) = frontmatter {
                if range.start <= start {
                    start = start + text.len() - range.len();
                    end = end + text.len() - range.len();
                }
                editor.set_selected_range(range, cx);
                editor.replace(text, window, cx);
            }
            editor.set_selected_range(start..end, cx);
            editor.replace(body, window, cx);
            if let Some(at) = cursor.and_then(|c| c.checked_sub(skipped)) {
                editor.set_selected_range(start + at..start + at, cx);
            }
            true
        })
    }

    /// Replace the note's YAML frontmatter block. `body` is YAML source
    /// without the `---` delimiters; `None` removes the block entirely.
    /// One undo unit, cursor lands at the end of the block.
    pub fn set_properties(
        &mut self,
        body: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.edit_lines(cx, |editor, cx| {
            let (range, block) = crate::properties::block_edit(&editor.value(), body.as_deref());
            editor.set_selected_range(range, cx);
            editor.replace(block, window, cx);
        });
    }

    /// Makes the note `now`, which differs only in its properties. One undo
    /// step, and the caret stays in its text.
    pub(crate) fn change_properties(
        &mut self,
        now: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        // Told before the change, or Live takes the caret for a placed one.
        let from_top = self.editor.read(cx).selected_range() == (0..0);
        cx.emit(DocumentEvent::Reloaded { from_top });
        self.keep_selection(cx, |editor, cx| {
            if let Some((range, new)) = crate::vim::diff_range(&editor.value(), now) {
                editor.set_selected_range(range, cx);
                editor.replace(new, window, cx);
            }
        });
    }

    /// Append `prop` to the `order:` list of a `.base` spec's
    /// `view_ix`-th view — the column chooser writes through here.
    /// Returns false when the spec can't be located/edited.
    pub fn add_base_column(
        &mut self,
        view_ix: usize,
        prop: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_order(&text, view_ix, prop) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Insert `prop` into the `view_ix`-th view's `order:` next to
    /// `anchor` (before when `after` is false, after otherwise) — the
    /// header "Insert column left/right" write path. Falls back to
    /// appending when the anchor isn't listed.
    pub fn insert_base_column(
        &mut self,
        view_ix: usize,
        prop: &str,
        anchor: &str,
        after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) =
            crate::bases::splice_order_at(&text, view_ix, prop, anchor, after)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Set/delete `entry: value` inside the `view_ix`-th view's
    /// `{map_key}:` nested mapping — the header "Summarize…" write path
    /// (`summaries:`). `None` deletes the entry, dropping the map key
    /// when it was the last one. Returns false when the view or map
    /// can't be located.
    pub fn set_base_view_map_entry(
        &mut self,
        view_ix: usize,
        map_key: &str,
        entry_key: &str,
        value: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) =
            crate::bases::splice_view_map_entry(&text, view_ix, map_key, entry_key, value)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Set/delete `properties: {prop: {displayName: v}}` at spec root —
    /// the header "Rename column" write path. `None` removes the
    /// displayName (header falls back to the prop name). Returns false
    /// when the spec can't be edited.
    pub fn set_base_display_name(
        &mut self,
        prop: &str,
        value: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_root_display_name(&text, prop, value)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Set/delete `formulas: {name: 'expr'}` at spec root — the
    /// formula-column "Edit formula" write path. `None` removes the
    /// formula (and `formulas:` when it was the last). Returns false
    /// when the spec can't be edited.
    pub fn set_base_formula(
        &mut self,
        name: &str,
        expr: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let value = expr.map(|e| format!("'{}'", crate::bases::yaml_squote(e)));
        let Some((start, end, insert)) =
            crate::bases::splice_root_map_entry(&text, "formulas", name, value.as_deref())
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Drop `prop` from the `order:` list of a `.base` spec's
    /// `view_ix`-th view — the header "Hide column" write path.
    /// `current_cols` is the displayed column set, needed when the
    /// spec has no `order:` to remove from. Returns false when the
    /// prop isn't listed or the view can't be located.
    pub fn remove_base_column(
        &mut self,
        view_ix: usize,
        prop: &str,
        current_cols: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) =
            crate::bases::drop_order(&text, view_ix, prop, current_cols)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Rewrite the `view_ix`-th view's `order:` with `cols` — the
    /// header drag-reorder write path. Returns false when the view
    /// can't be located.
    pub fn reorder_base_columns(
        &mut self,
        view_ix: usize,
        cols: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::reorder_order(&text, view_ix, cols) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Append a `{type: kind, name:}` item to the spec's `views:` list —
    /// the "+ view" tab writes through here. Returns false when the
    /// spec can't be edited.
    pub fn add_base_view(
        &mut self,
        name: &str,
        kind: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_view(&text, name, kind) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Rewrite the `view_ix`-th view's `name:` — the tab "Rename view"
    /// write path. Returns false when the view can't be located.
    pub fn rename_base_view(
        &mut self,
        view_ix: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_name(&text, view_ix, name) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Set or clear a scalar key on the `view_ix`-th view item —
    /// `group_by:` from the tab "Group by…" menu. Returns false when
    /// the view (or a key to clear) can't be located.
    pub fn set_base_view_key(
        &mut self,
        view_ix: usize,
        key: &str,
        value: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_view_key(&text, view_ix, key, value)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Append a filter expression to the `view_ix`-th view's `filters:`
    /// — the tab "Filter by…" write path. `op` is one of the picker
    /// ids (`is`, `is not`, `contains`, `does not contain`, `>` `<`
    /// `>=` `<=`, `is empty`, `is not empty`); the empty operators
    /// ignore `value`. Returns false when the view can't be located.
    pub fn add_base_view_filter(
        &mut self,
        view_ix: usize,
        prop: &str,
        op: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Numbers and booleans write unquoted so they compare against
        // typed frontmatter — everything else is a string literal.
        let bare = value.parse::<f64>().is_ok() || value == "true" || value == "false";
        let lit = if bare {
            value.to_string()
        } else {
            format!("\"{value}\"")
        };
        let expr = match op {
            "is" => format!("{prop} == {lit}"),
            "is not" => format!("{prop} != {lit}"),
            "contains" => format!("{prop}.contains({lit})"),
            "does not contain" => format!("!{prop}.contains({lit})"),
            ">" | "<" | ">=" | "<=" => format!("{prop} {op} {lit}"),
            "is empty" => format!("{prop}.isEmpty()"),
            "is not empty" => format!("!{prop}.isEmpty()"),
            _ => format!("{prop} == {lit}"),
        };
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::splice_view_filter(&text, view_ix, &expr)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Remove the `term_ix`-th expression item under the `view_ix`-th
    /// view's `filters:` — the "Remove filter…" write path. Returns
    /// false when the view or term can't be located.
    pub fn remove_base_view_filter(
        &mut self,
        view_ix: usize,
        term_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) =
            crate::bases::splice_view_filter_remove(&text, view_ix, term_ix)
        else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Delete the `view_ix`-th view item from the spec — the tab
    /// "Delete view" write path. Returns false when the view can't
    /// be located.
    pub fn remove_base_view(
        &mut self,
        view_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::drop_view(&text, view_ix) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Copy the `view_ix`-th view item right after itself under
    /// `name` — the tab "Duplicate view" write path. Returns false
    /// when the view can't be located.
    pub fn duplicate_base_view(
        &mut self,
        view_ix: usize,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::duplicate_view(&text, view_ix, name) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Move the `from`-th view item to position `to` in the spec —
    /// the tab drag-reorder write path. Returns false when the views
    /// can't be located.
    pub fn reorder_base_views(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.lines_text(cx);
        let Some((start, end, insert)) = crate::bases::reorder_views(&text, from, to) else {
            return false;
        };
        self.edit_lines(cx, |editor, cx| {
            editor.set_selected_range(start..end, cx);
            editor.replace(&insert, window, cx);
        });
        true
    }

    /// Flip the task-list marker (`[ ]`/`[x]`) on `line` (1-based) —
    /// the preview's interactive checkbox writes back into source.
    /// Line numbers survive `preprocess` rewriting; byte offsets don't.
    /// The found `[x]` still has to follow a list bullet before we splice.
    /// Returns false when the line carries no task marker.
    pub fn toggle_task(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_canvas || self.is_read_only() || self.conflict {
            return false;
        }
        let text = self.editor.read(cx).value();
        let Some((range, mark)) = tick_task(&text, line) else {
            return false;
        };
        self.replace_ranges(&[range], &mark, window, cx);
        true
    }

    /// The raw text of the `col`-th pipe cell on `line` (1-based) —
    /// the preview's editable-table dialog prefills from this.
    pub fn table_cell_text(
        &self,
        line: usize,
        col: usize,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        self.editor.update(cx, |editor, _cx| {
            let text = editor.value().to_string();
            let line_text = text.split('\n').nth(line.saturating_sub(1))?;
            pipe_segments(line_text)
                .get(col)
                .map(|seg| line_text[seg.clone()].trim().to_string())
        })
    }

    /// Replace the `col`-th pipe cell on `line` (1-based) — the preview's
    /// table editor writes back into source. The pipes stay put; the
    /// cell's content becomes ` {text} `. Returns false when the line
    /// has no such cell.
    pub fn set_table_cell(
        &mut self,
        line: usize,
        col: usize,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.keep_selection(cx, |editor, cx| {
            let text = editor.value().to_string();
            let mut start = 0usize;
            for (n, l) in text.split_inclusive('\n').enumerate() {
                if n + 1 != line {
                    start += l.len();
                    continue;
                }
                let line_end = l.strip_suffix('\n').map(|_| l.len() - 1).unwrap_or(l.len());
                let Some(seg) = pipe_segments(&l[..line_end]).get(col).cloned() else {
                    return false;
                };
                // An unescaped `|` would break the row's cells apart.
                let escaped = new_text.trim().replace('|', "\\|");
                // With no bar before it, an empty cell is none, and one that
                // begins as a list or a quote does ends the table.
                let before = match seg.start == crate::table_edit::prefix(l).len() {
                    true if escaped.starts_with(char::is_alphabetic) => "",
                    true => "| ",
                    false => " ",
                };
                // Nor is an empty cell one with no bar after it.
                let last = seg.end == line_end && escaped.is_empty();
                let after = if last { " |" } else { " " };
                editor.set_selected_range(start + seg.start..start + seg.end, cx);
                editor.replace(format!("{before}{escaped}{after}"), window, cx);
                return true;
            }
            false
        })
    }

    /// The link covering the caret — `[[wikilink]]`, `![[embed]]`,
    /// `[label](url)`, or a bare URL token — if there is one. Links are
    /// scanned on the caret's line only; markdown links never span lines.
    pub fn link_at_cursor(&mut self, cx: &mut Context<Self>) -> Option<LinkTarget> {
        self.editor.update(cx, |editor, _cx| {
            let text = editor.value().to_string();
            let cursor = editor.cursor().min(text.len());
            let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = text[cursor..]
                .find('\n')
                .map(|i| cursor + i)
                .unwrap_or(text.len());
            let line = &text[line_start..line_end];
            let rel = cursor - line_start;

            // `[[target]]` and `![[embed]]`
            let mut at = 0;
            while let Some(open) = line[at..].find("[[") {
                let open = at + open;
                let Some(close) = line[open + 2..].find("]]") else {
                    break;
                };
                let close = open + 2 + close;
                // The bang in `![[` counts as inside the span.
                let head = if open > 0 && line.as_bytes()[open - 1] == b'!' {
                    open - 1
                } else {
                    open
                };
                if head <= rel && rel <= close + 2 {
                    return Some(LinkTarget::Note(line[open + 2..close].to_string()));
                }
                at = close + 2;
            }

            // `[label](target)` — vault-relative `.md` paths count as
            // note links, `http(s)` as URLs.
            let mut at = 0;
            while let Some(mid) = line[at..].find("](") {
                let mid = at + mid;
                let Some((target, _, used)) = crate::preview::split_link_dest(&line[mid + 2..])
                else {
                    at = mid + 2;
                    continue;
                };
                let close = mid + 2 + used - 1;
                let Some(open) = line[..mid].rfind('[') else {
                    break;
                };
                if open <= rel && rel <= close {
                    return Some(
                        if target.starts_with("http://") || target.starts_with("https://") {
                            LinkTarget::Url(target.to_string())
                        } else {
                            LinkTarget::Note(markdown_note_target(
                                self.vault_root.as_deref(),
                                &self.path,
                                target,
                            ))
                        },
                    );
                }
                at = close + 1;
            }

            // Bare URL token under the caret.
            let start = line[..rel]
                .rfind(|c: char| c.is_whitespace() || c == '<')
                .map(|i| i + 1)
                .unwrap_or(0);
            let end = line[rel..]
                .find(|c: char| c.is_whitespace() || c == '>')
                .map(|i| rel + i)
                .unwrap_or(line.len());
            let tok = &line[start..end];
            if tok.starts_with("http://") || tok.starts_with("https://") {
                return Some(LinkTarget::Url(tok.to_string()));
            }
            None
        })
    }

    /// A watcher event names this file: forget the stamp so the next
    /// `check_external` compares bytes even when mtime and size match.
    pub fn invalidate_disk_stamp(&mut self) {
        self.disk_stamp = None;
    }

    /// Called when the watcher noticed a filesystem change under this path.
    pub fn check_external(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_untitled() {
            return;
        }
        if self.is_read_only() {
            if let Some(state) = external_file::state(&self.path) {
                self.block_save(state, cx);
                return;
            }
            if self.conflict {
                self.clear_block();
                self.mtime = None;
                cx.notify();
            }
        }
        if let Some(pdf) = &self.pdf {
            pdf.update(cx, |pdf, cx| {
                pdf.set_path(self.path.clone(), cx);
                pdf.check_external(cx);
            });
        }
        if let Ok(views) = self.pdf_embeds.lock() {
            for pdf in views.values() {
                pdf.update(cx, |pdf, cx| pdf.check_external(cx));
            }
        }
        if self.file_preview.is_some() {
            let mtime = std::fs::metadata(&self.path)
                .and_then(|m| m.modified())
                .ok();
            if mtime != self.mtime {
                self.file_preview = Some(
                    crate::file_preview::load(&self.path)
                        .unwrap_or(crate::file_preview::Preview::Binary),
                );
                self.mtime = mtime;
                cx.notify();
            }
            return;
        }
        let Some(baseline) = self.disk_bytes.as_deref() else {
            return;
        };
        // Cheap path: the stamp is unchanged, so the bytes are too —
        // skip the full read. Watcher bursts fire often; an untouched
        // tab then costs one `stat` per burst.
        let stamp = file_stamp(&self.path);
        if let (Some(known), Some(current)) = (self.disk_stamp, stamp) {
            if known == current {
                return;
            }
        }
        let disk = match external_file::read(&self.path) {
            Ok(text) => text,
            Err(state) => {
                self.block_save(state, cx);
                return;
            }
        };
        self.disk_stamp = stamp;
        match external_file::reconcile(
            baseline,
            self.editor.read(cx).value().as_bytes(),
            disk.as_bytes(),
        ) {
            Reconcile::Conflict => self.block_save(FileState::Conflict, cx),
            Reconcile::Reload => {
                // Both clients may have saved successfully while offline. Keep
                // the displaced local version even when this editor is clean.
                if self.preserve_draft(cx).is_ok() {
                    self.load_observed(disk, window, cx);
                } else {
                    self.block_save(FileState::Unavailable, cx);
                }
            }
            Reconcile::Saved => {
                if self.conflict || self.dirty || disk.as_bytes() != baseline {
                    self.disk_bytes = Some(disk.into_bytes());
                    self.dirty = false;
                    self.save_task.take();
                    self.clear_block();
                    cx.emit(DocumentEvent::Changed);
                    cx.notify();
                }
            }
            Reconcile::Resume => {
                // A provider can briefly roll back to the baseline en route to
                // another version. Require an explicit save after a blocked edit.
                if self.conflict {
                    let cell = self.unsaved_cell.take();
                    self.clear_block();
                    (self.unsaved_cell, self.held, self.dirty) = (cell, true, true);
                    cx.emit(DocumentEvent::Changed);
                    cx.notify();
                }
            }
        }
    }

    fn load_observed(&mut self, content: String, window: &mut Window, cx: &mut Context<Self>) {
        let bytes = content.as_bytes().to_vec();
        self.save_task.take();
        self.canvas_history.clear();
        self.revision += 1;
        self.content_revision = self.content_revision.wrapping_add(1);
        self.reloading = true;
        self.vim_internal_text = None;
        self.vim_insert_keystroke_pending = false;
        let from_top = self.editor.update(cx, |editor, cx| {
            // The editor starts over with a new text. Stay where the writer was.
            let selection = editor.selected_range();
            let moved = moved_selection(&editor.value(), &content, &selection);
            let scroll = editor.scroll_offset();
            editor.set_value(content, window, cx);
            editor.set_selected_range(moved, cx);
            editor.set_scroll_offset(scroll, cx);
            selection == (0..0)
        });
        self.reset_vim(cx);
        // Its rows name places in the text that was.
        self.completion_menu.update(cx, |menu, cx| {
            menu.dismiss(cx);
        });
        cx.emit(DocumentEvent::Reloaded { from_top });
        cx.emit(DocumentEvent::Selection);
        self.reloading = false;
        self.disk_bytes = Some(bytes);
        self.mtime = std::fs::metadata(&self.path)
            .and_then(|meta| meta.modified())
            .ok();
        self.reschedule_spellcheck_for_revision(true, cx);
        self.sync_preview(cx);
        self.dirty = false;
        self.clear_block();
        cx.emit(DocumentEvent::Changed);
        cx.notify();
    }

    pub fn is_read_only(&self) -> bool {
        self.is_image || self.file_preview.is_some()
    }

    pub(crate) fn enabled_style_snippets(&self) -> &[String] {
        &self.enabled_style_snippets
    }

    pub(crate) fn disk_matches_loaded(&self) -> bool {
        self.disk_bytes.as_deref().is_some_and(|baseline| {
            external_file::read(&self.path).is_ok_and(|current| current.as_bytes() == baseline)
        })
    }

    pub(crate) fn apply_canvas_snapshot(
        &mut self,
        expected_before: &str,
        new_after: &str,
        group: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_canvas || self.is_read_only() {
            return false;
        }
        let current = self.editor.read(cx).value().to_string();
        if current != expected_before {
            self.canvas_history.clear();
            return false;
        }
        if current == new_after {
            return true;
        }
        self.canvas_history.record(
            Arc::<str>::from(current.as_str()),
            Arc::<str>::from(new_after),
            group,
        );
        self.replace_canvas_source(new_after, window, cx);
        true
    }

    pub(crate) fn undo_canvas(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_canvas || self.is_read_only() {
            return false;
        }
        let current = self.editor.read(cx).value().to_string();
        let target = if redo {
            self.canvas_history.redo(&current)
        } else {
            self.canvas_history.undo(&current)
        };
        let Some(target) = target else {
            return false;
        };
        self.replace_canvas_source(&target, window, cx);
        true
    }

    pub(crate) fn canvas_history_state(&self) -> (bool, bool) {
        (
            self.canvas_history.has_undo(),
            self.canvas_history.has_redo(),
        )
    }

    fn replace_canvas_source(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.reloading = true;
        self.editor.update(cx, |editor, cx| {
            editor.set_value(text.to_string(), window, cx);
        });
        self.reloading = false;
        self.on_edited(window, cx);
    }

    /// Move the lines covered by the selection up or down by one line,
    /// rich (⌥↑/⌥↓). Selection is expanded to whole lines and
    /// follows the moved block.
    pub fn move_block(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.edit_lines(cx, |editor, cx| {
            let text = editor.value().to_string();
            let sel = editor.selected_range();
            let line_start = |i: usize| {
                text[..i.min(text.len())]
                    .rfind('\n')
                    .map(|j| j + 1)
                    .unwrap_or(0)
            };
            let line_end = |i: usize| {
                text[i.min(text.len())..]
                    .find('\n')
                    .map(|j| i.min(text.len()) + j + 1)
                    .unwrap_or(text.len())
            };
            fn strip(s: &str) -> &str {
                s.strip_suffix('\n').unwrap_or(s)
            }

            let start = line_start(sel.start);
            // A selection ending exactly on a line start doesn't include that line.
            let end_anchor = if sel.end > sel.start && text[..sel.end].ends_with('\n') {
                sel.end - 1
            } else {
                sel.end
            };
            let end = line_end(end_anchor);
            let block = &text[start..end];

            let (span, replacement, delta, negate) = if down {
                if end >= text.len() {
                    return;
                }
                let next_end = line_end(end);
                let next = &text[end..next_end];
                (
                    start..next_end,
                    format!("{}\n{}", strip(next), block),
                    next_end - end,
                    false,
                )
            } else {
                if start == 0 {
                    return;
                }
                let prev_start = line_start(start - 1);
                let prev = &text[prev_start..start];
                (
                    prev_start..end,
                    format!("{}\n{}", strip(block), prev),
                    start - prev_start,
                    true,
                )
            };

            editor.set_selected_range(span, cx);
            editor.replace(replacement, window, cx);
            let (ns, ne) = if negate {
                (sel.start - delta, sel.end - delta)
            } else {
                (sel.start + delta, sel.end + delta)
            };
            editor.set_selected_range(ns..ne, cx);
        });
    }

    /// the list continuation: Enter on a list/quote line
    /// inserts `\n` + the same marker (tasks get a fresh `- [ ] `,
    /// ordered lists increment); Enter on a marker-only line just
    /// strips the marker, ending the list. Returns false outside
    /// lists so the default newline proceeds.
    pub fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_canvas {
            return false;
        }
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            if !sel.is_empty() {
                return false;
            }
            let text = editor.value().to_string();
            let caret = sel.start.min(text.len());
            let ls = text[..caret].rfind('\n').map(|j| j + 1).unwrap_or(0);
            let le = text[caret..]
                .find('\n')
                .map(|j| caret + j)
                .unwrap_or(text.len());
            let line = &text[ls..le];
            let trimmed = line.trim_start();
            let indent = &line[..line.len() - trimmed.len()];

            // Table row — Enter appends an empty row with the same
            // column count and lands the caret in its first cell
            //. Separator lines get a normal newline.
            let is_table = trimmed.starts_with('|')
                && trimmed.ends_with('|')
                && trimmed[1..].contains('|')
                && !trimmed
                    .trim_matches('|')
                    .trim()
                    .chars()
                    .all(|c| matches!(c, '-' | ':' | ' '));
            if is_table {
                let cols = trimmed.matches('|').count().saturating_sub(1);
                let row = format!("|{}", "  |".repeat(cols));
                editor.set_selected_range(le..le, cx);
                editor.replace(format!("\n{indent}{row}"), window, cx);
                let at = le + 1 + indent.len() + 2;
                editor.set_selected_range(at..at, cx);
                return true;
            }

            let marker: Option<String> = (|| {
                for b in ["-", "*", "+"] {
                    if let Some(rest) = trimmed.strip_prefix(&format!("{b} ")) {
                        for boxed in ["[ ] ", "[x] ", "[X] "] {
                            if let Some(item) = rest.strip_prefix(boxed) {
                                return Some(if item.trim().is_empty() {
                                    String::new()
                                } else {
                                    format!("{b} [ ] ")
                                });
                            }
                        }
                        return Some(if rest.trim().is_empty() {
                            String::new()
                        } else {
                            format!("{b} ")
                        });
                    }
                }
                if let Some(rest) = trimmed.strip_prefix("> ") {
                    return Some(if rest.trim().is_empty() {
                        String::new()
                    } else {
                        "> ".to_string()
                    });
                }
                let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    let after = &trimmed[digits.len()..];
                    for sep in [". ", ") "] {
                        if let Some(item) = after.strip_prefix(sep) {
                            let n: u64 = digits.parse().unwrap_or(0);
                            return Some(if item.trim().is_empty() {
                                String::new()
                            } else {
                                format!("{}{sep}", n + 1)
                            });
                        }
                    }
                }
                None
            })();

            let Some(marker) = marker else {
                return false;
            };
            if marker.is_empty() {
                // Marker-only line — remove it, leaving a bare line.
                editor.set_selected_range(ls..le, cx);
                editor.replace("", window, cx);
                editor.set_selected_range(ls..ls, cx);
            } else {
                editor.set_selected_range(caret..caret, cx);
                editor.replace(format!("\n{indent}{marker}"), window, cx);
            }
            true
        })
    }

    /// Enter and paste in the editor add the note's own line breaks.
    pub fn follow_line_ends(&self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, _| {
            let own = LineEnds::of(&editor.value()).own();
            editor.set_line_break(own);
        });
    }

    /// Insert `text` at byte `at` as one undo step, keeping the
    /// selection where it was.
    pub fn insert_at(
        &mut self,
        at: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            let text = LineEnds::of(&editor.value()).write(text);
            let sel = editor.selected_range();
            let shift = |b: usize| if b > at { b + text.len() } else { b };
            let (start, end) = (shift(sel.start), shift(sel.end));
            editor.set_selected_range(at..at, cx);
            editor.insert(text.to_string(), window, cx);
            editor.set_selected_range(start..end, cx);
        });
    }

    /// "Copy link to block" — the `^id` of the block at the caret,
    /// adding a fresh one (one undo step, caret kept) when the block
    /// has none. `None` on blank lines, headings, and frontmatter.
    pub fn ensure_block_id(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        if self.is_canvas {
            return None;
        }
        self.edit_lines(cx, |editor, cx| {
            let text = editor.value().to_string();
            let cursor = editor.cursor().min(text.len());
            let (id, insert) = block_anchor(&text, cursor, &new_block_id(&text))?;
            if let Some((at, ins)) = insert {
                let sel = editor.selected_range();
                let shift = |b: usize| if b > at { b + ins.len() } else { b };
                let (start, end) = (shift(sel.start), shift(sel.end));
                editor.set_selected_range(at..at, cx);
                editor.insert(ins, window, cx);
                editor.set_selected_range(start..end, cx);
            }
            Some(id)
        })
    }

    /// Editor menu "Highlight colour": recolor the highlight at the caret,
    /// highlight the selection in that color, or start an empty one.
    pub fn set_highlight_color(
        &mut self,
        emoji: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            let text = editor.value().to_string();
            let (range, new_text, caret) =
                highlight_color_edit(&text, editor.selected_range(), emoji);
            editor.set_selected_range(range, cx);
            editor.replace(new_text, window, cx);
            editor.set_selected_range(caret, cx);
        });
    }

    /// Pasting a URL over a selection wraps the selection in
    /// `[selection](url)` — returns false when nothing is selected so
    /// the caller lets the normal paste through.
    pub fn wrap_selection_in_link(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_canvas {
            return false;
        }
        self.editor.update(cx, |editor, cx| {
            let sel = editor.selected_range();
            if sel.is_empty() {
                return false;
            }
            let text = editor.value().to_string();
            let label = text[sel.clone()].to_string();
            editor.set_selected_range(sel.clone(), cx);
            editor.replace(format!("[{label}]({url})"), window, cx);
            true
        })
    }

    /// Palette "Insert markdown link" — wraps the selection as the
    /// label (`[sel](url)`). `url` comes from the clipboard; when it
    /// is empty the caret lands inside `()` ready to type the target.
    pub fn insert_link(&mut self, url: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.editor.update(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let label = text[sel.clone()].to_string();
            let u = url.unwrap_or("");
            let out = format!("[{label}]({u})");
            editor.set_selected_range(sel.clone(), cx);
            editor.replace(out.clone(), window, cx);
            // Caret inside `()` when no url yet, after `)` when there is.
            let pos = sel.start
                + if u.is_empty() {
                    out.len() - 1
                } else {
                    out.len()
                };
            editor.set_selected_range(pos..pos, cx);
        });
    }

    /// Palette "Insert horizontal rule" — a `---` paragraph at the
    /// caret, separated by blank lines (it starts its own line when
    /// the caret is mid-line).
    pub fn insert_hr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let nl = if sel.start > 0 && !text[..sel.start].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let out = format!("{nl}---\n\n");
            editor.set_selected_range(sel.clone(), cx);
            editor.replace(out.clone(), window, cx);
            let pos = sel.start + out.len() - 1;
            editor.set_selected_range(pos..pos, cx);
        });
    }

    /// Insert an empty 2×2 markdown table at the caret — header row,
    /// separator, one body row. The caret lands in the first header
    /// cell so a header name can be typed right away (the "Insert table").
    pub fn insert_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let nl = if sel.start > 0 && !text[..sel.start].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let out = format!("{nl}|  |  |\n| --- | --- |\n|  |  |\n\n");
            editor.set_selected_range(sel.clone(), cx);
            editor.replace(out.clone(), window, cx);
            let pos = sel.start + nl.len() + 2;
            editor.set_selected_range(pos..pos, cx);
        });
    }

    /// Insert a footnote reference `[^n]` at the selection and append
    /// its `[^n]: ` definition at the end of the document, leaving the
    /// caret after the definition marker so the text can be typed
    /// right away — the "Insert footnote".
    pub fn insert_footnote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let text = editor.value().to_string();
            let mut n = 1usize;
            while text.contains(&format!("[^{n}]")) {
                n += 1;
            }
            editor.replace(format!("[^{n}]"), window, cx);
            let text = editor.value().to_string();
            let tail = if text.ends_with('\n') {
                format!("\n[^{n}]: ")
            } else {
                format!("\n\n[^{n}]: ")
            };
            let end = text.len();
            editor.set_selected_range(end..end, cx);
            editor.replace(tail.clone(), window, cx);
            editor.set_selected_range(end + tail.len()..end + tail.len(), cx);
        });
    }

    /// Wrap the selected lines in an the reference editor callout: a `> [!kind]`
    /// marker line followed by every line quoted `> `. When the block
    /// already is a callout, the marker and quoting come back off. The
    /// `kind` word stays selected so typing replaces it (`note` →
    /// `warning`, `tip`, …).
    pub fn toggle_callout(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let mut ls = text[..sel.start].rfind('\n').map(|j| j + 1).unwrap_or(0);
            let mut le = text[sel.end..]
                .find('\n')
                .map(|j| sel.end + j)
                .unwrap_or(text.len());
            // A caret anywhere inside a quote/callout still targets the
            // whole run — climb `>` lines both ways before looking.
            // (Only when the caret's own line is quoted, so a plain
            // line under a callout isn't absorbed.)
            while ls > 0 && text[ls..le].trim_start().starts_with('>') {
                let pe = ls - 1;
                let ps = text[..pe].rfind('\n').map(|j| j + 1).unwrap_or(0);
                if text[ps..pe].trim_start().starts_with('>') {
                    ls = ps;
                } else {
                    break;
                }
            }
            while le < text.len() {
                let ne = text[le + 1..]
                    .find('\n')
                    .map(|j| le + 1 + j)
                    .unwrap_or(text.len());
                if text[le + 1..ne].trim_start().starts_with('>') {
                    le = ne;
                } else {
                    break;
                }
            }
            let block = &text[ls..le];
            let lines: Vec<&str> = block.split('\n').collect();
            let is_callout = lines
                .first()
                .map(|l| l.trim_start().starts_with("> [!") || l.trim_start().starts_with(">!["))
                .unwrap_or(false);
            let (out, caret) = if is_callout {
                let rest: Vec<&str> = lines
                    .iter()
                    .skip(1)
                    .map(|line| {
                        let t = line.trim_start();
                        t.strip_prefix("> ")
                            .or_else(|| t.strip_prefix('>'))
                            .unwrap_or(t)
                    })
                    .collect();
                (rest.join("\n"), ls..ls)
            } else {
                let mut o = String::with_capacity(block.len() + 32);
                o.push_str("> [!");
                o.push_str(kind);
                o.push(']');
                for line in &lines {
                    o.push('\n');
                    if line.trim().is_empty() {
                        o.push('>');
                    } else {
                        o.push_str("> ");
                        o.push_str(line);
                    }
                }
                (o, ls + 4..ls + 4 + kind.len())
            };
            editor.set_selected_range(ls..le, cx);
            editor.replace(out, window, cx);
            editor.set_selected_range(caret, cx);
        });
    }

    /// Duplicate the line(s) covered by the selection (⌘D). The copy
    /// lands right below and the selection follows it.
    pub fn duplicate_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.edit_lines(cx, |editor, cx| {
            let text = editor.value().to_string();
            let sel = editor.selected_range();
            let line_start = |i: usize| {
                text[..i.min(text.len())]
                    .rfind('\n')
                    .map(|j| j + 1)
                    .unwrap_or(0)
            };
            let line_end = |i: usize| {
                text[i.min(text.len())..]
                    .find('\n')
                    .map(|j| i.min(text.len()) + j + 1)
                    .unwrap_or(text.len())
            };
            let start = line_start(sel.start);
            let end_anchor = if sel.end > sel.start && text[..sel.end].ends_with('\n') {
                sel.end - 1
            } else {
                sel.end
            };
            let end = line_end(end_anchor);
            let stripped = text[start..end]
                .strip_suffix('\n')
                .unwrap_or(&text[start..end]);
            editor.set_selected_range(start..end, cx);
            editor.replace(format!("{stripped}\n{stripped}"), window, cx);
            let delta = stripped.len() + 1;
            editor.set_selected_range(sel.start + delta..sel.end + delta, cx);
        });
    }

    /// Toggle `%%` around the selection — the ⌘/ comment. With
    /// no selection it toggles the current line's trimmed span.
    pub fn toggle_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.editor.update(cx, |editor, cx| {
            let text = editor.value().to_string();
            let sel = editor.selected_range();
            let (start, end) = if sel.is_empty() {
                let ls = text[..sel.start.min(text.len())]
                    .rfind('\n')
                    .map(|j| j + 1)
                    .unwrap_or(0);
                let le = text[sel.start.min(text.len())..]
                    .find('\n')
                    .map(|j| sel.start.min(text.len()) + j)
                    .unwrap_or(text.len());
                let line = &text[ls..le];
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return;
                }
                let off = line.len() - line.trim_start().len();
                (ls + off, ls + off + trimmed.len())
            } else {
                (sel.start, sel.end)
            };
            // Markers may sit just outside the selection (the selection
            // left inside `%%…%%` after a wrap, or a manual inner select)
            // — unwrap those rather than double-wrapping.
            let (span, inner) = if start >= 2
                && end + 2 <= text.len()
                && &text[start - 2..start] == "%%"
                && &text[end..end + 2] == "%%"
            {
                (start - 2..end + 2, Some(text[start..end].to_string()))
            } else if end - start >= 4
                && text[start..end].starts_with("%%")
                && text[start..end].ends_with("%%")
            {
                (start..end, Some(text[start + 2..end - 2].to_string()))
            } else {
                (start..end, None)
            };
            let (replacement, inner_start, inner_len) = match inner {
                Some(inner) => (inner.clone(), span.start, inner.len()),
                None => (format!("%%{}%%", &text[start..end]), start + 2, end - start),
            };
            editor.set_selected_range(span, cx);
            editor.replace(replacement, window, cx);
            editor.set_selected_range(inner_start..inner_start + inner_len, cx);
        });
    }

    /// Insert `text` at the caret for a command, a drop or an import.
    pub(crate) fn insert_at_caret(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        let mut text = text.into();
        self.edit_lines(cx, |editor, cx| {
            let selection = editor.selected_range();
            if selection.is_empty()
                && crate::properties::ends_properties(&editor.value(), selection.start)
            {
                text = format!("\n{text}").into();
            }
            editor.insert(text, window, cx)
        });
    }

    /// Move an untouched caret from above the properties to the first line of
    /// the text, so a command can't break the properties block.
    fn caret_into_body(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let text = editor.value();
            if let Some(at) =
                crate::properties::caret_below_frontmatter(&text, &editor.selected_range())
            {
                editor.set_selected_range(at..at, cx);
            }
        });
    }

    /// Toggle `marker` (`**`, `*`, `~~`, `==`) around the selection —
    /// the inline formatting toggle. With no selection it wraps
    /// the word under the caret; already-wrapped text unwraps.
    pub fn toggle_wrap(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        let editor = self.editor.read(cx);
        let text = editor.value();
        let ends = LineEnds::of(&text);
        let sel = ends.range_read(&text, &editor.selected_range());
        let (updated, selection) =
            crate::live_editor::toggle_wrap_selection(&ends.read(&text), sel, marker);
        self.replace_live_range(0..text.len(), &updated, window, cx);
        self.edit_lines(cx, |ed, cx| ed.set_selected_range(selection, cx));
        self.finish_projected_edit(cx);
    }

    /// Toggle `> ` on every line the selection touches — the "Blockquote" command. Strips it only when every non-empty
    /// line is already quoted.
    pub fn toggle_line_prefix(
        &mut self,
        prefix: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let ls = text[..sel.start.min(text.len())]
                .rfind('\n')
                .map(|j| j + 1)
                .unwrap_or(0);
            let le = text[sel.end.min(text.len())..]
                .find('\n')
                .map(|j| sel.end + j)
                .unwrap_or(text.len());
            let block = &text[ls..le];
            let all_quoted = block
                .lines()
                .filter(|l| !l.trim().is_empty())
                .all(|l| l.trim_start().starts_with(prefix));
            let mut out = String::with_capacity(block.len() + 8);
            for (i, line) in block.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                if all_quoted {
                    let at = line.find(prefix).unwrap_or(line.len());
                    out.push_str(&line[..at]);
                    out.push_str(&line[at + prefix.len()..]);
                } else if line.trim().is_empty() {
                    out.push_str(line);
                } else {
                    out.push_str(prefix);
                    out.push_str(line);
                }
            }
            editor.set_selected_range(ls..le, cx);
            editor.replace(out, window, cx);
            editor.set_selected_range(ls..ls, cx);
        });
    }

    /// Toggle a ``` fence around the selected lines — the palette's
    /// "Code block" command. Unwraps when the selection already sits
    /// between a ``` pair; otherwise wraps whole lines.
    pub fn toggle_fence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let ls = text[..sel.start.min(text.len())]
                .rfind('\n')
                .map(|j| j + 1)
                .unwrap_or(0);
            let le = text[sel.end.min(text.len())..]
                .find('\n')
                .map(|j| sel.end + j)
                .unwrap_or(text.len());
            let block = &text[ls..le];
            // Wrapped already? `…```\n<block>\n```…`
            let pre = &text[..ls];
            let post = &text[le..];
            if let Some(fence_start) = pre.rfind("```") {
                let fence_line_start = pre[..fence_start].rfind('\n').map(|j| j + 1).unwrap_or(0);
                let off = post.len() - post.trim_start_matches('\n').len();
                let closes = post[off..].starts_with("```");
                let only_fence = pre[fence_line_start..].trim_end_matches('\n') == "```" && closes;
                if only_fence {
                    // Drop "```" + its newline (keep the '\n' ending
                    // the block), then the "```\n" opener line.
                    let close_end = post[off..]
                        .find('\n')
                        .map(|j| le + off + j + 1)
                        .unwrap_or(text.len());
                    editor.set_selected_range(le + off..close_end, cx);
                    editor.replace(String::new(), window, cx);
                    editor.set_selected_range(fence_line_start..ls, cx);
                    editor.replace(String::new(), window, cx);
                    editor.set_selected_range(fence_line_start..fence_line_start, cx);
                    return;
                }
            }
            let wrapped = format!("```\n{block}\n```");
            editor.set_selected_range(ls..le, cx);
            editor.replace(wrapped, window, cx);
            editor.set_selected_range(ls + 4..ls + 4, cx);
        });
    }

    /// Strip the list marker a line starts with (`- `, `* `, `+ `,
    /// `- [x] ` task boxes, `1. `/`1) ` ordered). Returns the rest,
    /// or `None` when the line has no marker.
    fn unlist(line: &str) -> Option<&str> {
        let t = line.trim_start();
        for m in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
            if let Some(rest) = t.strip_prefix(m) {
                return Some(rest);
            }
        }
        let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 {
            let after = &t[digits..];
            for sep in [". ", ") "] {
                if let Some(rest) = after.strip_prefix(sep) {
                    return Some(rest);
                }
            }
        }
        None
    }

    /// Toggle a list marker on every line the selection touches —
    /// the "Toggle bulleted/numbered list/checklist".
    /// `style`: `- `, `- [ ] ` or `1. `; existing markers are
    /// stripped first so list styles convert rather than nest.
    pub fn toggle_list(&mut self, style: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let ls = text[..sel.start.min(text.len())]
                .rfind('\n')
                .map(|j| j + 1)
                .unwrap_or(0);
            let le = text[sel.end.min(text.len())..]
                .find('\n')
                .map(|j| sel.end + j)
                .unwrap_or(text.len());
            let block = &text[ls..le];
            let numbered = style == "1. ";
            let all_marked = block.lines().filter(|l| !l.trim().is_empty()).all(|l| {
                let t = l.trim_start();
                if numbered {
                    let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                    digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "))
                } else if style == "- [ ] " {
                    t.starts_with("- [ ] ") || t.starts_with("- [x] ") || t.starts_with("- [X] ")
                } else {
                    t.starts_with(style)
                }
            });
            let mut out = String::with_capacity(block.len() + 16);
            let mut n = 0u64;
            for (i, line) in block.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                if line.trim().is_empty() {
                    out.push_str(line);
                    continue;
                }
                if all_marked {
                    // Remove exactly this style's marker.
                    let t = line.trim_start();
                    let marker_len = if numbered {
                        let digits =
                            t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                        if digits > 0
                            && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "))
                        {
                            digits + 2
                        } else {
                            0
                        }
                    } else if style == "- [ ] " {
                        ["- [ ] ", "- [x] ", "- [X] "]
                            .iter()
                            .find(|m| t.starts_with(**m))
                            .map(|m| m.len())
                            .unwrap_or(0)
                    } else if t.starts_with(style) {
                        style.len()
                    } else {
                        0
                    };
                    let at = line.find(t).unwrap_or(0);
                    out.push_str(&line[..at]);
                    out.push_str(&line[at + marker_len..]);
                } else {
                    // Convert: strip any existing marker, then add.
                    let indent_len = line.len() - line.trim_start().len();
                    let body = Self::unlist(&line[indent_len..])
                        .unwrap_or(line[indent_len..].trim_start());
                    out.push_str(&line[..indent_len]);
                    if numbered {
                        n += 1;
                        out.push_str(&format!("{n}. "));
                    } else {
                        out.push_str(style);
                    }
                    out.push_str(body);
                }
            }
            editor.set_selected_range(ls..le, cx);
            editor.replace(out, window, cx);
            editor.set_selected_range(ls..ls, cx);
        });
    }

    /// Toggle `#`*`level` + ` ` on every line the selection touches —
    /// the "Heading N". Strips any existing ATX marker first
    /// so `# a` → level 2 becomes `## a`; toggles off (plain text)
    /// when every non-empty line is already that level.
    pub fn toggle_heading(&mut self, level: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.caret_into_body(cx);
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let ls = text[..sel.start.min(text.len())]
                .rfind('\n')
                .map(|j| j + 1)
                .unwrap_or(0);
            let le = text[sel.end.min(text.len())..]
                .find('\n')
                .map(|j| sel.end + j)
                .unwrap_or(text.len());
            let block = &text[ls..le];
            let atx = |line: &str| -> (usize, usize) {
                // (heading level, marker length incl. indent) for a line
                // like `   ### text` → (3, 7). (0, 0) when not a heading.
                let t = line.trim_start_matches(' ');
                let hashes = t.len() - t.trim_start_matches('#').len();
                if hashes > 0 && hashes <= 6 && t[hashes..].starts_with(' ') {
                    (hashes, line.len() - t.len() + hashes + 1)
                } else {
                    (0, 0)
                }
            };
            let all_level = block
                .lines()
                .filter(|l| !l.trim().is_empty())
                .all(|l| atx(l).0 == level);
            let prefix = "#".repeat(level) + " ";
            let mut out = String::with_capacity(block.len() + 8);
            for (i, line) in block.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                if line.trim().is_empty() {
                    out.push_str(line);
                    continue;
                }
                let (_, marker_len) = atx(line);
                if all_level {
                    out.push_str(&line[marker_len..]);
                } else {
                    let indent_len = line.len() - line.trim_start_matches(' ').len();
                    out.push_str(&line[..indent_len]);
                    out.push_str(&prefix);
                    out.push_str(&line[marker_len.max(indent_len)..]);
                }
            }
            editor.set_selected_range(ls..le, cx);
            editor.replace(out, window, cx);
            editor.set_selected_range(ls..ls, cx);
        });
    }

    /// ⌘⇧K — delete every line the selection touches, trailing
    /// newline included; the caret lands on the next line (or the
    /// previous one at EOF).
    pub fn delete_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            if text.is_empty() {
                return;
            }
            let ls = text[..sel.start.min(text.len())]
                .rfind('\n')
                .map(|j| j + 1)
                .unwrap_or(0);
            let le = text[sel.end.min(text.len())..]
                .find('\n')
                .map(|j| sel.end + j + 1)
                .unwrap_or(text.len());
            // First line has no leading \n — also drop it from the
            // previous line's end so no blank line remains.
            let (drop_start, drop_end, caret) = if le < text.len() {
                (ls, le, ls)
            } else if ls > 0 {
                (ls - 1, le, ls - 1)
            } else {
                (0, le, 0)
            };
            editor.set_selected_range(drop_start..drop_end, cx);
            editor.replace(String::new(), window, cx);
            let len = editor.value().len();
            editor.set_selected_range(caret.min(len)..caret.min(len), cx);
        });
    }

    /// Byte-exact selected text + its range — `None` when the selection
    /// is empty. Used by "extract to new note".
    pub fn selected_text(&self, cx: &App) -> Option<(String, std::ops::Range<usize>)> {
        let editor = self.editor.read(cx);
        let sel = editor.selected_range();
        let text = editor.value().to_string();
        if sel.is_empty() || sel.end > text.len() {
            return None;
        }
        Some((text[sel.clone()].to_string(), sel))
    }

    /// Open tasks on the caret line or the selected lines, for "Schedule
    /// task…": `(1-based line, text)`.
    pub fn selected_task_lines(&self, cx: &App) -> Vec<(usize, String)> {
        let editor = self.editor.read(cx);
        crate::schedule_tasks::tasks_in_selection(&editor.value(), editor.selected_range())
    }

    pub(crate) fn resize_image(
        &mut self,
        anchor: &crate::image_resize::ResizeAnchor,
        size: Option<(u32, u32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.editor.read(cx).value();
        if self.is_read_only() || self.conflict || self.is_canvas {
            return false;
        }
        let Some(replacement) = anchor.replacement(&current, self.revision, size) else {
            return false;
        };
        if replacement != anchor.original {
            self.replace_range(anchor.source.clone(), replacement, window, cx);
        }
        true
    }

    pub(crate) fn composer_source(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    pub(crate) fn composer_disk_baseline(&self) -> Option<Vec<u8>> {
        self.disk_bytes.clone()
    }

    pub(crate) fn cancel_composer_save(&mut self) {
        self.save_task.take();
    }

    pub(crate) fn composer_heading(
        &self,
        cx: &App,
    ) -> Result<Option<(std::ops::Range<usize>, String)>, crate::note_composer::ComposeError> {
        let editor = self.editor.read(cx);
        crate::note_composer::heading_section(&editor.value(), editor.cursor())
    }

    /// Update the disk baseline after a guarded composer transaction. The
    /// editor replacement itself is deliberately performed by the caller so
    /// native undo history remains intact.
    pub(crate) fn mark_composer_written(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.disk_bytes = Some(bytes);
        self.mtime = std::fs::metadata(&self.path)
            .and_then(|metadata| metadata.modified())
            .ok();
        self.disk_stamp = file_stamp(&self.path);
        self.dirty = false;
        self.clear_block();
        self.revision += 1;
        self.reschedule_spellcheck_for_revision(false, cx);
        self.save_task.take();
        self.sync_preview(cx);
        cx.emit(DocumentEvent::Saved);
        cx.notify();
    }

    pub(crate) fn apply_composer_canvas_snapshot(
        &mut self,
        expected: &[u8],
        bytes: Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_canvas
            || self.is_read_only()
            || self.dirty
            || self.conflict
            || self.disk_bytes.as_deref() != Some(expected)
            || self.editor.read(cx).value().as_bytes() != expected
            || std::fs::read(&self.path).ok().as_deref() != Some(bytes.as_slice())
        {
            return false;
        }
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            return false;
        };
        self.save_task.take();
        self.canvas_history.clear();
        self.replace_canvas_source(&text, window, cx);
        self.canvas_history.clear();
        self.mark_composer_written(bytes, cx);
        true
    }

    /// Replace a byte range that is not the caret's own.
    pub fn replace_range(
        &mut self,
        range: std::ops::Range<usize>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_ranges(&[range], &text, window, cx);
    }

    /// Makes the note `now` in one undo step. The caret and the selection stay
    /// with their text.
    pub(crate) fn rewrite(&mut self, now: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_canvas {
            return;
        }
        self.keep_selection(cx, |editor, cx| editor.replace_all(now, window, cx));
    }

    /// Nobody has put the caret anywhere in the note yet.
    pub(crate) fn has_no_caret(&self, cx: &App) -> bool {
        self.editor.read(cx).selected_range() == (0..0)
    }

    /// Below what a command added, so that one can write on there, also after
    /// redo.
    pub(crate) fn caret_to_end(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let end = editor.value().len();
            editor.set_selected_range(end..end, cx);
        });
        self.finish_projected_edit(cx);
    }

    /// Live and Preview do not show the properties as text. A caret that got
    /// there in Source, or by undo, moves to the text below them. One at the
    /// very top has not been put anywhere yet, and stays.
    pub(crate) fn caret_below_properties(&self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let selection = editor.selected_range();
            if selection == (0..0) {
                return;
            }
            let below = crate::properties::below_frontmatter(&editor.value(), &selection);
            if below != selection {
                editor.set_selected_range(below, cx);
            }
        });
    }

    /// Tab/Shift-Tab inside a `|`-table row hops the caret cell to
    /// cell. Only fires when the caret sits on a table
    /// line; the separator row and other text fall through.
    pub fn table_cell_nav(&mut self, backward: bool, cx: &mut Context<Self>) -> bool {
        self.edit_lines(cx, |editor, cx| {
            let sel = editor.selected_range();
            if !sel.is_empty() {
                return false;
            }
            let text = editor.value().to_string();
            let caret = sel.start.min(text.len());
            let ls = text[..caret].rfind('\n').map(|j| j + 1).unwrap_or(0);
            let le = text[caret..]
                .find('\n')
                .map(|j| caret + j)
                .unwrap_or(text.len());
            let line = &text[ls..le];
            let trimmed = line.trim_start();
            let is_table = trimmed.starts_with('|')
                && trimmed.ends_with('|')
                && trimmed[1..].contains('|')
                && !trimmed
                    .trim_matches('|')
                    .trim()
                    .chars()
                    .all(|c| matches!(c, '-' | ':' | ' '));
            if !is_table {
                return false;
            }
            let bytes = text.as_bytes();
            let next = if backward {
                // Previous `|` strictly before the caret's cell —
                // skip the pipe that opens the current cell.
                let mut scan = caret.min(le);
                while scan > ls && bytes[scan - 1] != b'|' {
                    scan -= 1;
                }
                // `scan` is just after the cell's leading pipe.
                (ls..scan.saturating_sub(1))
                    .rev()
                    .find(|&i| bytes[i] == b'|')
                    .map(|i| i + 1)
            } else {
                (caret..le).find(|&i| bytes[i] == b'|').map(|i| i + 1)
            };
            // Wrap to the adjacent row's first/last cell when this
            // row runs out — the Tab cycle.
            let at = match next {
                Some(at) => at,
                None => {
                    let neighbor = if backward {
                        text[..ls].rfind('\n').map(|j| (j + 1, ls))
                    } else if le < text.len() {
                        Some((le + 1, text.len()))
                    } else {
                        None
                    };
                    let Some((ns, limit)) = neighbor else {
                        return false;
                    };
                    let nle = text[ns..]
                        .find('\n')
                        .map(|j| ns + j)
                        .unwrap_or(limit.min(text.len()));
                    let nline = &text[ns..nle];
                    if !nline.trim_start().starts_with('|') {
                        return false;
                    }
                    if backward {
                        // Last cell of the row above: the `|` before
                        // its trailing pipe.
                        let body = nline.trim_end();
                        if !body.ends_with('|') {
                            return false;
                        }
                        match body[..body.len() - 1].rfind('|').map(|p| ns + p + 1) {
                            Some(at) => at,
                            None => return false,
                        }
                    } else {
                        nline.find('|').map(|i| ns + i + 1).unwrap_or(ns)
                    }
                }
            };
            let mut at = at;
            while at < text.len() && bytes[at] == b' ' {
                at += 1;
            }
            editor.set_selected_range(at..at, cx);
            true
        })
    }

    /// A character of `pair` typed in Source, where the editor would only
    /// write it: a selection gets the pair around it and stays selected, and
    /// the closing half of `==word==` or `'word'` is stepped over.
    pub fn pair_edit(&mut self, pair: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_canvas {
            return false;
        }
        let (open, close) = pair.split_at(pair.len() / 2);
        self.editor.update(cx, |editor, cx| {
            // The system puts the sign in the place of a dead key's.
            if editor.marked_text_range(window, cx).is_some() {
                return false;
            }
            let sel = editor.selected_range();
            let text = editor.value();
            if sel.is_empty() {
                let (before, after) = text.split_at(sel.start);
                let sign = "=%$~'".chars().find(|sign| close.starts_with(*sign));
                let over = sign.is_some_and(|sign| {
                    after.starts_with(sign) && crate::pairs::closes(before, sign)
                });
                if over {
                    editor.set_selected_range(sel.start + 1..sel.start + 1, cx);
                }
                return over;
            }
            let inner = &text[sel.clone()];
            // Alone, or what else is selected gets these words as well.
            editor.set_selected_range(sel.clone(), cx);
            editor.replace(format!("{open}{inner}{close}"), window, cx);
            let s = sel.start + open.len();
            editor.set_selected_range(s..s + inner.len(), cx);
            true
        })
    }

    /// Backspace in Source with the caret between two signs the editor does
    /// not pair, such as `**|**` when the words in bold are gone, deletes
    /// both. Returns false when the caret isn't there so the editor's own
    /// Backspace runs.
    pub fn delete_pair(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_canvas {
            return false;
        }
        self.editor.update(cx, |editor, cx| {
            let sel = editor.selected_range();
            if sel.start != sel.end {
                return false;
            }
            let text = editor.value().to_string();
            let pos = sel.start;
            let (Some(prev), Some(next)) =
                (text[..pos].chars().next_back(), text[pos..].chars().next())
            else {
                return false;
            };
            let paired = (prev, next) == ('<', '>')
                || (prev == next && matches!(prev, '\'' | '~' | '=' | '%' | '$' | '*' | '_'));
            if !paired {
                return false;
            }
            editor.set_selected_range(pos - prev.len_utf8()..pos + next.len_utf8(), cx);
            editor.replace("", window, cx);
            true
        })
    }

    /// Tab/Shift-Tab on list lines — the reference editor indents list items two
    /// spaces instead of inserting a tab. Every list line the
    /// selection touches shifts together; non-list selections fall
    /// through to the editor's default behavior.
    pub fn indent_selection(
        &mut self,
        outdent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_canvas {
            return false;
        }
        self.editor.update(cx, |editor, cx| {
            let sel = editor.selected_range();
            let text = editor.value().to_string();
            let mut edits: Vec<(std::ops::Range<usize>, String, isize)> = vec![];
            let mut ls = text[..sel.start].rfind('\n').map(|j| j + 1).unwrap_or(0);
            while ls <= sel.end.min(text.len()) {
                let le = text[ls..].find('\n').map(|j| ls + j).unwrap_or(text.len());
                let line = &text[ls..le];
                let trimmed = line.trim_start();
                let marker = ["- ", "* ", "+ ", "> "]
                    .iter()
                    .any(|m| trimmed.starts_with(m))
                    || {
                        let digits = trimmed.len()
                            - trimmed
                                .trim_start_matches(|c: char| c.is_ascii_digit())
                                .len();
                        digits > 0
                            && (trimmed[digits..].starts_with(". ")
                                || trimmed[digits..].starts_with(") "))
                    };
                if marker {
                    if outdent {
                        let take = line
                            .chars()
                            .take_while(|c| c.is_whitespace())
                            .take(2)
                            .map(|c| c.len_utf8())
                            .sum::<usize>();
                        if take > 0 {
                            edits.push((ls..ls + take, String::new(), -(take as isize)));
                        }
                    } else {
                        edits.push((ls..ls, "  ".to_string(), 2));
                    }
                }
                if le >= text.len() {
                    break;
                }
                ls = le + 1;
            }
            if edits.is_empty() {
                return false;
            }
            let (mut s, mut e) = (sel.start as isize, sel.end as isize);
            for (range, _, delta) in &edits {
                for point in [&mut s, &mut e] {
                    if range.start <= *point as usize {
                        *point = (*point + delta).max(range.start as isize);
                    }
                }
            }
            for (range, text, _) in edits.into_iter().rev() {
                editor.set_selected_range(range, cx);
                editor.replace(text, window, cx);
            }
            editor.set_selected_range(s.max(0) as usize..e.max(0) as usize, cx);
            true
        })
    }

    /// Read everything the right-click menu needs before it opens. GPUI calls
    /// the menu builder while the editor entity is leased for update, and
    /// reading it there aborts the app.
    pub(crate) fn prepare_source_menu(&mut self, position: Point<Pixels>, cx: &App) {
        self.menu_on_task = self.open_task_at(position, cx);
        self.spell_menu_context =
            self.spell_context_at(position, cx)
                .map(|(range, word, suggestions)| SpellMenuContext {
                    revision: self.revision,
                    range,
                    word,
                    suggestions,
                });
    }

    pub(crate) fn source_menu_context(&self) -> SourceMenuContext {
        SourceMenuContext {
            on_task: self.menu_on_task,
            spelling: self
                .spell_menu_context
                .as_ref()
                .filter(|context| self.spell_enabled && context.revision == self.revision)
                .cloned(),
        }
    }

    /// A right-click inside the selection keeps it. Anywhere else the caret
    /// moves to the clicked line, so look for an open task there.
    fn open_task_at(&self, position: Point<Pixels>, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        let text = editor.value();
        let covers = |range: Range<usize>| {
            let top = editor.range_to_bounds(&(range.start..range.start));
            let bottom = editor.range_to_bounds(&(range.end..range.end));
            top.zip(bottom).is_some_and(|(top, bottom)| {
                position.y >= top.top() && position.y <= bottom.bottom()
            })
        };
        let selection = editor.selected_range();
        if !selection.is_empty() && covers(selection.clone()) {
            return !crate::schedule_tasks::tasks_in_selection(&text, selection).is_empty();
        }
        let mut start = 0;
        let lines: Vec<_> = text
            .split_inclusive('\n')
            .map(|line| {
                let range = start..start + line.trim_end_matches('\n').len();
                start += line.len();
                range
            })
            .collect();
        crate::properties::open_task_lines(&text)
            .into_iter()
            .filter_map(|(line, _)| lines.get(line - 1).cloned())
            .any(covers)
    }

    fn spell_context_at(
        &self,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<(std::ops::Range<usize>, String, Vec<String>)> {
        let analysis = self
            .spell_analysis
            .as_ref()
            .filter(|(revision, _)| *revision == self.revision)?
            .1
            .clone();
        let source = &analysis.text;
        let visible_words = {
            let editor = self.editor.read(cx);
            let viewport = editor.input_bounds();
            let line_height = editor.line_height().unwrap_or(px(16.));
            spellcheck::visible_words(&analysis.words, viewport, line_height, |offset| {
                editor
                    .range_to_bounds(&(offset..offset))
                    .map(|bounds| bounds.origin)
            })
        };
        let range = self
            .spell_diagnostics
            .iter()
            .filter(|range| visible_words.contains(*range))
            .find(|range| {
                let Some(word) = source.get((*range).clone()) else {
                    return false;
                };
                word.char_indices().any(|(offset, character)| {
                    let start = range.start + offset;
                    self.editor
                        .read(cx)
                        .range_to_bounds(&(start..start + character.len_utf8()))
                        .is_some_and(|bounds| bounds.contains(&position))
                })
            })?
            .clone();
        let word = source.get(range.clone())?.to_string();
        let suggestions = self.spell_checker.suggestions(&word, &self.spell_languages);
        Some((range, word, suggestions))
    }

    pub(crate) fn apply_spell_correction(
        &mut self,
        action: &SpellCorrection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.spell_target_matches(
            action.revision,
            action.start,
            action.end,
            &action.original,
            cx,
        ) {
            return false;
        }
        let changed = self.editor.update(cx, |editor, cx| {
            let text = editor.value();
            let range = action.start..action.end;
            if range.end > text.len()
                || !text.is_char_boundary(range.start)
                || !text.is_char_boundary(range.end)
                || text.get(range.clone()) != Some(action.original.as_str())
            {
                return false;
            }
            editor.set_selected_range(range, cx);
            editor.replace(action.replacement.clone(), window, cx);
            true
        });
        changed
    }

    pub(crate) fn ignore_spell_word(
        &mut self,
        action: &SpellIgnore,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.spell_target_matches(
            action.revision,
            action.start,
            action.end,
            &action.original,
            cx,
        ) {
            return false;
        }
        self.spell_checker.ignore(&action.original);
        self.clear_spellcheck(cx);
        self.schedule_spellcheck(cx);
        true
    }

    pub(crate) fn learn_spell_word(&mut self, action: &SpellLearn, cx: &mut Context<Self>) -> bool {
        if !self.spell_target_matches(
            action.revision,
            action.start,
            action.end,
            &action.original,
            cx,
        ) {
            return false;
        }
        self.spell_checker.learn(&action.original);
        self.clear_spellcheck(cx);
        self.schedule_spellcheck(cx);
        true
    }

    fn spell_target_matches(
        &self,
        revision: u64,
        start: usize,
        end: usize,
        original: &str,
        cx: &App,
    ) -> bool {
        let text = self.editor.read(cx).value();
        self.spell_enabled
            && !self.is_read_only()
            && spellcheck::target_matches(&text, self.revision, revision, start, end, original)
    }

    pub(crate) fn refresh_canvas_settings(&self, settings: &Settings, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas_view {
            let style = self.resolved_style.clone();
            let enabled_style_snippets = self.enabled_style_snippets.clone();
            canvas.update(cx, |canvas, cx| {
                canvas.refresh_settings(
                    settings.language,
                    settings.properties_visibility,
                    style,
                    enabled_style_snippets,
                    cx,
                )
            });
        }
    }

    /// Apply live-editing settings onto this editor.
    pub fn apply_settings(
        &mut self,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.enabled_style_snippets != settings.enabled_style_snippets {
            self.enabled_style_snippets = settings.enabled_style_snippets.clone();
            self.refresh_style(cx);
        }
        self.refresh_canvas_settings(settings, cx);
        if let Some(pdf) = &self.pdf {
            pdf.update(cx, |pdf, cx| {
                pdf.set_language(settings.language, window, cx)
            });
        }
        let spell_changed = self.spell_enabled != settings.spellcheck_enabled
            || self.spell_languages != settings.spellcheck_languages;
        self.spell_enabled = settings.spellcheck_enabled;
        self.spell_languages = settings.spellcheck_languages.clone();
        let vim_enabled = settings.vim_mode && !self.is_canvas;
        if self.vim_enabled != vim_enabled {
            self.vim_enabled = vim_enabled;
            self.reset_vim(cx);
            self.vim_internal_text = None;
            self.vim_insert_keystroke_pending = false;
            cx.emit(DocumentEvent::Selection);
        }
        if spell_changed {
            self.spell_analysis = None;
            self.clear_spellcheck(cx);
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_soft_wrap(settings.soft_wrap, window, cx);
            editor.set_line_number(settings.show_line_numbers, window, cx);
            editor.set_tab_size(
                TabSize {
                    tab_size: settings.tab_size,
                    hard_tabs: false,
                },
                cx,
            );
        });
        if spell_changed {
            self.schedule_spellcheck(cx);
        }
        cx.notify();
    }

    pub(crate) fn refresh_style(&mut self, cx: &mut Context<Self>) {
        let Some(catalog) = cx.try_global::<crate::style_snippets::StyleSnippetCatalog>() else {
            self.resolved_style =
                std::sync::Arc::new(crate::style_snippets::ResolvedStyle::default());
            return;
        };
        self.resolved_style = std::sync::Arc::new(crate::typography::note(
            crate::style_snippets::resolve(
                &catalog.snapshot,
                &self.enabled_style_snippets,
                &self.css_classes,
                cx.theme().is_dark(),
            ),
            cx,
        ));
    }
}

fn normalize_vim_key(keystroke: &Keystroke) -> Option<VimKey> {
    if keystroke.modifiers.control {
        return match keystroke.key.as_str() {
            "r" => Some(VimKey::CtrlR),
            "[" | "bracketleft" | "openbracket" => Some(VimKey::Escape),
            _ => None,
        };
    }
    match keystroke.key.as_str() {
        "escape" => Some(VimKey::Escape),
        "enter" | "return" => Some(VimKey::Enter),
        "backspace" => Some(VimKey::Backspace),
        "delete" => Some(VimKey::Delete),
        _ => {
            let value = keystroke
                .key_char
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or(&keystroke.key);
            (!value.is_empty()).then(|| VimKey::Text(value.to_string()))
        }
    }
}

/// Turn a local Markdown destination into the same vault target as Preview.
fn markdown_note_target(root: Option<&Path>, source: &Path, raw: &str) -> String {
    let (path, fragment) = raw
        .split_once('#')
        .map_or((raw, None), |(path, fragment)| (path, Some(fragment)));
    let mut target = root
        .and_then(|root| {
            let file = crate::vault::markdown_target(Some(root), source.parent()?, path)?;
            Some(
                file.strip_prefix(root)
                    .ok()?
                    .to_string_lossy()
                    .replace('\\', "/"),
            )
        })
        .unwrap_or_else(|| {
            crate::vault::percent_decode(path.split('?').next().unwrap_or_default())
        });
    if let Some(fragment) = fragment {
        target.push('#');
        target.push_str(&crate::vault::percent_decode(fragment));
    }
    target
}

/// What `link_at_cursor` resolved — a vault note or an external URL.
pub enum LinkTarget {
    /// `[[target]]` / `![[target]]` / `[label](path.md)` — still the
    /// raw link text; `Vault::resolve_wikilink` maps it to a path.
    Note(String),
    /// `http(s)` destination — opened in the system browser.
    Url(String),
}

/// The edit that ticks or unticks the task on `line` (1-based) of `text`.
fn tick_task(text: &str, line: usize) -> Option<(Range<usize>, String)> {
    let start = text
        .split_inclusive('\n')
        .take(line.checked_sub(1)?)
        .map(str::len)
        .sum::<usize>();
    let seg = text[start..].split_inclusive('\n').next()?;
    let rel = seg.find('[')?;
    let next = match (seg.as_bytes().get(rel + 1), seg.as_bytes().get(rel + 2)) {
        (Some(b' '), Some(b']')) => "x",
        (Some(b'x') | Some(b'X'), Some(b']')) => " ",
        _ => return None,
    };
    // `- [ ]` / `* [ ]` / `+ [ ]` / `1. [ ]` — the `[` must
    // follow a list bullet on its line.
    let prefix = seg[..rel].trim_end();
    let bullet = prefix.ends_with('-')
        || prefix.ends_with('*')
        || prefix.ends_with('+')
        || prefix
            .rsplit(' ')
            .next()
            .and_then(|t| t.strip_suffix('.'))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if !bullet {
        return None;
    }
    let today = chrono::Local::now().date_naive();
    if next == "x" {
        // A repeating task moves to its next day and stays open.
        if let Some(edit) = crate::task_plan::recurrence_edit(text, line, today).ok()? {
            return Some(edit);
        }
    }
    // One change, so one undo also takes back the day a line
    // in Tasks notation was done.
    let row = seg.trim_end_matches(['\n', '\r']);
    let done = (next == "x").then_some(today);
    let (range, mark) = crate::task_plan::tick_edit(row, rel + 1, done);
    Some((start + range.start..start + range.end, mark))
}

/// Byte offsets of the `==` highlight delimiters in `line`, in order —
/// inline code and `===` runs don't count, as for the highlight wash.
pub(crate) fn highlight_delimiters(line: &str) -> Vec<usize> {
    let bytes = line.as_bytes();
    let mut marks = Vec::new();
    let (mut i, mut in_code) = (0, false);
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
        } else if !in_code
            && bytes[i] == b'='
            && bytes.get(i + 1) == Some(&b'=')
            && bytes.get(i + 2) != Some(&b'=')
            && (i == 0 || bytes[i - 1] != b'=')
        {
            marks.push(i);
            i += 2;
            continue;
        }
        i += 1;
    }
    marks
}

/// The edit behind `set_highlight_color`: `(range to replace, new
/// text, selection after)`. A selection becomes `==<emoji>sel==`; a
/// caret inside `==…==` on its line swaps the leading color emoji;
/// anywhere else inserts `==<emoji>==` with the caret inside.
fn highlight_color_edit(
    text: &str,
    sel: std::ops::Range<usize>,
    emoji: &str,
) -> (std::ops::Range<usize>, String, std::ops::Range<usize>) {
    let sel = sel.start.min(text.len())..sel.end.min(text.len());
    if !sel.is_empty() {
        let inner = &text[sel.clone()];
        let start = sel.start + 2 + emoji.len();
        return (
            sel.clone(),
            format!("=={emoji}{inner}=="),
            start..start + inner.len(),
        );
    }
    let at = sel.start;
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let line = &text[line_start..line_end];
    // `==…==` spans on the line, paired left to right.
    let marks: Vec<usize> = highlight_delimiters(line)
        .into_iter()
        .map(|i| line_start + i)
        .collect();
    for &[open, close] in marks.as_chunks::<2>().0 {
        if (open + 2..=close).contains(&at) {
            let body = open + 2;
            let old = crate::preview::HIGHLIGHT_COLORS
                .iter()
                .find(|(e, _)| text[body..close].starts_with(e))
                .map_or(0, |(e, _)| e.len());
            let shift = |p: usize| {
                if p > body {
                    p + emoji.len() - old.min(p - body)
                } else {
                    p
                }
            };
            let caret = shift(at).max(body + emoji.len());
            return (body..body + old, emoji.to_string(), caret..caret);
        }
    }
    let caret = at + 2 + emoji.len();
    (at..at, format!("=={emoji}=="), caret..caret)
}

fn note_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string()
}

/// The `id` of a line's trailing ` ^id` block marker (or of a lone
/// `^id` line). A `^` anywhere else in a line is text.
pub(crate) fn trailing_block_id(line: &str) -> Option<&str> {
    let t = line.trim_end();
    let pos = t.rfind('^')?;
    let id = &t[pos + 1..];
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        && (t[..pos].trim().is_empty() || t[..pos].ends_with(' '));
    valid.then_some(id)
}

/// Code, or a formula over several lines, and the line it begins on.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Literal {
    Code(usize),
    Formula(usize),
}

/// The lines where a `^2` at the end is text and no block id. Code is what the
/// Markdown parser says it is, also in quotes and lists. A formula ends at the
/// first line that ends with `$$`, which can have an id: `$$ ^id`. Nothing is
/// parsed here, as an embedded block asks for this each time it is drawn.
pub(crate) fn literal_lines(lines: &[&str]) -> Vec<Option<Literal>> {
    let mut found = vec![None; lines.len()];
    let mut fences = crate::properties::FenceTracker::default();
    // Where the code and the formula that are open began.
    let (mut code, mut formula) = (None::<usize>, None::<(usize, usize, usize)>);
    // The quotes and list items the line is in: see `container`.
    let mut inside = Vec::new();
    // Properties hold no code.
    let ends = |line: &&str| matches!(line.trim_end(), "---" | "...");
    let body = match lines.split_first() {
        Some((open, rest)) if open.trim_end() == "---" => {
            rest.iter().position(ends).map_or(0, |at| at + 2)
        }
        _ => 0,
    };
    for (ix, line) in lines.iter().enumerate().skip(body) {
        let line = spaces_for_tabs(line.trim_end());
        let (mut text, mut depth) = (line.as_ref(), 0);
        while let Some(rest) = inside.get(depth).and_then(|width| goes_on(text, *width)) {
            (text, depth) = (rest, depth + 1);
        }
        // Code and formulas end with what they are in, before the blank lines.
        if depth < inside.len() && code.take().is_some() {
            fences = Default::default();
            let last = lines[..ix].iter().rposition(|line| !line.trim().is_empty());
            found[last.map_or(0, |at| at + 1)..ix].fill(None);
        }
        formula = formula.filter(|(_, _, at)| *at <= depth);
        if code.is_none() {
            inside.truncate(depth);
            while let Some((width, rest)) = container(text) {
                inside.push(width);
                text = rest;
            }
        }
        // Four spaces in it is code without fences, which ends with its lines.
        let far = text.starts_with("    ");
        if code.is_some() && far || fences.in_fence(text) {
            if code.is_none() && far {
                inside.push(4);
            }
            found[ix] = Some(Literal::Code(*code.get_or_insert(ix)));
            code = code.filter(|_| fences.in_fence(""));
            continue;
        }
        if text.matches("$$").count() % 2 == 0 {
            continue;
        }
        let id = trailing_block_id(text).map_or(0, |id| id.len() + 1);
        let text = text[..text.len() - id].trim();
        match formula {
            Some((at, first, _)) if text.ends_with("$$") => {
                for line in &mut found[first..ix] {
                    line.get_or_insert(Literal::Formula(at));
                }
                formula = None;
            }
            // `$$ ^id` can begin one too, and has no formula on its line.
            None if text.starts_with("$$") => {
                formula = Some((ix, ix + usize::from(text == "$$"), inside.len()));
            }
            _ => {}
        }
    }
    found
}

/// The quote or list item that `text` begins with: how far in its lines are,
/// 0 for a quote, and what comes after its mark.
fn container(text: &str) -> Option<(usize, &str)> {
    let start = text.trim_start_matches(' ');
    let indent = text.len() - start.len();
    if indent > 3 {
        return None;
    }
    if let Some(rest) = start.strip_prefix('>') {
        return Some((0, rest.strip_prefix(' ').unwrap_or(rest)));
    }
    let digits = start.chars().take_while(char::is_ascii_digit).count();
    let mark = match start.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => 1,
        b'.' | b')' if (1..10).contains(&digits) => digits + 1,
        _ => return None,
    };
    let rest = &start[mark..];
    let gap = match rest.len() - rest.trim_start_matches(' ').len() {
        0 if !rest.is_empty() => return None,
        gap @ 1..=4 => gap,
        _ => 1,
    };
    Some((indent + mark + gap, rest.get(gap..).unwrap_or_default()))
}

/// What a line has after the mark of a quote, or after the indent of a list
/// item, that is open. `None` when the line is not in it.
fn goes_on(text: &str, width: usize) -> Option<&str> {
    if width == 0 {
        return container(text).and_then(|(width, rest)| (width == 0).then_some(rest));
    }
    if text.trim().is_empty() {
        return Some("");
    }
    let blank = text.get(..width)?.trim_start_matches(' ').is_empty();
    blank.then(|| &text[width..])
}

/// `line` with its tabs as spaces, as wide as Markdown counts them.
fn spaces_for_tabs(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\t') {
        return line.into();
    }
    let mut out = String::with_capacity(line.len() + 8);
    for c in line.chars() {
        match c {
            '\t' => out.push_str(&"    "[out.len() % 4..]),
            c => out.push(c),
        }
    }
    out.into()
}

/// A random six-character block id not yet used in `text`.
fn new_block_id(text: &str) -> String {
    use std::hash::BuildHasher;
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let state = std::collections::hash_map::RandomState::new();
    for salt in 0u64.. {
        let mut n = state.hash_one((std::time::SystemTime::now(), salt));
        let id: String = (0..6)
            .map(|_| {
                let c = CHARS[(n % CHARS.len() as u64) as usize] as char;
                n /= CHARS.len() as u64;
                c
            })
            .collect();
        if !text.contains(&format!("^{id}")) {
            return id;
        }
    }
    unreachable!()
}

#[derive(Clone, Copy, PartialEq)]
enum BlockKind {
    Blank,
    Heading,
    Anchor,
    List,
    /// A list item that begins with a formula. The lines after it are `Para`.
    Formula,
    Quote,
    Table,
    /// Fenced code; the payload is the opening fence's line index.
    Code(usize),
    Para,
}

/// The block around byte `cursor` and where its id lives — the
/// "copy link to block" anchor. Paragraphs and list items carry a
/// trailing ` ^id`; quotes, tables, and code fences get a lone `^id`
/// line after the block, set off by blank lines. Returns the id the
/// block already has, or `new_id` plus the `(offset, text)` insert
/// that adds it. `None` on blank lines, headings, and frontmatter.
fn block_anchor(
    text: &str,
    cursor: usize,
    new_id: &str,
) -> Option<(String, Option<(usize, String)>)> {
    let (lines, kinds) = block_kinds(text);
    block_anchor_in(&lines, &kinds, cursor, new_id)
}

/// The lines of `text` with their offsets, and what each belongs to.
fn block_kinds(text: &str) -> (Vec<(usize, &str)>, Vec<BlockKind>) {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut off = 0;
    for l in text.split_inclusive('\n') {
        lines.push((off, l.trim_end_matches('\n').trim_end_matches('\r')));
        off += l.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        lines.push((off, ""));
    }

    // Frontmatter is not a block: its lines stay blank.
    let mut first = 0;
    if lines[0].1 == "---" {
        if let Some(close) = lines.iter().skip(1).position(|(_, l)| *l == "---") {
            first = close + 2;
        }
    }

    let literal = literal_lines(&lines.iter().map(|(_, line)| *line).collect::<Vec<_>>());
    // A quote is one block, whatever is in it.
    let quoted = |ix: usize| lines[ix].1.trim_start().starts_with('>');
    let mut kinds = vec![BlockKind::Blank; lines.len()];
    for ix in first..lines.len() {
        let s = lines[ix].1.trim_start();
        match literal[ix] {
            Some(Literal::Code(open)) if !quoted(open) => {
                kinds[ix] = BlockKind::Code(open);
                continue;
            }
            // Also an empty line, or one that begins with a minus.
            Some(Literal::Formula(open)) if open < ix && !quoted(open) => {
                kinds[ix] = BlockKind::Para;
                continue;
            }
            _ => {}
        }
        let b = s.as_bytes();
        let hashes = s.chars().take_while(|&c| c == '#').count();
        let digits = s.chars().take_while(char::is_ascii_digit).count();
        kinds[ix] = if s.is_empty() {
            BlockKind::Blank
        } else if (1..=6).contains(&hashes) && matches!(b.get(hashes), None | Some(b' ')) {
            BlockKind::Heading
        } else if s.starts_with('^')
            && trailing_block_id(s).is_some_and(|id| id.len() + 1 == s.trim_end().len())
        {
            BlockKind::Anchor
        } else if s.starts_with('>') {
            BlockKind::Quote
        } else if s.starts_with('|') {
            BlockKind::Table
        } else if (matches!(b[0], b'-' | b'*' | b'+') && matches!(b.get(1), None | Some(b' ')))
            || (digits > 0
                && matches!(b.get(digits), Some(b'.' | b')'))
                && matches!(b.get(digits + 1), None | Some(b' ')))
        {
            // An older note can have its id on the first line: `- $$ ^id`.
            let formula = Some(Literal::Formula(ix));
            let below = literal.get(ix + 1) == Some(&formula) && trailing_block_id(s).is_none();
            if literal[ix] == formula || below {
                BlockKind::Formula
            } else {
                BlockKind::List
            }
        } else {
            BlockKind::Para
        };
    }
    (lines, kinds)
}

fn block_anchor_in(
    lines: &[(usize, &str)],
    kinds: &[BlockKind],
    cursor: usize,
    new_id: &str,
) -> Option<(String, Option<(usize, String)>)> {
    let cur = lines.iter().rposition(|(start, _)| *start <= cursor)?;
    let kind = kinds[cur];
    let mut last = cur;
    match kind {
        BlockKind::Blank | BlockKind::Heading => return None,
        BlockKind::Anchor => {
            return trailing_block_id(lines[cur].1).map(|id| (id.to_string(), None))
        }
        BlockKind::List => {}
        BlockKind::Para | BlockKind::Formula => {
            while kinds.get(last + 1) == Some(&BlockKind::Para) {
                last += 1;
            }
        }
        BlockKind::Quote | BlockKind::Table | BlockKind::Code(_) => {
            while kinds.get(last + 1) == Some(&kind) {
                last += 1;
            }
        }
    }

    let (start, line) = lines[last];
    let text = matches!(kind, BlockKind::List | BlockKind::Para | BlockKind::Formula);
    if text || kind == BlockKind::Quote {
        if let Some(id) = trailing_block_id(line) {
            return Some((id.to_string(), None));
        }
    }
    if text {
        let at = start + line.trim_end().len();
        return Some((new_id.to_string(), Some((at, format!(" ^{new_id}")))));
    }

    // Structured block: an existing lone `^id` line right after it,
    // or after one blank line, already names it.
    let next = |n: usize| kinds.get(last + n).copied();
    let anchor_at = match (next(1), next(2)) {
        (Some(BlockKind::Anchor), _) => Some(last + 1),
        (Some(BlockKind::Blank), Some(BlockKind::Anchor)) => Some(last + 2),
        _ => None,
    };
    if let Some(a) = anchor_at {
        return trailing_block_id(lines[a].1).map(|id| (id.to_string(), None));
    }
    let tail = if matches!(next(1), None | Some(BlockKind::Blank)) {
        ""
    } else {
        "\n"
    };
    Some((
        new_id.to_string(),
        Some((start + line.len(), format!("\n\n^{new_id}{tail}"))),
    ))
}

/// A linkable block in a note, for `[[note#^` completion.
pub(crate) struct BlockCandidate {
    /// The block's existing `^id`, if it has one.
    pub id: Option<String>,
    /// Its first line, trimmed — the completion label.
    pub first_line: String,
    /// Byte offset of that first line.
    pub at: usize,
    /// The id `[[note#^` completion links before the block has one —
    /// see `block_hash_id`.
    pub hash_id: String,
}

/// Every block `block_anchor` can name, in order.
pub(crate) fn block_candidates(text: &str) -> Vec<BlockCandidate> {
    let mut out: Vec<BlockCandidate> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let (lines, kinds) = block_kinds(text);
    for &(start, line) in &lines {
        let first_line = line.trim();
        if first_line.is_empty() {
            continue;
        }
        let Some((id, insert)) = block_anchor_in(&lines, &kinds, start, "") else {
            continue;
        };
        // Lines of one block share its insertion point (or its id).
        let key = match &insert {
            Some((offset, _)) => format!("@{offset}"),
            None => format!("^{id}"),
        };
        if seen.insert(key) {
            // Blocks opening with the same line (two ```rust fences) are
            // told apart by their order among those blocks.
            let nth = out.iter().filter(|b| b.first_line == first_line).count();
            out.push(BlockCandidate {
                id: insert.is_none().then_some(id),
                first_line: first_line.to_string(),
                at: start,
                hash_id: block_hash_id(first_line, nth),
            });
        }
    }
    out
}

/// A stable six-character id for a block, from its first line and
/// which of the blocks opening with that line it is — what `[[note#^`
/// completion links before the target has the id, so a later save can
/// find the block again and add it (FNV-1a, base 36).
fn block_hash_id(first_line: &str, nth: usize) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    let key = match nth {
        0 => first_line.trim().to_string(),
        n => format!("{}\u{0}{n}", first_line.trim()),
    };
    for byte in key.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..6)
        .map(|_| {
            let c = CHARS[(hash % 36) as usize] as char;
            hash /= 36;
            c
        })
        .collect()
}

/// `(note, id)` for every `[[note#^id]]` / `![[note#^id]]` in `text`,
/// deduped — real links only: code spans, fenced code and `%%`
/// comments don't count. `note` is empty for `[[#^id]]`.
pub(crate) fn block_link_targets(text: &str) -> Vec<(String, String)> {
    use markdown::mdast::Node;
    fn walk(node: &Node, out: &mut Vec<(String, String)>) {
        if let Node::Text(text) = node {
            let mut rest = text.value.as_str();
            while let Some((_, tail)) = rest.split_once("[[") {
                let Some((inner, tail)) = tail.split_once("]]") else {
                    break;
                };
                let inner = inner.split('|').next().unwrap_or_default();
                if let Some((note, id)) = inner.split_once("#^") {
                    let link = (note.trim().to_string(), id.trim().to_string());
                    if !link.1.is_empty() && !out.contains(&link) {
                        out.push(link);
                    }
                }
                rest = tail;
            }
        }
        for child in node.children().into_iter().flatten() {
            walk(child, out);
        }
    }
    // `%%comments%%` are blanked so their links are skipped too.
    let mut visible = String::with_capacity(text.len());
    for (ix, part) in text.split("%%").enumerate() {
        if ix > 0 {
            visible.push_str("  ");
        }
        if ix % 2 == 0 {
            visible.push_str(part);
        } else {
            visible.extend(part.chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        }
    }
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.frontmatter = true;
    let mut out = Vec::new();
    if let Ok(root) = crate::markdown_tree::to_mdast(&visible, &options) {
        walk(&root, &mut out);
    }
    out
}

/// The edit that gives `text` the block id `id` — `None` when some
/// block already carries it or no block hashes to it.
pub(crate) fn linked_block_id_edit(text: &str, id: &str) -> Option<(usize, String)> {
    if text.lines().any(|l| trailing_block_id(l) == Some(id)) {
        return None;
    }
    let block = block_candidates(text)
        .into_iter()
        .find(|b| b.id.is_none() && b.hash_id == id)?;
    block_anchor(text, block.at, id)?.1
}

/// Byte ranges between the pipes of a table-row line — `| a | b |`
/// yields the ` a ` and ` b ` segments. `\|` doesn't split; rows
/// without leading/trailing pipes still yield their edge segments.
/// The mark of a quote or a list item before the row is no segment.
fn pipe_segments(line: &str) -> Vec<std::ops::Range<usize>> {
    let start = crate::table_edit::prefix(line).len();
    let bytes = line.as_bytes();
    let mut pipes = vec![];
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            pipes.push(i);
        }
    }
    let mut segs = vec![];
    if pipes.is_empty() {
        return segs;
    }
    let first = pipes[0];
    if !line[start..first].trim().is_empty() {
        segs.push(start..first);
    }
    for w in pipes.windows(2) {
        segs.push(w[0] + 1..w[1]);
    }
    let last = *pipes.last().unwrap_or(&0);
    if !line[last + 1..].trim().is_empty() {
        segs.push(last + 1..line.len());
    }
    segs
}

/// `(byte_start, byte_end, replacement)` realigning the pipe table
/// covering `caret`, or None when the caret isn't on a table row.
/// Cells pad to their column's widest content; `:` alignment
/// markers on the separator row are preserved.
fn format_table_md(src: &str, caret: usize) -> Option<(usize, usize, String)> {
    let lines: Vec<&str> = src.split_inclusive('\n').collect();
    let mut offs = Vec::with_capacity(lines.len());
    let mut at = 0usize;
    for l in &lines {
        offs.push(at);
        at += l.len();
    }
    let is_row = |l: &str| {
        let t = l.trim_end_matches('\n').trim_start();
        t.starts_with('|') && t.matches('|').count() >= 2
    };
    let is_sep = |l: &str| {
        let t = l.trim_end_matches('\n');
        is_row(t)
            && t.chars()
                .filter(|&c| c != '|' && c != ' ')
                .all(|c| c == '-' || c == ':')
    };
    let ln = (0..lines.len())
        .find(|i| caret >= offs[*i] && caret < offs[*i] + lines[*i].len())
        .unwrap_or_else(|| lines.len().saturating_sub(1));
    if lines.is_empty() || !is_row(lines[ln]) {
        return None;
    }
    let mut s = ln;
    while s > 0 && is_row(lines[s - 1]) {
        s -= 1;
    }
    let mut e = ln;
    while e + 1 < lines.len() && is_row(lines[e + 1]) {
        e += 1;
    }
    if e - s + 1 < 2 || !is_sep(lines[s + 1]) {
        return None;
    }
    fn text_line(l: &str) -> &str {
        l.trim_end_matches('\n')
    }
    let cells_of = |l: &str| {
        pipe_segments(text_line(l))
            .into_iter()
            .map(|r| text_line(l)[r].trim().to_string())
            .collect::<Vec<String>>()
    };
    let cols = (s..=e)
        .filter(|i| !is_sep(lines[*i]))
        .map(|i| cells_of(lines[i]).len())
        .max()?;
    if cols == 0 {
        return None;
    }
    let mut w = vec![0usize; cols];
    for l in &lines[s..=e] {
        if is_sep(l) {
            continue;
        }
        for (i2, c) in cells_of(l).iter().enumerate() {
            w[i2] = w[i2].max(c.chars().count());
        }
    }
    let mut out = String::new();
    for l in &lines[s..=e] {
        if is_sep(l) {
            let marks = cells_of(l);
            out.push('|');
            for (i2, width) in w.iter().enumerate() {
                let m = marks.get(i2).map(|s| s.as_str()).unwrap_or("---");
                let l = m.starts_with(':');
                let r = m.ends_with(':');
                let dashes = (*width).max(3).saturating_sub(l as usize + r as usize);
                out.push(' ');
                if l {
                    out.push(':');
                }
                out.push_str(&"-".repeat(dashes));
                if r {
                    out.push(':');
                }
                out.push_str(" |");
            }
        } else {
            let cs = cells_of(l);
            out.push('|');
            for (i2, width) in w.iter().enumerate() {
                let c = cs.get(i2).map(|s| s.as_str()).unwrap_or_default();
                out.push(' ');
                out.push_str(c);
                out.push_str(&" ".repeat(width.saturating_sub(c.chars().count())));
                out.push_str(" |");
            }
        }
        out.push('\n');
    }
    if !lines[e].ends_with('\n') {
        out.pop();
    }
    Some((offs[s], offs[e] + lines[e].len(), out))
}

pub(crate) fn guarded_write(path: &Path, baseline: &[u8], content: &[u8]) -> io::Result<()> {
    crate::note_composer::guarded_write(path, Some(baseline), content)
        .map_err(|err| io::Error::other(err.message(false)))
}

fn same_existing_path(source: &Path, target: &Path) -> bool {
    source == target
        || source
            .canonicalize()
            .ok()
            .zip(target.canonicalize().ok())
            .is_some_and(|(source, target)| source == target)
}

/// `path` with the ending `own`, unless it was typed with one. What follows
/// the full stop in "Meeting 12.03" or "Plan 2.1 for May" is not an ending.
fn with_ending(path: &Path, own: Option<&OsStr>) -> PathBuf {
    let typed = path.extension();
    let is_ending = |ending: &str| {
        ending.starts_with(|first: char| first.is_ascii_alphabetic())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
    };
    let mut path = path.to_path_buf().into_os_string();
    if let Some(own) = own
        .filter(|own| typed != Some(own) && !typed.and_then(OsStr::to_str).is_some_and(is_ending))
    {
        path.push(".");
        path.push(own);
    }
    path.into()
}

fn save_new_note(path: PathBuf, bytes: &[u8]) -> io::Result<PathBuf> {
    let path = with_ending(&path, Some("md".as_ref()));
    if !path.is_absolute() || !crate::cli::is_markdown(&path) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Resolve only the parent. The last component must be created exclusively.
    let path = canonical_parent_and_name(&path)?;
    crate::cli::write_new_file(&path, bytes)?;
    Ok(path)
}

fn canonical_save_path(path: &Path) -> io::Result<PathBuf> {
    if path.exists() {
        return path.canonicalize();
    }
    canonical_parent_and_name(path)
}

fn canonical_parent_and_name(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Save destination has no file name",
        )
    })?;
    Ok(parent.canonicalize()?.join(file_name))
}

/// Summary of line-level differences between disk bytes and local buffer edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictDiffSummary {
    pub added: usize,
    pub removed: usize,
    pub patch: String,
}

/// Compute a unified diff + line change counts comparing `disk` (base) against `local` (edits).
pub fn build_conflict_diff(label: &str, disk: &str, local: &str) -> ConflictDiffSummary {
    let patch = crate::agent::simple_diff(label, disk, local);
    let mut added = 0usize;
    let mut removed = 0usize;
    for line in patch.lines().skip(3) {
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    ConflictDiffSummary {
        added,
        removed,
        patch,
    }
}

/// Where a place in `text` is after each of `ranges` became `new`.
fn moved_place(text: &str, ranges: &[Range<usize>], new: &str, at: usize) -> usize {
    ranges.iter().rev().fold(at, |at, range| {
        if at <= range.start {
            at
        } else if at >= range.end {
            at - range.len() + new.len()
        } else {
            range.start + place_in_line(&text[range.clone()], new, at - range.start)
        }
    })
}

/// Whether the caret is on an empty last line, or in an empty note.
fn on_empty_last_line(text: &str, selection: &Range<usize>) -> bool {
    *selection == (text.len()..text.len()) && (text.is_empty() || text.ends_with(['\n', '\r']))
}

/// Where the caret and the selection in `old` are in `new`, a version of the
/// note that was not written at the caret. They stay with their text. A caret
/// on the empty last line stays last, below what was added.
fn moved_selection(old: &str, new: &str, selection: &Range<usize>) -> Range<usize> {
    if on_empty_last_line(old, selection) {
        return new.len()..new.len();
    }
    // A line is the same line with another kind of break.
    let (before, after) = (LineEnds::ANY.read(old), LineEnds::ANY.read(new));
    let selected = LineEnds::ANY.range_read(old, selection);
    let place = |at| {
        let place = same_place(&before, &after, at);
        // Behind a word it goes behind what the word has become.
        let behind_word =
            before[..at].ends_with(char::is_alphanumeric) && end_of_word(&before, at) == at;
        match behind_word {
            true => end_of_word(&after, place),
            false => place,
        }
    };
    let start = place(selected.start);
    let end = match selected.is_empty() {
        true => start,
        false => place(selected.end),
    };
    // From the text it does not go up into the properties, or in front of the
    // first ones the note gets.
    let below = crate::properties::below_frontmatter;
    let in_text = below(&before, &selected) == selected;
    let Range { start, end } = match in_text {
        true => below(&after, &(start..end)),
        false => start..end,
    };
    // The next key replaces what is selected, so it must be the same.
    let same = start <= end && after[start..end] == before[selected];
    let [start, end] = [start, end].map(|at| place_with_any(new, at));
    start..if same { end } else { start }
}

/// The end of the word that `at` is inside, or `at`.
fn end_of_word(text: &str, at: usize) -> usize {
    let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
    text[line..]
        .split_word_bound_indices()
        .map(|(from, _)| line + from)
        .find(|from| *from >= at)
        .unwrap_or(text.len())
}

/// Where a place in `old` is in `new`, another version of the note.
/// It stays in its line. If that line is not there any more, or can't be told
/// from others like it, the place goes with the text above it.
fn same_place(old: &str, new: &str, at: usize) -> usize {
    let (place, certain) = found_place(old, new, at);
    if certain {
        return place;
    }
    let line_start = |at: usize| old[..at].rfind('\n').map_or(0, |end| end + 1);
    let line_at = |start: usize| old[start..].split('\n').next().unwrap_or_default();
    let start = line_start(at);
    // The line changed before this place, and goes on as it did.
    let ends = shared_length(old.bytes().rev(), new.bytes().rev());
    if ends >= old.len() - at {
        let kept = line_at(old.ceil_char_boundary(old.len() - ends).max(start));
        if kept.chars().filter(|c| c.is_alphanumeric()).count() > 2 {
            return new.len() - (old.len() - at);
        }
    }

    // How often each line stands in both, and where in the new one.
    let mut lines = std::collections::HashMap::<&str, [usize; 3]>::new();
    for line in old.split('\n') {
        lines.entry(line).or_default()[0] += 1;
    }
    let mut next = 0;
    for line in new.split('\n') {
        let known = lines.entry(line).or_default();
        known[1] += 1;
        known[2] = next;
        next += line.len() + 1;
    }
    let head = shared_length(old.bytes(), new.bytes());
    let mut above = start;
    let anchor = (1..=20).find_map(|count| {
        above = line_start(above.checked_sub(1)?);
        let line = line_at(above);
        if line.trim().is_empty() {
            return None;
        }
        match lines.get(line) {
            Some([1, 1, place]) => Some((*place, count)),
            _ => (above + line.len() < head).then_some((above, count)),
        }
    });
    let breaks = |text: &str| text.matches('\n').count();
    let (mut beside, count) = match anchor {
        Some(anchor) => anchor,
        // Every line around it changed, as links to a folder with a new name
        // do. With as many lines as before it is the same one.
        None if breaks(old) == breaks(new) => (0, breaks(&old[..start])),
        None => return place,
    };
    for _ in 0..count {
        match new[beside..].find('\n') {
            Some(end) => beside += end + 1,
            None => return place,
        }
    }
    let length = new[beside..].find('\n').unwrap_or(new.len() - beside);
    beside + place_in_line(line_at(start), &new[beside..beside + length], at - start)
}

/// Where a place in a line is after some of its words changed.
fn place_in_line(old: &str, new: &str, at: usize) -> usize {
    let head = old.floor_char_boundary(shared_length(old.bytes(), new.bytes()));
    let tail = shared_length(old[head..].bytes().rev(), new[head..].bytes().rev());
    let tail = old.len() - old.ceil_char_boundary(old.len() - tail);
    if at <= head {
        return at;
    }
    if at >= old.len() - tail {
        return new.len() - (old.len() - at);
    }
    let was: Vec<_> = old[head..old.len() - tail].split_word_bounds().collect();
    let is: Vec<_> = new[head..new.len() - tail].split_word_bounds().collect();
    if was.len() * is.len() > 1_000_000 {
        return new.floor_char_boundary(at.min(new.len() - tail));
    }
    // `common[i][j]`: how many words are the same from `was[i]` and `is[j]` on.
    let mut common = vec![vec![0u32; is.len() + 1]; was.len() + 1];
    for i in (0..was.len()).rev() {
        for j in (0..is.len()).rev() {
            common[i][j] = if was[i] == is[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    // Ends of the last word that is in both.
    let (mut old_end, mut new_end) = (head, head);
    let (mut old_at, mut new_at) = (head, head);
    let (mut i, mut j) = (0, 0);
    while common[i][j] > 0 {
        if was[i] == is[j] {
            if at < old_at {
                break;
            }
            old_at += was[i].len();
            new_at += is[j].len();
            if at <= old_at {
                return new_at - (old_at - at);
            }
            (old_end, new_end) = (old_at, new_at);
            (i, j) = (i + 1, j + 1);
        } else if common[i + 1][j] >= common[i][j + 1] {
            old_at += was[i].len();
            i += 1;
        } else {
            new_at += is[j].len();
            j += 1;
        }
    }
    // In what changed after it, so not past that either.
    let limit = if common[i][j] > 0 {
        new_at
    } else {
        new.len() - tail
    };
    new.floor_char_boundary((new_end + (at - old_end)).min(limit))
}

/// How many bytes two texts have in common before the first that differs.
fn shared_length(a: impl Iterator<Item = u8>, b: impl Iterator<Item = u8>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

/// As [`same_place`], and whether it is that place for certain.
fn found_place(old: &str, new: &str, at: usize) -> (usize, bool) {
    let begins_line = |text: &str| text.is_empty() || text.ends_with('\n');
    let head = old.floor_char_boundary(shared_length(old.bytes(), new.bytes()));
    let (old_rest, new_rest) = (&old[head..], &new[head..]);
    let tail = shared_length(old_rest.bytes().rev(), new_rest.bytes().rev());
    let tail_start = old.ceil_char_boundary(old.len() - tail);
    let from_end = |at: usize| new.len() - (old.len() - at);
    let start = old[..at].rfind('\n').map_or(0, |end| end + 1);

    // Whole lines first: a line can begin or end as its new neighbour does.
    let whole_head = old[..head].rfind('\n').map_or(0, |end| end + 1);
    if at < whole_head {
        // An entry like the first one, added above it, shares its start with
        // it and leaves it at the end.
        let ends = shared_length(old.bytes().rev(), new.bytes().rev());
        let either = old.len() != new.len()
            && start >= old.len() - ends
            && begins_line(&new[..from_end(start)])
            && !new.starts_with(old)
            && {
                // Among rows that all read the same it can be any of them.
                let there = from_end(start);
                let line = new[start..].split('\n').next();
                let mut between = new[start.min(there)..start.max(there)].lines();
                between.any(|other| Some(other) != line)
            };
        return (at, !either);
    }
    let whole_tail = if begins_line(&old[..tail_start]) && begins_line(&new[..from_end(tail_start)])
    {
        tail_start
    } else {
        let line = old[tail_start..].find('\n');
        line.map_or(old.len(), |end| tail_start + end + 1)
    };
    if at >= whole_tail && whole_tail < old.len() {
        return (from_end(at), true);
    }

    let line = old[start..].split('\n').next().unwrap_or_default();
    let (before, now) = like_lines(old, new, line);
    // Equal lines are told apart by the text around them, and then by order.
    let in_order = before
        .iter()
        .find(|(place, _)| *place == start)
        .and_then(|(_, beside)| {
            let alike = |places: &[(usize, _)]| -> Vec<usize> {
                let alike = places.iter().filter(|(_, other)| other == beside);
                alike.map(|(place, _)| *place).collect()
            };
            let (before, now) = (alike(&before), alike(&now));
            let order = before.iter().position(|&place| place == start)?;
            (before.len() == now.len()).then(|| now[order])
        });
    // Order alone is not enough where rows traded places.
    fn next_to(text: &str, place: usize) -> [Option<&str>; 2] {
        let full = |line: &&str| !line.trim().is_empty();
        [
            text[..place].lines().rev().find(full),
            text[place..].lines().skip(1).find(full),
        ]
    }
    let in_order = in_order.filter(|&place| {
        let (was, is) = (next_to(old, start), next_to(new, place));
        now.len() == 1 || was[0] == is[0] || was[1] == is[1]
    });
    if let Some(place) = in_order {
        return (place + (at - start), true);
    }
    let nearest = now
        .iter()
        .map(|(place, _)| *place)
        .min_by_key(|place| place.abs_diff(start));
    let place = if at <= head {
        at
    } else if at >= tail_start {
        from_end(at)
    } else if let Some(place) = nearest {
        place + (at - start)
    } else {
        new.floor_char_boundary(at.min(new.len() - tail))
    };
    (place, false)
}

/// Where a line stands, and the nearest lines above and below it that both
/// texts have once.
type LinePlace<'a> = (usize, [Option<&'a str>; 2]);

/// Every line in both texts that reads as `line`. None for an empty line.
fn like_lines<'a>(
    old: &'a str,
    new: &'a str,
    line: &str,
) -> (Vec<LinePlace<'a>>, Vec<LinePlace<'a>>) {
    if line.trim().is_empty() {
        return Default::default();
    }
    let mut times = std::collections::HashMap::<&str, [usize; 2]>::new();
    for (ix, text) in [old, new].into_iter().enumerate() {
        for line in text.split('\n') {
            times.entry(line).or_default()[ix] += 1;
        }
    }
    let once = |line: &str| !line.trim().is_empty() && times.get(line) == Some(&[1, 1]);
    let alone = once(line);
    let places = |text: &'a str| {
        let mut found: Vec<LinePlace<'a>> = Vec::new();
        let (mut next, mut above, mut open) = (0, None, 0);
        for candidate in text.split('\n') {
            let start = next;
            next += candidate.len() + 1;
            if candidate == line {
                found.push((start, [above, None]));
            } else if !alone && once(candidate) {
                above = Some(candidate);
                for (_, beside) in &mut found[open..] {
                    beside[1] = above;
                }
                open = found.len();
            }
        }
        found
    };
    (places(old), places(new))
}

/// The number of the line in `new` that is line `line` of `old`, counted
/// from 1. `None` when that line is not the same any more, or when it can't
/// be told from others like it.
pub(crate) fn same_line(old: &str, new: &str, line: usize) -> Option<usize> {
    let text = old.split('\n').nth(line.checked_sub(1)?)?;
    let end = old
        .split('\n')
        .take(line)
        .map(|line| line.len() + 1)
        .sum::<usize>()
        - 1;
    let (at, certain) = found_place(old, new, end);
    let number = new[..at].matches('\n').count() + 1;
    (certain && new.split('\n').nth(number - 1) == Some(text)).then_some(number)
}

fn markdown_heading_level(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_none_or(|&b| b == b' ' || b == b'\t')
    {
        Some(hashes)
    } else {
        None
    }
}

fn section_starts(text: &str) -> Vec<(usize, usize)> {
    // Ignore frontmatter and fenced code blocks when locating headings.
    let fm_end_line = crate::properties::frontmatter_span(text)
        .map(|span| text[..span.end].bytes().filter(|&b| b == b'\n').count())
        .unwrap_or(0);
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut in_fence = false;
    for (idx, line) in text.lines().enumerate() {
        if idx < fm_end_line {
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            if let Some(level) = markdown_heading_level(line) {
                headings.push((idx, level));
            }
        }
    }

    headings
}

// A shallower heading ends this sibling group. Skip descendants, which
// travel with their parent when the two sections swap.
fn section_sibling(headings: &[(usize, usize)], pos: usize, down: bool) -> Option<usize> {
    let level = headings[pos].1;
    let adjacent = if down {
        (pos + 1..headings.len()).find(|&i| headings[i].1 <= level)
    } else {
        (0..pos).rev().find(|&i| headings[i].1 <= level)
    }?;
    (headings[adjacent].1 == level).then_some(adjacent)
}

/// Match the outline's 1-based source lines to the sections we can actually
/// reorder. The navigation index also includes e.g. headings inside quotes.
pub(crate) fn outline_moves(text: &str, outline: &[(usize, usize, String)]) -> Vec<[bool; 2]> {
    let starts = section_starts(text);
    outline
        .iter()
        .map(|&(line, _, _)| {
            let Ok(pos) = starts.binary_search_by_key(&line, |&(idx, _)| idx + 1) else {
                return [false; 2];
            };
            [false, true].map(|down| section_sibling(&starts, pos, down).is_some())
        })
        .collect()
}

/// Reorder a Markdown heading section (heading + all body & child subheadings
/// until the next heading of equal or shallower level) past its adjacent
/// sibling heading section at the same level within the same parent scope.
///
/// `heading_line` is 1-based. Returns `(updated_text, new_1based_heading_line)`.
pub fn move_heading_section(
    text: &str,
    heading_line: usize,
    down: bool,
) -> Option<(String, usize)> {
    if heading_line == 0 {
        return None;
    }
    let trailing_newline = text.ends_with('\n');
    let lines: Vec<&str> = text.lines().collect();
    let target_idx = heading_line.checked_sub(1)?;
    if target_idx >= lines.len() {
        return None;
    }

    let headings = section_starts(text);
    let pos = headings.iter().position(|(idx, _)| *idx == target_idx)?;
    let sibling = section_sibling(&headings, pos, down)?;
    let first_start = headings[pos.min(sibling)].0;
    let second = pos.max(sibling);
    let (second_start, level) = headings[second];
    let second_end = headings[second + 1..]
        .iter()
        .find(|(_, depth)| *depth <= level)
        .map_or(lines.len(), |(idx, _)| *idx);
    let moved_start_after = if down {
        first_start + (second_end - second_start)
    } else {
        first_start
    };

    let mut reordered: Vec<&str> = Vec::with_capacity(lines.len());
    reordered.extend_from_slice(&lines[..first_start]);
    reordered.extend_from_slice(&lines[second_start..second_end]);
    reordered.extend_from_slice(&lines[first_start..second_start]);
    reordered.extend_from_slice(&lines[second_end..]);

    let mut out = reordered.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    Some((out, moved_start_after + 1))
}

#[cfg(test)]
mod tests {
    #[test]
    fn unrelated_note_alias_changes_refresh_outgoing_without_preview() {
        use super::vault_change_effects;
        let source = std::path::Path::new("/vault/source.md");
        let changed = vec![PathBuf::from("/vault/alias-owner.md")];
        // No resolved outgoing targets yet: the changed note can gain
        // an alias that resolves an existing [[Alias]] in the source.
        assert_eq!(
            vault_change_effects(source, &[], Some(&changed)),
            (false, true, true)
        );
        assert_eq!(
            vault_change_effects(source, &[], Some(&[])),
            (false, false, false)
        );
        assert_eq!(vault_change_effects(source, &[], None), (true, true, true));
    }

    #[test]
    fn vim_named_keys_take_precedence_over_control_characters() {
        use super::{normalize_vim_key, Keystroke, VimKey};
        for (name, character, expected) in [
            ("enter", "\r", VimKey::Enter),
            ("enter", "\n", VimKey::Enter),
            ("escape", "\u{1b}", VimKey::Escape),
            ("backspace", "\u{7f}", VimKey::Backspace),
            ("delete", "\u{f728}", VimKey::Delete),
        ] {
            let mut keystroke = Keystroke::parse(name).unwrap();
            keystroke.key_char = Some(character.into());
            assert_eq!(normalize_vim_key(&keystroke), Some(expected));
        }
        for (name, character) in [("shift-a", "A"), ("space", " "), ("a", "å")] {
            let mut keystroke = Keystroke::parse(name).unwrap();
            keystroke.key_char = Some(character.into());
            assert_eq!(
                normalize_vim_key(&keystroke),
                Some(VimKey::Text(character.into()))
            );
        }
    }

    use super::{
        block_anchor, block_candidates, block_link_targets, composer_history_boundary_matches,
        composer_history_buffer_conflicts, file_stamp, format_table_md, guarded_write,
        highlight_color_edit, is_embed_source_path, is_note_like_path, linked_block_id_edit,
        literal_lines, new_block_id, same_line, same_place, ComposerHistoryDirection, Literal,
    };
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn test_path() -> PathBuf {
        static NEXT_PATH: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "rista-save-test-{}-{}",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn vault_move_source_follows_escaped_and_relative_markdown_targets() {
        let root = test_path();
        let note = root.join("Folder/map.md");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        std::fs::create_dir(root.join("Journal")).unwrap();
        std::fs::write(root.join("Journal/Skagen lighthouse.md"), "").unwrap();
        for path in [
            "Journal/Skagen%20lighthouse.md?x=1#North%20sea",
            "../Journal/Skagen%20lighthouse.md#North%20sea",
        ] {
            assert_eq!(
                super::markdown_note_target(Some(&root), &note, path),
                "Journal/Skagen lighthouse.md#North sea"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn first_save_preserves_bytes_and_allows_retry_without_replacing_a_file() {
        let dir = test_path();
        std::fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let existing = dir.join("Existing.md");
        let original = b"---\nstatus: done\n---\n\n# Keep\n";
        std::fs::write(&existing, original).unwrap();
        let draft = "---\ntitle: Æøå\n---\n\n[[Existing]]".as_bytes();
        let save = |name: &str| super::save_new_note(dir.join(name), draft);
        assert_eq!(
            save("Existing").unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert!(save("Existing.md/Child.md").is_err());
        assert!(save("Missing/Note.md").is_err());
        assert!(save("Not a note.base").is_err());
        assert!(super::save_new_note("relative.md".into(), draft).is_err());
        assert_eq!(std::fs::read(&existing).unwrap(), original);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let path = save("Draft").unwrap();
        assert_eq!(path, dir.join("Draft.md"));
        let reopened = super::Document::load_initial(&path).unwrap();
        assert_eq!(reopened.content.as_bytes(), draft);
        assert_eq!(reopened.disk_bytes.as_deref(), Some(draft));
        assert_eq!(save("Other.MARKDOWN").unwrap(), dir.join("Other.MARKDOWN"));
        assert_eq!(save("Plan 2.1").unwrap(), dir.join("Plan 2.1.md"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_name_typed_without_an_ending_gets_the_one_of_its_note() {
        use std::path::Path;
        let named = |typed: &str, note: &str| {
            let path = super::with_ending(Path::new(typed), Path::new(note).extension());
            path.to_str().unwrap().to_owned()
        };
        assert_eq!(named("Copy", "Note.md"), "Copy.md");
        assert_eq!(named("Copy", "Note.markdown"), "Copy.markdown");
        assert_eq!(named("Copy", "Board.canvas"), "Copy.canvas");
        for typed in ["Meeting 12.03", "Mr. Berg", "Plan 2.1 for May", ".hidden"] {
            assert_eq!(named(typed, "Note.md"), format!("{typed}.md"));
        }
        // An ending that was typed is meant, and a file can have none.
        assert_eq!(named("Copy.txt", "Note.md"), "Copy.txt");
        assert_eq!(named("Log.2", "Log.2"), "Log.2");
        assert_eq!(named("Copy", "README"), "Copy");
    }

    #[cfg(unix)]
    #[test]
    fn first_save_never_follows_an_existing_or_dangling_file_symlink() {
        let dir = test_path();
        std::fs::create_dir(&dir).unwrap();
        let link = dir.join("Draft.md");
        let target = dir.join("Original.md");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(super::save_new_note(link.clone(), b"draft").is_err());
        assert!(!target.exists());
        std::fs::write(&target, b"original").unwrap();
        assert!(super::save_new_note(link.clone(), b"draft").is_err());
        assert!(link.is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_place_follows_its_text_into_another_version() {
        let old = "Ås\n\nFirst.\n\nSecond.\n\nThird.\n";
        let place = |new: &str, text: &str| {
            let at = old.find(text).unwrap() + 2;
            let moved = same_place(old, new, at);
            new[moved..].to_owned()
        };
        assert_eq!(place(old, "Second"), "cond.\n\nThird.\n");
        // Text before it, after it, and on both sides.
        assert_eq!(place(&format!("New.\n{old}"), "Third"), "ird.\n");
        assert_eq!(place(&format!("{old}New.\n"), "Third"), "ird.\nNew.\n");
        assert_eq!(
            place("Øs\n\nLonger first.\n\nSecond.\n\nLast.\n", "Second"),
            "cond.\n\nLast.\n"
        );
        // Its own line is gone: near it, and never inside a letter.
        for new in [
            "",
            "Æ",
            "Ås\n\nÆØÅæøåÆØÅæøå\n\nThird.\n",
            "ÅÅÅÅÅÅÅÅÅÅÅÅÅÅÅÅÅÅÅ",
        ] {
            for (at, _) in old.char_indices().chain([(old.len(), ' ')]) {
                assert!(new.is_char_boundary(same_place(old, new, at)), "{new} {at}");
            }
        }
        assert_eq!(same_place(old, "Ås\n", old.len()), "Ås\n".len());
        assert_eq!(same_place("", "New.", 0), 0);
    }

    #[test]
    fn a_place_in_a_line_that_changed_stays_with_its_words() {
        let moved = |old: &str, from: &str, to: &str| {
            let at = old.find('|').unwrap();
            let old = old.replace('|', "");
            let mut now = old.replace(from, to);
            now.insert(super::moved_selection(&old, &now, &(at..at)).start, '|');
            now
        };
        // A new name in one line, once or more, and in every line.
        let line = "Text.\n\n- [[Old]] and [[Old]], then [[Old]] too.\n\n[[Old]]\n";
        let every = "[[Old/A]] one\n[[Old/B]] [[Old/B]] two\n[[Old/C]] three\n";
        for note in [line, every, "[[Old]] x [[Old]]"] {
            for (from, to) in [
                ("Old", "New name"),
                ("Old", "Older"),
                ("Old", "N"),
                ("[[", "![["),
            ] {
                for (at, _) in note.char_indices().chain([(note.len(), ' ')]) {
                    // In the name itself there is no telling.
                    if note
                        .match_indices(from)
                        .any(|(name, _)| name < at && at < name + from.len())
                        || note[at..].starts_with(from)
                    {
                        continue;
                    }
                    let marked = format!("{}|{}", &note[..at], &note[at..]);
                    assert_eq!(moved(&marked, from, to), marked.replace(from, to));
                }
            }
        }
        // A word that got longer, also with a new line below it.
        for (old, now) in [
            ("hi|", "hii|"),
            ("Say hi| and hi", "Say hii| and hii"),
            ("hi hi| hi hi", "hii hii| hii hii"),
            ("hi|\n", "hii|\nNew.\n"),
            ("hi|\n\nLast hi.", "hii|\n\nNew.\n\nLast hii."),
            ("hi|", "hi| there"),
        ] {
            let at = old.find('|').unwrap();
            let (old, new) = (old.replace('|', ""), now.replace('|', ""));
            let place = super::moved_selection(&old, &new, &(at..at)).start;
            assert_eq!(place, now.find('|').unwrap(), "{now}");
        }
        // The next key does not write over a part of it.
        assert_eq!(super::moved_selection("Say hi", "Say hii", &(4..6)), 4..4);
        assert_eq!(moved("A [[Ol|d]] b", "Old", "Older"), "A [[Ol|der]] b");
        assert_eq!(moved("A [[O|ld]] b\n", "Old", "Å"), "A [[|Å]] b\n");
        // Not up into properties that grew.
        assert_eq!(
            moved(
                "---\na: 1\n---\nOne|",
                "a: 1\n---\nOne",
                "a: 1\nb: 2\nc: 3\n---\nTwo"
            ),
            "---\na: 1\nb: 2\nc: 3\n---\n|Two"
        );
    }

    #[test]
    fn equal_lines_are_not_mixed_up() {
        let table = "| A |\n| --- |\n|  |\n";
        let old = format!("# One\n{table}# Two\n{table}# Three\n{table}End.\n");
        let around = |old: &str| format!("New.\nNew.\nNew.\nNew.\n{old}New.\n");
        for line in 1..=13 {
            assert_eq!(same_line(&old, &around(&old), line), Some(line + 4));
        }
        // The caret stays in its own table too.
        let two = old.find("# Two").unwrap() + "# Two\n| A".len();
        let moved = same_place(&old, &around(&old), two);
        assert_eq!(moved, two + "New.\n".len() * 4);

        // Lines that begin or end as the new ones beside them do.
        let list = "- one\n- two\nLast.\n";
        let longer = "- zero\n- one\n- two\nLast.\nNew.\n";
        for (at, expected) in [(2, 9), (5, 12), (list.len() - 1, longer.len() - 6)] {
            assert_eq!(same_place(list, longer, at), expected);
        }
        // Whatever goes and comes, a line that is still there is found.
        let lines = ["- one.", "- two.", "Three.", "- one, too."];
        let before = lines.join("\n") + "\n";
        for kept in 0..16 {
            for added in 0..32 {
                let mut new = Vec::new();
                for at in 0..5 {
                    if added >> at & 1 == 1 {
                        new.push("- on.");
                    }
                    if at < 4 && kept >> at & 1 == 1 {
                        new.push(lines[at]);
                    }
                }
                let text = new.join("\n") + "\n";
                for (at, line) in lines.iter().enumerate() {
                    let place = new.iter().position(|other| other == line);
                    let found = same_line(&before, &text, at + 1);
                    assert_eq!(found, place.map(|at| at + 1), "{line} in {text:?}");
                }
            }
        }
        // A line that grew where it stands, beside one like it.
        assert_eq!(
            same_place("Notes\n\nNotes\n", "Notes more\n\nNotes\n", 5),
            5
        );

        // A blank row more: nobody can say which one it was.
        let more = around(&old.replacen("# Two\n", "# Two\n|  |\n", 1));
        assert_eq!(same_line(&old, &more, 8), None);
        assert_eq!(same_line(&old, &more, 5), Some(9));

        // As many as before, but one went and another came.
        let old = "Mon\n- Notes:\nTue\n- Notes:\nWed\n";
        let new = "Mon.\nTue\n- Notes:\nWed\n- Notes:\nThu\n";
        assert_eq!(same_line(old, new, 4), Some(3));
        assert_eq!(same_line(old, new, 3), Some(2));
        let day = |day: &str, rows: &[&str]| {
            let rows: String = rows.iter().map(|row| format!("| {row} |\n")).collect();
            format!("## {day}\n### Tasks\n| Task |\n| --- |\n|  |\n{rows}")
        };
        let (tue, wed) = (day("Tue", &["a", "b", "c", "d"]), day("Wed", &["e"]));
        let old = day("Mon", &["f"]) + &tue + &wed;
        let new = tue + &wed + &day("Thu", &["g"]);
        for line in 7..=15 {
            assert_eq!(same_line(&old, &new, line), Some(line - 6), "{line}");
        }

        // The same template again above it: this row, or the new one?
        let entry = |text: &str| format!("## Meeting\n\n| Who |\n| --- |\n|  |\n\n{text}\n");
        let old = format!("# Log\n\n{}", entry("Al called."));
        let new = format!("# Log\n\n{}\n{}", entry("Bo called."), entry("Al called."));
        assert_eq!(same_line(&old, &new, 7), None);
        let below = format!("{old}\n{}", entry("Bo called."));
        assert_eq!(same_line(&old, &below, 7), Some(7));

        // Rows that traded places among weeks with the same tasks.
        let old = "# W1\n| rope |\n|  |\n| sail |\n# W2\n| rope |\n|  |\n| sail |\n";
        let new = "# W1\n| rope |\n| sail |\n|  |\n# W2\n| rope |\n|  |\n| sail |\n";
        assert_ne!(same_line(old, new, 4), Some(4));
        let rows =
            |rows: &[&str]| -> String { rows.iter().map(|row| format!("| {row} |\n")).collect() };
        let two = format!("# W2\n{}", rows(&["rope", "sail", "oar"]));
        let old = format!("# W1\n{}{two}", rows(&["rope", "", "sail", "", "oar"]));
        let new = format!("# W1\n{}{two}", rows(&["rope", "sail", "", "oar", ""]));
        assert_eq!(same_line(&old, &new, 3), None);
        // One more empty row beside the others: any of them will do.
        let old = format!("{}Text.\n", rows(&["rope", "", ""]));
        let new = format!("{}Text.\n", rows(&["rope", "", "", ""]));
        assert_eq!(same_line(&old, &new, 2), Some(2));
    }

    #[test]
    fn a_place_in_a_line_that_is_gone_goes_with_the_text_above() {
        let moved = |old: &str, new: &str| {
            let at = old.find('|').unwrap();
            let mut shown = new.to_owned();
            shown.insert(same_place(&old.replace('|', ""), new, at), '|');
            shown
        };
        // An empty line, with lines added on both sides.
        assert_eq!(
            moved(
                "# Day\n\nIdea one.\n\n|\n\n## Log\n- a\n",
                "# Day\n\nSome idea added.\n\nIdea one.\n\n\n\n## Log\n- a\n- b\n"
            ),
            "# Day\n\nSome idea added.\n\nIdea one.\n\n|\n\n## Log\n- a\n- b\n"
        );
        // A line that changed before the caret, below a new one like it.
        assert_eq!(
            moved(
                "# Log\n\n- [ ] buy rope|\n- [ ] call Al\n",
                "# Log\n\n- [ ] new one\n- [x] buy rope\n- [ ] call Al\n"
            ),
            "# Log\n\n- [ ] new one\n- [x] buy rope|\n- [ ] call Al\n"
        );
        assert_eq!(
            moved(
                "Intro.\n\nAlpha beta |gamma.\n\nEnd.\n",
                "Intro.\n\nNew paragraph.\n\nAlpha two beta gamma.\n\nEnd.\n"
            ),
            "Intro.\n\nNew paragraph.\n\nAlpha two beta |gamma.\n\nEnd.\n"
        );
        // A line that changed itself.
        assert_eq!(
            moved(
                "Intro.\n\nAlpha |beta gamma.\n\nEnd.\n",
                "Another program.\n\nIntro.\n\nAlpha beta delta.\n\nEnd.\n\nMore.\n"
            ),
            "Another program.\n\nIntro.\n\nAlpha |beta delta.\n\nEnd.\n\nMore.\n"
        );
    }

    #[test]
    fn disk_stamp_changes_when_the_file_changes() {
        let path = test_path();
        std::fs::write(&path, "first").unwrap();
        let first = file_stamp(&path).unwrap();
        std::fs::write(&path, "second").unwrap();
        let second = file_stamp(&path).unwrap();
        assert_ne!(first, second, "a rewrite must invalidate the stamp");
        assert_eq!(file_stamp(&path), Some(second), "stats are stable");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(file_stamp(&path), None, "a removed file has no stamp");
    }

    #[test]
    fn vault_change_classification_separates_notes_embeds_and_bases() {
        for note in ["a.md", "b.markdown", "board.canvas"] {
            assert!(is_note_like_path(std::path::Path::new(note)), "{note}");
            assert!(!is_embed_source_path(std::path::Path::new(note)), "{note}");
        }
        for embed in ["img.png", "doc.pdf", "notes.txt"] {
            assert!(is_embed_source_path(std::path::Path::new(embed)), "{embed}");
            assert!(!is_note_like_path(std::path::Path::new(embed)), "{embed}");
        }
        // A `.base` spec belongs to its own view, neither list.
        assert!(!is_note_like_path(std::path::Path::new("db.base")));
        assert!(!is_embed_source_path(std::path::Path::new("db.base")));
    }

    #[test]
    fn composer_history_requires_the_exact_native_editor_boundary() {
        assert!(composer_history_boundary_matches(
            ComposerHistoryDirection::Undo,
            b"after",
            b"before",
            b"after"
        ));
        assert!(!composer_history_boundary_matches(
            ComposerHistoryDirection::Undo,
            b"later typing",
            b"before",
            b"after"
        ));
        assert!(composer_history_boundary_matches(
            ComposerHistoryDirection::Redo,
            b"before",
            b"before",
            b"after"
        ));
        assert!(!composer_history_boundary_matches(
            ComposerHistoryDirection::Redo,
            b"changed",
            b"before",
            b"after"
        ));
    }

    #[test]
    fn composer_history_preflights_created_and_deleted_buffers() {
        assert!(!composer_history_buffer_conflicts(
            Some(b"created"),
            b"created",
            Some(b"created"),
            false,
            false
        ));
        assert!(composer_history_buffer_conflicts(
            Some(b"created"),
            b"edited",
            Some(b"created"),
            true,
            false
        ));
        assert!(composer_history_buffer_conflicts(
            Some(b"created"),
            b"created",
            Some(b"created"),
            false,
            true
        ));
        assert!(composer_history_buffer_conflicts(
            Some(b"created"),
            b"created",
            Some(b"older"),
            false,
            false
        ));
        assert!(composer_history_buffer_conflicts(
            None,
            b"stale view",
            None,
            false,
            false
        ));
    }

    #[test]
    fn other_files_never_load_into_a_writable_text_buffer() {
        let path = test_path().with_extension("txt");
        std::fs::write(&path, b"Read-only text").unwrap();
        let initial = super::Document::load_initial(&path).unwrap();
        assert!(initial.disk_bytes.is_none());
        assert!(initial.content.is_empty());
        assert_eq!(
            initial.file_preview,
            Some(crate::file_preview::Preview::Text("Read-only text".into()))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"Read-only text");
        std::fs::write(&path, [0, 255, 0]).unwrap();
        assert_eq!(
            super::Document::load_initial(&path).unwrap().file_preview,
            Some(crate::file_preview::Preview::Binary)
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn guarded_save_accepts_unchanged_bytes() {
        let path = test_path();
        std::fs::write(&path, b"before").unwrap();

        guarded_write(&path, b"before", b"after").unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"after");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn guarded_save_rejects_same_length_change_without_watcher() {
        let path = test_path();
        std::fs::write(&path, b"before").unwrap();
        std::fs::write(&path, b"change").unwrap();

        assert!(guarded_write(&path, b"before", b"local!").is_err());

        assert_eq!(std::fs::read(&path).unwrap(), b"change");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn canvas_closed_retarget_guard_preserves_external_update() {
        let path = test_path().with_extension("canvas");
        let baseline = br#"{"nodes":[],"edges":[]}"#;
        std::fs::write(&path, baseline).unwrap();
        std::fs::write(&path, br#"{"nodes":[],"edges":[],"external":true}"#).unwrap();

        assert!(guarded_write(
            &path,
            baseline,
            br#"{"nodes":[],"edges":[],"updated":true}"#
        )
        .is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            br#"{"nodes":[],"edges":[],"external":true}"#
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn guarded_save_rejects_deletion() {
        let path = test_path();
        std::fs::write(&path, b"before").unwrap();
        std::fs::remove_file(&path).unwrap();

        assert!(guarded_write(&path, b"before", b"local").is_err());

        assert!(!path.exists());
    }

    #[test]
    fn guarded_save_rejects_read_errors_without_writing() {
        let path = test_path();
        std::fs::create_dir(&path).unwrap();

        assert!(guarded_write(&path, b"before", b"local").is_err());

        assert!(path.is_dir());
        std::fs::remove_dir(path).unwrap();
    }

    #[test]
    fn formats_ragged_table() {
        let src = "# Format test\n\n| Name | Status | Age |\n|---|---|---|\n| alpha |done |5|\n| beta-longer | todo | 42 |\n\nafter\n";
        let caret = src.find("alpha").unwrap();
        let (s, e, out) = format_table_md(src, caret).expect("table at caret");
        assert_eq!(
            &src[s..e],
            "| Name | Status | Age |\n|---|---|---|\n| alpha |done |5|\n| beta-longer | todo | 42 |\n"
        );
        println!("{}", out);
    }

    /// Apply `block_anchor` at the `@` in `src` (removed first).
    fn anchor(src: &str) -> (String, String) {
        let cursor = src.find('@').unwrap();
        let text = src.replacen('@', "", 1);
        let (id, insert) = block_anchor(&text, cursor, "new1").unwrap();
        let mut out = text.clone();
        if let Some((at, ins)) = insert {
            out.insert_str(at, &ins);
        }
        (id, out)
    }

    #[test]
    fn block_id_goes_at_the_end_of_a_paragraph() {
        assert_eq!(
            anchor("one\ntw@o\nthree\n\nnext\n"),
            ("new1".into(), "one\ntwo\nthree ^new1\n\nnext\n".into())
        );
        assert_eq!(anchor("solo@"), ("new1".into(), "solo ^new1".into()));
    }

    #[test]
    fn block_id_goes_on_the_list_item_line() {
        assert_eq!(
            anchor("- a\n- b@\n- c\n"),
            ("new1".into(), "- a\n- b ^new1\n- c\n".into())
        );
        assert_eq!(
            anchor("1. fi@rst\n2. second"),
            ("new1".into(), "1. first ^new1\n2. second".into())
        );
    }

    #[test]
    fn existing_block_ids_are_reused() {
        assert_eq!(
            anchor("para@ here ^abc\n"),
            ("abc".into(), "para here ^abc\n".into())
        );
        assert_eq!(
            anchor("> q@uote\n\n^q1\n"),
            ("q1".into(), "> quote\n\n^q1\n".into())
        );
        assert_eq!(
            anchor("> q@uote\n> on ^q1\n"),
            ("q1".into(), "> quote\n> on ^q1\n".into())
        );
    }

    #[test]
    fn a_formula_gets_its_id_on_its_last_line() {
        for formula in [
            "$$\n- x@ ^2\n\ny\n$$",
            "- $$\n  x@ ^2\n  $$",
            "- $@$\n  x ^2\n  $$",
            "- one\n- $$ x@ ^2\n  y\n  $$",
        ] {
            let after = format!("{} ^new1\n\nText\n", formula.replace('@', ""));
            let (id, text) = anchor(&format!("{formula}\n\nText\n"));
            assert_eq!((id.as_str(), &text), ("new1", &after));
            // The next time it is found.
            assert_eq!(anchor(&text.replacen('x', "x@", 1)), (id, text));
        }
        // One that an earlier version wrote on the first line still counts.
        let old = "- $$ ^old\n  x\n  $$\n";
        assert_eq!(
            anchor(&old.replacen('$', "$@", 1)),
            ("old".into(), old.into())
        );
        // The item before it is another block.
        assert_eq!(
            anchor("- one\n  mo@re\n- $$ x\n  y\n  $$"),
            (
                "new1".into(),
                "- one\n  more ^new1\n- $$ x\n  y\n  $$".into()
            )
        );
    }

    #[test]
    fn code_gets_its_id_after_its_last_line() {
        let after = "\n\nMiddle ^m\n\nLast.\n";
        for code in [
            "- `@``\n  x ^2\n  ```",
            "- ```\n  x@ ^2\n  ```",
            "````md\n```\nx@ ^2\n```\n````",
            "```md\n> `@``\n> x\n```",
        ] {
            let shown = code.replace('@', "");
            let (id, text) = anchor(&format!("{code}{after}"));
            assert_eq!(
                (id.as_str(), &text),
                ("new1", &format!("{shown}\n\n^new1{after}"))
            );
            assert_eq!(anchor(&text.replacen('x', "x@", 1)), (id, text));
            // The text after it is no part of it.
            let text = format!("{shown}{after}");
            assert_eq!(anchor(&text.replace("Mid", "Mid@")), ("m".into(), text));
        }
    }

    /// What the Markdown parser says of each line.
    fn parsed(text: &str) -> Vec<Option<Literal>> {
        use markdown::mdast::Node;
        let mut options = markdown::ParseOptions::gfm();
        options.constructs.frontmatter = true;
        options.constructs.math_flow = true;
        let mut found = vec![None; text.lines().count()];
        let mut nodes = vec![markdown::to_mdast(text, &options).unwrap()];
        while let Some(mut node) = nodes.pop() {
            let at = node.position().unwrap();
            let (first, end) = (at.start.line - 1, at.end.line);
            // What ends where the next line begins has nothing of it.
            let end = end - usize::from(at.end.column == 1);
            let first_line = text[at.start.offset..].lines().next().unwrap_or("");
            match &node {
                Node::Code(_) if first_line.starts_with(['`', '~']) => {
                    found[first..end].fill(Some(Literal::Code(first)));
                }
                Node::Math(_) => {
                    let alone = first_line.trim_end() == "$$";
                    let lines = first + usize::from(alone)..end - 1;
                    found[lines].fill(Some(Literal::Formula(first)));
                }
                _ => {}
            }
            nodes.extend(node.children_mut().map(std::mem::take).unwrap_or_default());
        }
        found
    }

    #[test]
    fn code_and_formulas_are_those_of_the_markdown_parser() {
        let mut notes = Vec::new();
        let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("docs")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "md") {
                    notes.push(std::fs::read_to_string(path).unwrap());
                }
            }
        }
        assert!(notes.len() > 50);
        // What they are in: the start of the first line, and of the others.
        for (first, other) in [
            ("", ""),
            ("---\nabout: |\n  ```\n---\n", ""),
            ("> ", "> "),
            ("> [!note] Title\n>", ">"),
            ("> > ", "> > "),
            ("- ", "  "),
            ("-\t", "\t"),
            ("* text\n\n  ", "  "),
            ("- text\n\t- text\n\n\t  ", "\t  "),
            ("+ - ", "    "),
            ("> 10) ", ">     "),
            ("- > ", "  > "),
        ] {
            for body in [
                "```\nx ^2\n\n```",
                "~~~js\n```\nx ^2\n~~~",
                "````md\n```\nx ^2\n```\n````",
                "```md\n> ```\n> x ^2\n> ```\n- y ^2\n```",
                "```\n$$\nx ^2\n```js\n   ```",
                "```\nx ^2\n     ```\ny ^2\n```",
                "``` a`b\nx ^id",
                "```\nx ^2",
                "~~~\n\nx ^2\n```",
                "$$\nx ^2\n$$",
                "$$\n- x ^2\n\n+ y ^2\n$$",
                "$$ x ^2\ny ^2\n$$",
            ] {
                let body = body.replace('\n', &format!("\n{other}"));
                for after in [
                    "\n\nText ^id\n",
                    "\nText ^id\n",
                    "\n- item ^id\n",
                    "\n> quote ^id\n",
                    "\n\n```\ny ^2\n```\n\nText ^id",
                ] {
                    notes.push(format!("{first}{body}{after}"));
                }
            }
        }
        for note in notes {
            for note in [note.replace('\n', "\r\n"), note] {
                let lines: Vec<&str> = note.split_inclusive('\n').collect();
                let found = literal_lines(&lines);
                for (ix, parsed) in parsed(&note).into_iter().enumerate() {
                    if !lines[ix].trim().is_empty() {
                        assert!(found[ix] == parsed, "line {} of {note:?}", ix + 1);
                    }
                }
            }
        }
    }

    #[test]
    fn structured_blocks_get_a_lone_id_line() {
        assert_eq!(
            anchor("> a@\n> b\nafter\n"),
            ("new1".into(), "> a\n> b\n\n^new1\n\nafter\n".into())
        );
        for quote in ["> ```\n> x@ ^2\n> ```\n> b", "> $$\n> x@ ^2\n> $$\n> b"] {
            let after = format!("{}\n\n^new1", quote.replace('@', ""));
            assert_eq!(anchor(quote), ("new1".into(), after));
        }
        assert_eq!(
            anchor("| a |\n|---|\n| 1@ |\n"),
            ("new1".into(), "| a |\n|---|\n| 1 |\n\n^new1\n".into())
        );
        assert_eq!(
            anchor("```\nco@de\n```"),
            ("new1".into(), "```\ncode\n```\n\n^new1".into())
        );
    }

    #[test]
    fn headings_blanks_and_frontmatter_have_no_block() {
        assert!(block_anchor("# Title\n", 3, "x").is_none());
        assert!(block_anchor("a\n\nb", 2, "x").is_none());
        assert!(block_anchor("---\ntag: x\n---\nbody", 6, "x").is_none());
        assert!(block_anchor("---\ntag: x\n---\nbody", 16, "x").is_some());
    }

    #[test]
    fn new_block_ids_are_short_and_unused() {
        let id = new_block_id("");
        assert_eq!(id.len(), 6);
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(!new_block_id(&format!("x ^{id}")).eq(&id));
    }

    /// Apply `highlight_color_edit` at `@` (a `[`…`]` pair marks a selection).
    fn recolor(src: &str, emoji: &str) -> String {
        let (sel, text) = match (src.find('['), src.find(']')) {
            (Some(a), Some(b)) => (a..b - 1, src.replacen('[', "", 1).replacen(']', "", 1)),
            _ => {
                let at = src.find('@').unwrap();
                (at..at, src.replacen('@', "", 1))
            }
        };
        let (range, new, caret) = highlight_color_edit(&text, sel, emoji);
        let mut out = text.clone();
        out.replace_range(range, &new);
        out.insert(caret.end, '|');
        if caret.start != caret.end {
            out.insert(caret.start, '|');
        }
        out
    }

    #[test]
    fn highlight_colors_wrap_recolor_and_insert() {
        assert_eq!(recolor("a [word] b", "🔴"), "a ==🔴|word|== b");
        assert_eq!(recolor("x ==hi@gh== y", "🔵"), "x ==🔵hi|gh== y");
        assert_eq!(recolor("==🔴r@ed==", "🟢"), "==🟢r|ed==");
        assert_eq!(recolor("==🔴@red==", ""), "==|red==");
        assert_eq!(recolor("==a== b@ ==c==", "🟡"), "==a== b==🟡|== ==c==");
        assert_eq!(recolor("`a==b` ==🔴re@al==", "🟢"), "`a==b` ==🟢re|al==");
    }

    #[test]
    fn block_candidates_list_each_block_once() {
        let text = "# H\n\npara one\npara two\n\n- a\n- b ^bid\n\n> q1\n> q2\n";
        let blocks: Vec<(Option<String>, String)> = block_candidates(text)
            .into_iter()
            .map(|b| (b.id, b.first_line))
            .collect();
        assert_eq!(
            blocks,
            [
                (None, "para one".to_string()),
                (None, "- a".to_string()),
                (Some("bid".to_string()), "- b ^bid".to_string()),
                (None, "> q1".to_string()),
            ]
        );
    }

    #[test]
    fn linked_block_ids_are_added_once_to_the_hashed_block() {
        let text = "intro\n\n- first\n- second\n";
        let id = block_candidates(text)[2].hash_id.clone();
        let (at, ins) = linked_block_id_edit(text, &id).unwrap();
        let mut out = text.to_string();
        out.insert_str(at, &ins);
        assert_eq!(out, format!("intro\n\n- first\n- second ^{id}\n"));
        assert_eq!(linked_block_id_edit(&out, &id), None);
        assert_eq!(linked_block_id_edit(text, "zzzzzz"), None);
    }

    #[test]
    fn same_first_line_blocks_get_distinct_ids() {
        let text = "```rust\na\n```\n\n```rust\nb\n```\n";
        let blocks = block_candidates(text);
        assert_eq!(blocks.len(), 2);
        assert_ne!(blocks[0].hash_id, blocks[1].hash_id);
        let (at, ins) = linked_block_id_edit(text, &blocks[1].hash_id).unwrap();
        assert!(at > text.find("b\n").unwrap());
        assert!(ins.contains(&blocks[1].hash_id));
    }

    #[test]
    fn block_link_targets_skip_code_and_comments() {
        let text = "See [[A#^one]] and [[#^two|alias]].\n\n`[[B#^code]]`\n\n```\n[[C#^fence]]\n```\n\n%% [[D#^comment]] %%\n";
        assert_eq!(
            block_link_targets(text),
            [
                ("A".to_string(), "one".to_string()),
                (String::new(), "two".to_string())
            ]
        );
    }

    #[test]
    fn outline_only_offers_moves_that_have_a_sibling_in_the_same_section() {
        let text =
            "# Trip\n## West\n### Pier\n## East\n## North\n> ## Quote\n\n```\n## Code\n```\n";
        let headings = crate::preview::headings(text);
        let moves = super::outline_moves(text, &headings);
        assert_eq!(
            moves,
            [
                [false, false],
                [false, true],
                [false, false],
                [true, true],
                [true, false],
                [false, false],
            ]
        );
        for ((line, _, _), allowed) in headings.iter().zip(moves) {
            for down in [false, true] {
                assert_eq!(
                    allowed[down as usize],
                    super::move_heading_section(text, *line, down).is_some()
                );
            }
        }
    }

    #[test]
    fn move_heading_section_reorders_siblings_with_nested_children() {
        let doc = "# Doc\n\n## Alpha\nBody A\n\n### Alpha Sub\nSub A\n\n## Beta\nBody B\n";
        let (moved_down, new_line) = super::move_heading_section(doc, 3, true).unwrap();
        assert_eq!(
            moved_down,
            "# Doc\n\n## Beta\nBody B\n## Alpha\nBody A\n\n### Alpha Sub\nSub A\n\n"
        );
        assert_eq!(new_line, 5);

        let (moved_back, back_line) =
            super::move_heading_section(&moved_down, new_line, false).unwrap();
        assert_eq!(moved_back, doc);
        assert_eq!(back_line, 3);
        // First sibling cannot move above its parent heading.
        assert_eq!(super::move_heading_section(doc, 3, false), None);
    }

    #[test]
    fn conflict_diff_summary_counts_added_and_removed_lines() {
        let disk = "# Plan\n\nLine one\nDisk change\n";
        let local = "# Plan\n\nLine one\nLocal edit\nExtra line\n";
        let summary = super::build_conflict_diff("Plan.md", disk, local);
        assert_eq!(summary.removed, 1);
        assert_eq!(summary.added, 2);
        assert!(summary.patch.contains("-Disk change"));
        assert!(summary.patch.contains("+Local edit"));
        assert!(summary.patch.contains("+Extra line"));
    }
}
