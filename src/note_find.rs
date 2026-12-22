//! Find in the current note. The document editor owns the only search session.

use super::*;
use crate::live_editor::LiveView;
use crate::workspace_design::find_count;
use gpui_kit::base::{input::SearchMatcher, text::RangeHighlight};
use gpui_kit::component::input::{InputEvent, RopeExt};

pub(super) struct NoteFind {
    doc: Entity<Document>,
    live: Entity<LiveView>,
    mode: ViewMode,
    focus: FocusHandle,
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    show_replace: bool,
    return_to_preview: bool,
    undo_replacement: bool,
    source_hint: Option<String>,
    _subscriptions: Vec<Subscription>,
}

fn current_match(matcher: &SearchMatcher) -> Option<Range<usize>> {
    matcher.matched_ranges().get(matcher.current()?).cloned()
}

fn can_replace(mode: ViewMode, read_only: bool) -> bool {
    mode != ViewMode::Preview && !read_only
}

// The preview preprocessor rewrites links and other inline syntax. Preserve
// the occurrence in its own line, never search generated or embedded text
// for additional matches.
fn preview_match(raw: &str, rewritten: &str, hit: Range<usize>) -> Option<Range<usize>> {
    let needle = raw.get(hit.clone())?;
    if raw == rewritten {
        return Some(hit);
    }
    let start = if rewritten.ends_with(&raw[hit.start..]) {
        rewritten.len() - (raw.len() - hit.start)
    } else if rewritten.starts_with(&raw[..hit.end]) {
        hit.start
    } else {
        // A rewrite may hide an occurrence (e.g. a %%comment%%) or
        // introduce one in a URL. Its ordinal is then ambiguous.
        if raw.matches(needle).count() != rewritten.matches(needle).count() {
            return None;
        }
        let ordinal = raw[..hit.start].matches(needle).count();
        rewritten.match_indices(needle).nth(ordinal)?.0
    };
    Some(start..start + needle.len())
}

impl Document {
    // A Markdown marker, URL or hidden property can have no corresponding
    // glyph in the rendered view. Show its location and nearby source.
    pub(crate) fn find_source_hint(&self, hit: &Range<usize>, cx: &App) -> String {
        let text = self.editor.read(cx).text();
        let point = text.offset_to_point(hit.start);
        let line = text.slice_line(point.row).to_string();
        let start = line[..point.column]
            .char_indices()
            .rev()
            .nth(16)
            .map_or(0, |(i, _)| i);
        let lead = if start > 0 { "…" } else { "" };
        format!("{} · {lead}{}", point.row + 1, &line[start..])
    }
}

impl NoteFind {
    fn show_preview(&mut self, hit: Option<Range<usize>>, cx: &mut Context<Workspace>) {
        let doc = self.doc.read(cx);
        let preview = doc.preview.clone();
        let Some(hit) = hit else {
            preview.update(cx, |view, cx| view.clear_range_highlights(cx));
            return;
        };
        let text = doc.editor.read(cx).text();
        let point = text.offset_to_point(hit.start);
        let raw = text.slice_line(point.row).to_string();
        let local = point.column..point.column + hit.len();
        let rendered = preview.read(cx).rendered_text();
        let range = doc.preview_line_range(point.row).and_then(|line| {
            let rewritten = rendered.source().get(line.clone())?.trim_end_matches('\n');
            let mapped = preview_match(&raw, rewritten, local)?;
            rendered.range_for_source(line.start + mapped.start..line.start + mapped.end)
        });
        if let Some(range) = range {
            preview.update(cx, |view, cx| {
                let color = cx.theme().warning.opacity(0.45);
                let _ = view.set_range_highlights([RangeHighlight::new(range.clone(), color)], cx);
                let _ = view.reveal_range(range, cx);
            });
        } else {
            preview.update(cx, |view, cx| view.clear_range_highlights(cx));
            self.doc
                .update(cx, |doc, cx| doc.reveal_preview_line(point.row, cx));
            if self.mode == ViewMode::Preview {
                self.source_hint = Some(self.doc.read(cx).find_source_hint(&hit, cx));
            }
        }
    }

    fn reveal(&mut self, cx: &mut Context<Workspace>) {
        let editor = self.doc.read(cx).editor.clone();
        let hit = current_match(&editor.read(cx).search_session().matcher);
        self.source_hint = None;
        if matches!(self.mode, ViewMode::Source | ViewMode::Split) {
            if let Some(range) = hit.clone() {
                editor.update(cx, |editor, cx| {
                    let position = editor.text().offset_to_position(range.start);
                    editor.unfold_at(position, cx);
                    // The search session already paints the active match.
                    // A non-empty selection also opens the formatting toolbar.
                    editor.set_selected_range(range.start..range.start, cx);
                });
            }
        }
        if self.mode == ViewMode::Live {
            self.live.update(cx, |live, cx| {
                live.request_find(hit.clone(), self.focus.clone(), cx)
            });
        }
        if matches!(self.mode, ViewMode::Preview | ViewMode::Split) {
            self.show_preview(hit, cx);
        }
        cx.notify();
    }

    fn update_query(&mut self, toggle_case: bool, cx: &mut Context<Workspace>) {
        self.undo_replacement = false;
        let query = self.query.read(cx).value().to_string();
        let editor = self.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            let insensitive = editor.search_session().case_insensitive ^ toggle_case;
            editor.set_search_query(query, insensitive, cx);
        });
        self.reveal(cx);
    }

    fn clear_highlights(&self, cx: &mut Context<Workspace>) {
        self.live.update(cx, |live, cx| {
            live.request_find(None, self.focus.clone(), cx)
        });
        let preview = self.doc.read(cx).preview.clone();
        preview.update(cx, |view, cx| view.clear_range_highlights(cx));
    }
}

impl Workspace {
    pub(super) fn open_note_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.active.and_then(|i| self.docs.get(i)) else {
            return;
        };
        let doc = open.entity.clone();
        let editor = doc.read(cx).editor.clone();
        let Some(live) = open.live.clone() else {
            if open.base.is_some() && self.settings.view_mode == ViewMode::Source {
                editor.update(cx, |editor, cx| editor.open_search(false, cx));
            }
            return;
        };
        if self.folder.is_some() || doc.read(cx).is_read_only() {
            return;
        }
        self.sync_note_find(window, cx);
        if self.note_find.is_none() {
            let mode = self.settings.view_mode;
            let preview = doc.read(cx).preview.clone();
            let return_to_preview = mode == ViewMode::Preview
                || (mode == ViewMode::Split
                    && doc.read(cx).preview_focus.contains_focused(window, cx));
            let selected = if return_to_preview {
                preview.read(cx).selected_text()
            } else if mode == ViewMode::Live {
                live.read(cx).find_selection(cx)
            } else {
                editor.read(cx).selected_text().to_string()
            };
            let initial = if selected.is_empty() || selected.contains(['\n', '\r']) {
                editor.read(cx).search_session().query.clone()
            } else {
                selected
            };
            let query = cx.new(|cx| {
                let mut field = InputState::new(window, cx)
                    .placeholder(self.tr("Find in note", "Finn i notat"));
                field.set_value(initial, window, cx);
                field
            });
            let replacement = cx.new(|cx| {
                InputState::new(window, cx).placeholder(self.tr("Replace with", "Erstatt med"))
            });
            let mut rendered = preview.read(cx).rendered_text();
            let subscriptions = vec![
                cx.subscribe(&query, |this, _, event, cx| {
                    if let Some(find) = &mut this.note_find {
                        if matches!(event, InputEvent::Change) {
                            find.update_query(false, cx);
                        }
                    }
                }),
                cx.subscribe(&replacement, |this, _, event, _| {
                    if let Some(find) = &mut this.note_find {
                        if matches!(event, InputEvent::Change) {
                            find.undo_replacement = false;
                        }
                    }
                }),
                subscribe_here(&doc, window, cx, |this, _, event, window, cx| {
                    if let Some(find) = &mut this.note_find {
                        if matches!(event, DocumentEvent::Changed)
                            && find.focus.contains_focused(window, cx)
                        {
                            find.reveal(cx);
                        }
                    }
                }),
                // Preview is reparsed asynchronously after edits. Reapply the
                // mapped hit only when a new parse lands, not on paint notifications.
                cx.observe(&preview, move |this, view, cx| {
                    let next = view.read(cx).rendered_text();
                    if rendered != next {
                        rendered = next;
                        if let Some(find) = &mut this.note_find {
                            if matches!(find.mode, ViewMode::Preview | ViewMode::Split) {
                                let doc = find.doc.read(cx);
                                let hit =
                                    current_match(&doc.editor.read(cx).search_session().matcher);
                                find.source_hint = None;
                                find.show_preview(hit, cx);
                                cx.notify();
                            }
                        }
                    }
                }),
            ];
            let mut find = NoteFind {
                doc,
                live,
                mode,
                focus: cx.focus_handle(),
                query,
                replacement,
                show_replace: false,
                return_to_preview,
                undo_replacement: false,
                source_hint: None,
                _subscriptions: subscriptions,
            };
            find.update_query(false, cx);
            self.note_find = Some(find);
        }
        if let Some(find) = &self.note_find {
            find.query.update(cx, |query, cx| {
                query.focus(window, cx);
                query.select_all(window, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn sync_note_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &self.note_find else { return };
        if self.active_doc() != Some(&find.doc) || self.folder.is_some() || self.graph.is_some() {
            self.close_note_find(false, window, cx);
        } else if let Some(find) = &mut self.note_find {
            if find.mode != self.settings.view_mode {
                find.clear_highlights(cx);
                find.mode = self.settings.view_mode;
                find.return_to_preview = find.mode == ViewMode::Preview;
                find.reveal(cx);
            }
        }
    }

    fn close_note_find(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.note_find.take() else {
            return;
        };
        find.clear_highlights(cx);
        let editor = find.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| editor.close_search(cx));
        if restore {
            if find.return_to_preview {
                find.doc.read(cx).preview_focus.clone().focus(window, cx);
            } else {
                self.refocus(window, cx);
            }
        }
        cx.notify();
    }

    fn step_note_find(&mut self, previous: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.note_find else {
            return;
        };
        let editor = find.doc.read(cx).editor.clone();
        editor.update(cx, |editor, cx| {
            if previous {
                editor.previous_search_match(cx);
            } else {
                editor.next_search_match(cx);
            }
        });
        find.reveal(cx);
    }

    fn show_replacement(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.note_find else {
            return;
        };
        find.show_replace = show;
        let field = if show { &find.replacement } else { &find.query };
        field.read(cx).focus_handle(cx).focus(window, cx);
        // Recheck the match against the new viewport after changing the bar height.
        find.reveal(cx);
    }

    fn replace_note_match(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.note_find.as_ref() else {
            return;
        };
        if self.active_doc() != Some(&find.doc)
            || !can_replace(self.settings.view_mode, find.doc.read(cx).is_read_only())
            || self.folder.is_some()
            || self.graph.is_some()
        {
            return;
        }
        let editor = find.doc.read(cx).editor.clone();
        let replacement = find.replacement.read(cx).value();
        let changed = editor.update(cx, |editor, cx| {
            if all {
                editor.replace_all_search_matches(&replacement, window, cx) > 0
            } else {
                editor.replace_current_search_match(&replacement, window, cx)
            }
        });
        if let Some(find) = &mut self.note_find {
            find.undo_replacement = changed;
            find.return_to_preview = false;
            find.reveal(cx);
        }
    }

    fn undo_note_replacement(
        &mut self,
        _: &input::Undo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(find) = self.note_find.as_mut().filter(|find| find.undo_replacement) else {
            return;
        };
        find.undo_replacement = false;
        let doc = find.doc.clone();
        let live = find.live.clone();
        cx.stop_propagation();
        if self.settings.view_mode == ViewMode::Live {
            let focus = window.focused(cx);
            window.defer(cx, move |window, cx| {
                live.update(cx, |live, cx| live.perform_undo(window, cx));
                if let Some(focus) = focus {
                    focus.focus(window, cx);
                }
            });
        } else {
            self.queue_preview_history_pub(doc, false, cx);
        }
    }

    /// The note's header while Find is open: the path stays on the left and
    /// the search takes the place of the note tools, so nothing moves the
    /// note. Replace adds one row below it.
    pub(super) fn render_note_find(
        &self,
        group: GroupId,
        doc: &Entity<Document>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.note_find.as_ref().filter(|find| &find.doc == doc)?;
        let ui = Metrics::get(cx);
        let document = doc.read(cx);
        let session = document.editor.read(cx).search_session();
        let empty = session.matcher.is_empty();
        let count = find_count(
            session.matcher.current(),
            session.matcher.matched_ranges().len(),
            find.query.read(cx).value().is_empty(),
            self.settings.language,
        );
        let match_case = !session.case_insensitive;
        let editable = can_replace(find.mode, document.is_read_only());
        let expanded = find.show_replace;
        let muted = cx.theme().muted_foreground;
        // Both rows share one field width and one column of controls, so the
        // two fields line up. A narrow pane wraps the controls under the field.
        let field = |input: Input| div().w(px(FIELD)).max_w_full().flex_shrink_1().child(input);
        let controls = || {
            h_flex()
                .w(ui.target * 5. + px(16.))
                .flex_none()
                .gap(px(4.))
                .justify_end()
        };
        let row = || {
            h_flex()
                .max_w_full()
                .gap(ui.gap)
                .flex_wrap()
                .justify_end()
                .items_center()
        };
        let query = field(
            Input::new(&find.query)
                .small()
                .prefix(
                    Icon::new(assets::IconName::Search)
                        .size_3p5()
                        .text_color(muted),
                )
                .suffix(
                    div()
                        .id("note-find-count")
                        .role(Role::Status)
                        .aria_label(count.clone())
                        .flex_none()
                        .text_caption()
                        .text_color(muted)
                        .child(count.clone()),
                )
                .aria_label(format!(
                    "{} · {count}",
                    self.tr("Find in note", "Finn i notat")
                ))
                .w_full(),
        );
        let actions = controls()
            .child(
                ui.choice(
                    ui.tool(
                        "note-find-case",
                        assets::IconName::CaseSensitive,
                        self.tr("Match case", "Skill mellom små og store bokstaver"),
                    ),
                    match_case,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(find) = &mut this.note_find {
                        find.update_query(true, cx);
                    }
                })),
            )
            .child(
                ui.tool(
                    "note-find-prev",
                    assets::IconName::ChevronUp,
                    self.tr("Previous match (⇧↩)", "Forrige treff (⇧↩)"),
                )
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| this.step_note_find(true, cx))),
            )
            .child(
                ui.tool(
                    "note-find-next",
                    assets::IconName::ChevronDown,
                    self.tr("Next match (↩)", "Neste treff (↩)"),
                )
                .disabled(empty)
                .on_click(cx.listener(|this, _, _, cx| this.step_note_find(false, cx))),
            )
            .child(if editable {
                ui.choice(
                    ui.tool(
                        "note-find-expand",
                        assets::IconName::Replace,
                        if expanded {
                            self.tr("Hide Replace", "Skjul erstatt")
                        } else {
                            self.tr("Show Replace (Tab)", "Vis erstatt (Tab)")
                        },
                    ),
                    expanded,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_replacement(!expanded, window, cx)
                }))
            } else {
                // Preview only reads. Replacing happens in Source.
                ui.tool(
                    "note-find-edit",
                    assets::IconName::Replace,
                    self.tr("Replace in Source", "Erstatt i kilde"),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.set_view_mode(ViewMode::Source, window, cx);
                    this.pending_editor_focus = None;
                    this.show_replacement(true, window, cx);
                }))
            })
            .child(
                ui.tool(
                    "note-find-close",
                    assets::IconName::Close,
                    self.tr("Close Find (Esc)", "Lukk søk (Esc)"),
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.close_note_find(true, window, cx)),
                ),
            );

        let search = row().child(query).child(actions).into_any_element();
        let header = if self.zen {
            // Zen has no header. Find gets a row of its own, to the right.
            ui.page_header().justify_end().child(search)
        } else {
            let crumbs = self.document_crumbs(doc, cx);
            self.document_header_row(Some(group), crumbs, Some(search), cx)
        };
        let below = || h_flex().w_full().justify_end().px(ui.inset).pb(px(6.));
        let bar = v_flex()
            .id("note-find")
            .w_full()
            .flex_none()
            .track_focus(&find.focus)
            .capture_action::<input::Escape>(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_note_find(true, window, cx);
            }))
            .capture_action::<input::Enter>(cx.listener(
                |this, action: &input::Enter, window, cx| {
                    let Some(find) = &this.note_find else { return };
                    if find.query.read(cx).focus_handle(cx).is_focused(window) {
                        this.step_note_find(action.shift, cx);
                    } else if find
                        .replacement
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    {
                        this.replace_note_match(false, window, cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                },
            ))
            .capture_action::<input::IndentInline>(cx.listener(move |this, _, window, cx| {
                let Some(find) = &this.note_find else { return };
                if editable && find.query.read(cx).focus_handle(cx).is_focused(window) {
                    this.show_replacement(true, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action::<input::Undo>(cx.listener(Self::undo_note_replacement))
            .child(header)
            .when(editable && expanded, |bar| {
                bar.child(
                    below().child(
                        row()
                            .child(field(
                                Input::new(&find.replacement)
                                    .small()
                                    .prefix(
                                        Icon::new(assets::IconName::Replace)
                                            .size_3p5()
                                            .text_color(muted),
                                    )
                                    .aria_label(self.tr("Replace with", "Erstatt med"))
                                    .w_full(),
                            ))
                            .child(
                                controls()
                                    .child(
                                        Button::new("note-replace")
                                            .small()
                                            .ghost()
                                            .disabled(empty)
                                            .label(self.tr("Replace", "Erstatt"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.replace_note_match(false, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("note-replace-all")
                                            .small()
                                            .ghost()
                                            .disabled(empty)
                                            .label(self.tr("All", "Alle"))
                                            .tooltip(self.tr("Replace all", "Erstatt alle"))
                                            .accessibility_label(
                                                self.tr("Replace all", "Erstatt alle"),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.replace_note_match(true, window, cx)
                                            })),
                                    ),
                            ),
                    ),
                )
            })
            .when_some(find.source_hint.clone(), |bar, hint| {
                bar.child(
                    below().child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_label()
                            .text_color(muted)
                            .child(hint),
                    ),
                )
            });
        Some(bar.into_any_element())
    }
}

/// Width of the Find and Replace fields.
const FIELD: f32 = 240.;

#[cfg(test)]
mod tests {
    use super::{can_replace, current_match, input, preview_match, SearchMatcher, ViewMode};
    use crate::live_editor::{live_find::live_match, parse_live_document, visible_blocks};

    #[test]
    fn finds_second_block_even_with_first_active_or_section_collapsed() {
        let note = "# Route\n\nFirst paragraph.\n\nTake the ferry.\n\n# Next\n";
        let parsed = parse_live_document(note);
        let mut matcher = SearchMatcher::new();
        matcher.update(&input::Rope::from(note));
        matcher.update_query("ferry", true);
        let hit = current_match(&matcher).unwrap();
        assert_eq!(matcher.label(), "1/1");
        assert_eq!(&note[hit.clone()], "ferry");
        let folded = std::collections::BTreeSet::from([1]);
        for active in [None, Some(&parsed.blocks[1].range)] {
            assert_eq!(
                visible_blocks(&parsed.blocks, &folded, active)
                    .iter()
                    .any(|b| b.index == 1),
                active.is_some()
            );
            let (block, body, selected) = live_match(&parsed, &hit).unwrap();
            assert_eq!(block.range, parsed.blocks[2].range);
            assert_eq!(&body[selected], "ferry");
            assert!(visible_blocks(&parsed.blocks, &folded, Some(&block.range))
                .iter()
                .any(|b| b.index == 2));
        }
    }

    #[test]
    fn count_and_current_match_wrap_and_refresh_after_an_edit() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&input::Rope::from("ø ferry\n\nFerry"));
        for query in ["", "missing"] {
            matcher.update_query(query, true);
            assert_eq!(matcher.label(), "0/0");
            assert_eq!(current_match(&matcher), None);
        }
        matcher.update_query("ferry", true);
        assert_eq!(current_match(&matcher), Some(3..8));
        matcher.next_back();
        assert_eq!(current_match(&matcher), Some(10..15));
        matcher.next();
        assert_eq!(current_match(&matcher), Some(3..8));
        matcher.update_query("ferry", false);
        assert_eq!(matcher.label(), "1/1");
        matcher.update(&input::Rope::from("ø train\n\nFerry"));
        assert_eq!(current_match(&matcher), None);
    }

    #[test]
    fn live_matches_ignore_stripped_prefixes_and_select_the_right_repeat() {
        for (source, expected) in [
            ("## Ø ferry ferry", 9..14),
            ("- [ ] Ø ferry ferry", 9..14),
            ("> Ø ferry\n> ferry", 9..14),
        ] {
            let parsed = parse_live_document(source);
            let at = source.rfind("ferry").unwrap();
            assert_eq!(live_match(&parsed, &(at..at + 5)).unwrap().2, expected);
        }
    }

    #[test]
    fn quote_marker_is_not_a_match_in_the_editable_body() {
        let parsed = parse_live_document("> >");
        assert!(live_match(&parsed, &(0..1)).is_none());
        assert_eq!(live_match(&parsed, &(2..3)).unwrap().2, 0..1);
    }

    #[test]
    fn preview_tracks_repeated_text_after_a_wikilink_rewrite() {
        let line = "[[ø]] ferry ferry";
        let rewritten = "[ø](wiki://link) ferry ferry";
        let at = line.rfind("ferry").unwrap();
        let target = rewritten.rfind("ferry").unwrap();
        assert_eq!(
            preview_match(line, rewritten, at..at + 5),
            Some(target..target + 5)
        );
        assert_eq!(preview_match(line, rewritten, 0..2), None);
    }

    #[test]
    fn a_hidden_comment_does_not_highlight_a_later_visible_match() {
        let raw = "%%ferry%% ferry";
        assert_eq!(preview_match(raw, " ferry", 2..7), None);
        assert_eq!(preview_match(raw, " ferry", 10..15), Some(1..6));
    }

    #[test]
    fn preview_and_attachments_never_allow_replacement() {
        for mode in [
            ViewMode::Live,
            ViewMode::Split,
            ViewMode::Source,
            ViewMode::Preview,
        ] {
            assert_eq!(can_replace(mode, false), mode != ViewMode::Preview);
            assert!(!can_replace(mode, true));
        }
    }
}
