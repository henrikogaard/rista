//! Project-wide text search — a small dialog: one input, results beneath.
//! A single click previews a hit. Double-click or Return opens the matching line.

use crate::accessibility::{arrows_came_to, ActionExt, Settled};
use crate::dialogs::{DialogExt, DialogSize};
use crate::search_query::{Query, Term};
use crate::search_service::{ReplacePlan, SearchOptions, SearchResult, SearchService, SearchSort};
use crate::vault::VaultEvent;
use crate::workspace_design::{Metrics, TypeScale as _};
use crate::{
    actions::{SearchNextResult, SearchPreviousResult},
    app::Workspace,
};
use gpui_kit::assets;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub count: usize,
    pub sample: String,
    pub first_line: Option<usize>,
    subtitle: String,
    span: Option<Range<usize>>,
}

/// Highlight positive search terms only. File and path filters describe the
/// location, never a coincidental word in a note.
#[derive(Default)]
struct MatchTerms {
    body: Vec<regex::Regex>,
    path: Vec<regex::Regex>,
    file: Vec<regex::Regex>,
}

impl MatchTerms {
    fn new(input: &str, match_case: bool) -> Self {
        let mut terms = Self::default();
        if let Ok(query) = crate::search_query::parse_query(input) {
            terms.collect(&query, match_case);
        }
        terms
    }

    fn path_span(&self, path: &str) -> Option<Range<usize>> {
        let start = path.rfind('/').map_or(0, |i| i + 1);
        first_span(&path[start..], &self.file)
            .map(|r| r.start + start..r.end + start)
            .or_else(|| first_span(path, &self.path))
    }

    fn collect(&mut self, query: &Query, match_case: bool) {
        match query {
            Query::And(nodes) | Query::Or(nodes) => {
                for node in nodes {
                    self.collect(node, match_case);
                }
            }
            Query::Case { match_case, query } => self.collect(query, *match_case),
            Query::Scope { query, .. } | Query::TaskState { query, .. } => {
                self.collect(query, match_case)
            }
            Query::Term(term) => {
                let (terms, pattern) = match term {
                    Term::Path(text) => (&mut self.path, regex::escape(text)),
                    Term::File(text) => (&mut self.file, regex::escape(text)),
                    Term::Regex(pattern) => (&mut self.body, pattern.clone()),
                    Term::Content(text) | Term::Phrase(text) | Term::Tag(text) => {
                        (&mut self.body, regex::escape(text))
                    }
                };
                if let Ok(pattern) = regex::RegexBuilder::new(&pattern)
                    .case_insensitive(!match_case)
                    .build()
                {
                    terms.push(pattern);
                }
            }
            Query::Not(_) | Query::Property(_) => {}
        }
    }
}

/// Keep offsets in the original UTF-8 text, including when case folding
/// changes the byte length. A clipped label should still start near the hit.
fn first_span(text: &str, terms: &[regex::Regex]) -> Option<Range<usize>> {
    terms
        .iter()
        .filter_map(|re| re.find(text))
        .filter(|m| !m.is_empty())
        .min_by_key(|m| m.start())
        .map(|m| m.range())
}

fn windowed(text: &str, span: &mut Option<Range<usize>>) -> String {
    if text.graphemes(true).nth(30).is_none() {
        return text.to_owned();
    }
    let offset = span.as_ref().map_or(0, |r| r.start);
    let prefix_text = &text[..offset];
    let start = if prefix_text.graphemes(true).nth(21).is_none() {
        0
    } else {
        let left = prefix_text.grapheme_indices(true).rev().nth(11).unwrap().0;
        let context = &prefix_text[left..];
        // Avoid starting mid-word unless there is no nearby boundary.
        left + context
            .find(char::is_whitespace)
            .filter(|i| *i <= context.len() / 2)
            .unwrap_or(0)
    };
    let end = text[start..]
        .grapheme_indices(true)
        .nth(96)
        .map_or(text.len(), |(i, _)| start + i);
    let prefix = if start == 0 { "" } else { "…" };
    let suffix = if end == text.len() { "" } else { "…" };
    if let Some(r) = span {
        *r = r.start - start + prefix.len()..r.end.min(end) - start + prefix.len();
    }
    format!("{prefix}{}{suffix}", &text[start..end])
}

fn emphasize(text: String, range: Option<Range<usize>>, style: HighlightStyle) -> StyledText {
    StyledText::new(text).with_highlights(range.map(|r| (r, style)))
}

// The first hit is preselected. Selection alone never implies activation.
fn opens_result(event: &ClickEvent) -> bool {
    event.is_keyboard() || event.click_count() >= 2
}

/// Only clean a result subtitle if
/// the match remains visible, so searching a destination still makes sense.
fn search_excerpt(through_hit: &[&str], query: &str) -> String {
    let line = through_hit.last().copied().unwrap_or_default().trim();
    let mut fences = crate::properties::FenceTracker::default();
    if through_hit.iter().fold(false, |_, l| fences.in_fence(l)) {
        return line.to_owned();
    }
    let text = crate::folder::reading_line(line);
    if text.to_lowercase().contains(&query.to_lowercase()) {
        text
    } else {
        line.to_owned()
    }
}

fn hit_row(hit: SearchResult, terms: &MatchTerms) -> SearchHit {
    let mut span = None;
    let subtitle = hit
        .first_line
        .and_then(|line_no| {
            let raw = std::fs::read_to_string(&hit.path).ok()?;
            let lines: Vec<_> = raw.lines().take(line_no).collect();
            let line = lines.get(line_no.checked_sub(1)?)?.trim();
            if line.is_empty() {
                return None;
            }
            span = first_span(line, &terms.body);
            let mut text = line.to_owned();
            if let Some(found) = span.as_ref().filter(|_| crate::cli::is_markdown(&hit.path)) {
                let readable = search_excerpt(&lines, &line[found.clone()]);
                if let Some(visible) = first_span(&readable, &terms.body) {
                    text = readable;
                    span = Some(visible);
                }
            }
            let excerpt = windowed(&text, &mut span);
            let prefix = format!("L{line_no} · ");
            if let Some(r) = &mut span {
                r.start += prefix.len();
                r.end += prefix.len();
            }
            Some(format!("{prefix}{excerpt}"))
        })
        .unwrap_or_else(|| {
            span = terms.path_span(&hit.relative_path);
            windowed(&hit.relative_path, &mut span)
        });
    SearchHit {
        sample: hit.relative_path,
        path: hit.path,
        count: hit.count,
        first_line: hit.first_line,
        subtitle,
        span,
    }
}

fn load_hit_context(hit: &SearchHit, terms: &MatchTerms, replacing: bool) -> Vec<(usize, String)> {
    if hit.first_line.is_none()
        && !crate::cli::is_markdown(&hit.path)
        && crate::file_preview::extension(&hit.path) != "base"
    {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read_to_string(&hit.path) else {
        return Vec::new();
    };
    let target = hit.first_line.unwrap_or(1).saturating_sub(1);
    let start = target.saturating_sub(4);
    let reading = !replacing && crate::cli::is_markdown(&hit.path);
    let mut fences = crate::properties::FenceTracker::default();
    raw.lines()
        .enumerate()
        .take(target + 10)
        .filter_map(|(offset, line)| {
            let fenced = reading && fences.in_fence(line);
            if offset < start {
                return None;
            }
            let trimmed = line.trim();
            if reading && !fenced && trimmed.starts_with('|') && trimmed.ends_with('|') {
                let clean = crate::folder::reading_line(trimmed);
                // Keep exact source for syntax, hidden link targets and property hits.
                if offset != target || first_span(&clean, &terms.body).is_some() {
                    if offset != target
                        && trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
                    {
                        return None;
                    }
                    return Some((offset + 1, clean));
                }
            }
            Some((offset + 1, line.to_owned()))
        })
        .collect()
}

pub struct ProjectSearch {
    query_input: Entity<InputState>,
    workspace: WeakEntity<Workspace>,
    results: Vec<SearchHit>,
    service: SearchService,
    generation: u64,
    cancellation: Arc<AtomicU64>,
    busy: bool,
    error: Option<String>,
    match_case: bool,
    terms: MatchTerms,
    sort: SearchSort,
    total: usize,
    more: bool,
    explanation: Option<String>,
    explanation_open: bool,
    filters_open: bool,
    replace_input: Entity<InputState>,
    replace_open: bool,
    pending_replace: Option<ReplacePlan>,
    replace_message: Option<(String, bool)>,
    selected_index: usize,
    results_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ProjectSearch {
    fn new(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let norwegian = workspace.upgrade().is_some_and(|workspace| {
            workspace.read(cx).language() == crate::settings::Language::Norwegian
        });
        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if norwegian {
                "Søk etter tekst eller legg til et filter…"
            } else {
                "Search text or add a filter…"
            })
        });

        let replace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if norwegian {
                "Erstatt med…"
            } else {
                "Replace with…"
            })
        });

        let sub = cx.subscribe_in(&query_input, window, |this, _input, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.schedule_search(cx);
            } else if matches!(event, InputEvent::PressEnter { .. }) {
                if let Some(hit) = this.results.get(this.selected_index).cloned() {
                    this.open_hit(&hit, window, cx);
                }
            }
        });
        let mut subscriptions = vec![sub];
        let service = workspace
            .upgrade()
            .map(|workspace| workspace.read(cx).search_service())
            .unwrap_or_default();
        if let Some(workspace_entity) = workspace.upgrade() {
            let vault = workspace_entity.read(cx).vault_entity().clone();
            subscriptions.push(cx.subscribe(&vault, |this, _, event: &VaultEvent, cx| {
                if let VaultEvent::Files { changed } = event {
                    match changed {
                        Some(paths) => this.service.invalidate(paths.iter().cloned()),
                        None => this.service.invalidate_all(),
                    }
                    this.schedule_search(cx);
                }
            }));
        }

        Self {
            query_input,
            workspace,
            results: Vec::new(),
            service,
            generation: 0,
            cancellation: Arc::new(AtomicU64::new(0)),
            busy: false,
            error: None,
            match_case: false,
            terms: MatchTerms::default(),
            sort: SearchSort::Relevance,
            total: 0,
            more: false,
            explanation: None,
            explanation_open: false,
            filters_open: false,
            replace_input,
            replace_open: false,
            pending_replace: None,
            replace_message: None,
            selected_index: 0,
            results_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        // A plan taken for one query must not survive into another: the
        // query field, case toggle and sort all funnel through here.
        self.pending_replace = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let cancellation_generation = self.cancellation.fetch_add(1, Ordering::Relaxed) + 1;
        let query = self.query_input.read(cx).value().trim().to_string();
        self.busy = !query.is_empty();
        self.error = None;
        self.explanation = None;
        self.results.clear();
        // The row the arrows came to goes with them.
        for field in [&self.query_input, &self.replace_input] {
            field.update(cx, |field, cx| field.clear_active_row(cx));
        }
        self.total = 0;
        self.more = false;
        self.selected_index = 0;
        // The previous rows disappear while a query runs. Start at zero
        // without asking prepaint to reveal a row before its list has bounds.
        self.results_scroll = ScrollHandle::new();
        if query.is_empty() {
            cx.notify();
            return;
        }
        cx.notify();
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let vault = workspace.read(cx).vault_entity().read(cx);
        let root = vault.root.clone().unwrap_or_default();
        let paths = vault.explorer_path_snapshot();
        let service = self.service.clone();
        let cancellation = self.cancellation.clone();
        let language = workspace.read(cx).language();
        let match_case = self.match_case;
        let sort = self.sort;
        let task = cx.background_executor().spawn(async move {
            smol::Timer::after(std::time::Duration::from_millis(100)).await;
            smol::unblock(move || {
                service
                    .search_cancellable(
                        &root,
                        paths.as_slice(),
                        &query,
                        SearchOptions {
                            match_case,
                            sort,
                            limit: 100,
                        },
                        Some((cancellation.clone(), cancellation_generation)),
                    )
                    .map(|mut response| {
                        let terms = MatchTerms::new(&query, match_case);
                        let rows = response
                            .results
                            .drain(..)
                            .take_while(|_| {
                                cancellation.load(Ordering::Relaxed) == cancellation_generation
                            })
                            .map(|hit| hit_row(hit, &terms))
                            .collect::<Vec<_>>();
                        (response, terms, rows)
                    })
            })
            .await
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = task.await;
            let _ = this.update(&mut *cx, |search, cx| {
                if search.generation != generation {
                    return;
                }
                search.busy = false;
                match result {
                    Ok((response, terms, rows)) => {
                        search.terms = terms;
                        search.results = rows;
                        search.total = response.total;
                        search.more = response.more;
                        search.explanation =
                            Some(if language == crate::settings::Language::Norwegian {
                                response.explanation_norwegian
                            } else {
                                response.explanation
                            });
                        search.selected_index = 0;
                    }
                    Err(error) => {
                        search.error = Some(
                            error
                                .message(language == crate::settings::Language::Norwegian)
                                .to_string(),
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_hit(&self, hit: &SearchHit, window: &mut Window, cx: &mut App) {
        self.cancellation.fetch_add(1, Ordering::Relaxed);
        let path = hit.path.clone();
        let line = hit.first_line;
        let workspace = self.workspace.clone();
        window.close_dialog(cx);
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.navigate_search_result(path, line, window, cx);
            });
        });
    }

    fn on_search_next(
        &mut self,
        _: &SearchNextResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose(self.selected_index + 1, window, cx);
    }

    fn on_search_previous(
        &mut self,
        _: &SearchPreviousResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose(self.selected_index.saturating_sub(1), window, cx);
    }

    fn choose(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.results.len().checked_sub(1) else {
            return;
        };
        self.selected_index = row.min(last);
        self.results_scroll.scroll_to_item(self.selected_index);
        let row = [
            "project-search-results".into(),
            // A component is known by its type.
            std::any::type_name::<ListItem>().into(),
            self.selected_index.into(),
        ];
        arrows_came_to(ElementId::View(cx.entity_id()), row, window, cx);
        cx.notify();
    }
}

impl Render for ProjectSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let results = self.results.clone();
        let mark = HighlightStyle {
            color: Some(cx.theme().foreground),
            background_color: Some(cx.theme().selection),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let results_height = (window.viewport_size().height - px(331.)).clamp(px(140.), px(384.));
        let list_width = (window.viewport_size().width * 0.40).min(px(320.));
        let this = cx.entity();
        let norwegian = self.workspace.upgrade().is_some_and(|workspace| {
            workspace.read(cx).language() == crate::settings::Language::Norwegian
        });
        let match_case = self.match_case;
        let sort = self.sort;
        let query = self.query_input.read(cx).value().trim().to_string();
        let bookmark_root = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).vault_entity().read(cx).root.clone());
        let selected_index = self.selected_index;
        let explanation = self.explanation.clone();
        let explanation_open = self.explanation_open;
        let replace_open = self.replace_open;
        let pending_replace = self.pending_replace.clone();
        let replace_message = self.replace_message.clone();
        let replace_input = self.replace_input.clone();
        let replace_workspace = self.workspace.clone();
        let search_entity = this.clone();
        let status = if bookmark_root.is_none() {
            Some(crate::hotkeys::hint(
                cx,
                "open_folder",
                if norwegian {
                    "Åpne en mappe for å søke i innholdet"
                } else {
                    "Open a folder to search its contents"
                },
            ))
        } else if self.busy {
            Some(
                if norwegian {
                    "Søker…"
                } else {
                    "Searching…"
                }
                .to_string(),
            )
        } else if let Some(error) = self.error.as_deref() {
            Some(error.to_string())
        } else if self.total == 0 && !self.query_input.read(cx).value().is_empty() {
            Some(
                if norwegian {
                    "Ingen treff. Prøv færre ord eller fjern et filter."
                } else {
                    "No results. Try fewer words or remove a filter."
                }
                .to_string(),
            )
        } else {
            None
        };
        let status_is_error = self.error.is_some();
        let count = (self.total > 0).then(|| {
            if self.more {
                if norwegian {
                    format!("Viser {} av {} treff", results.len(), self.total)
                } else {
                    format!("Showing {} of {} results", results.len(), self.total)
                }
            } else if norwegian {
                format!("{} treff", self.total)
            } else if self.total == 1 {
                "1 result".to_string()
            } else {
                format!("{} results", self.total)
            }
        });
        let outcome = status.clone().filter(|_| !self.busy).or(count.clone());
        v_flex()
            .key_context("ProjectSearch")
            .on_action(cx.listener(Self::on_search_next))
            .on_action(cx.listener(Self::on_search_previous))
            .w_full()
            .gap_2()
            .child(
                Input::new(&self.query_input)
                    // The dialog has said what it searches.
                    .aria_label(if norwegian { "Søk" } else { "Search" })
                    .prefix(
                        Icon::new(assets::IconName::Search)
                            .size_4()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .appearance(true),
            )
            .children(self.filters_open.then(|| {
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .pb_1()
                    .children(
                        [
                            ("tag:", if norwegian { "emneknagg" } else { "tag" }),
                            ("path:", if norwegian { "mappe" } else { "folder" }),
                            ("file:", if norwegian { "filnavn" } else { "file" }),
                            ("task:", if norwegian { "oppgave" } else { "task" }),
                            ("-", if norwegian { "utelat" } else { "exclude" }),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(ix, (op, hint))| {
                            let active = query.contains(op);
                            let theme = cx.theme();
                            div()
                                .id(("search-chip", ix))
                                .named_action(
                                    format!(
                                        "{} {hint}",
                                        if norwegian { "Filtrer" } else { "Filter" }
                                    ),
                                    theme.ring,
                                )
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(5.))
                                .border_1()
                                .border_color(if active {
                                    theme.accent.opacity(0.6)
                                } else {
                                    theme.border.opacity(0.6)
                                })
                                .bg(if active {
                                    theme.accent.opacity(0.16)
                                } else {
                                    theme.muted.opacity(0.5)
                                })
                                .hover(|s| s.bg(theme.muted.opacity(0.85)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_caption()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(if active {
                                            theme.accent
                                        } else {
                                            theme.foreground
                                        })
                                        .child(op),
                                )
                                .child(
                                    div()
                                        .text_caption()
                                        .text_color(theme.muted_foreground)
                                        .child(hint),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let current = this.query_input.read(cx).value().to_string();
                                    let trimmed = current.trim_end();
                                    let next = if trimmed.is_empty() {
                                        op.to_string()
                                    } else {
                                        format!("{trimmed} {op}")
                                    };
                                    this.query_input.update(cx, |input, cx| {
                                        input.set_value(next, window, cx);
                                        input.focus(window, cx);
                                    });
                                    this.schedule_search(cx);
                                }))
                        }),
                    )
            }))
            .child({
                let ui = Metrics::get(cx);
                let text = move |english: &'static str, norsk: &'static str| {
                    if norwegian {
                        norsk
                    } else {
                        english
                    }
                };
                let sorting = text("Order of the results", "Rekkefølgen på treffene");
                // One shape for every option: a mark and a name. Those that
                // are on carry the flat fill of a chosen control.
                let option = |id: &'static str, icon: assets::IconName, label: &'static str| {
                    Button::new(id)
                        .ghost()
                        .small()
                        .icon(Icon::new(icon).size_3p5())
                        .label(label)
                };
                let order = move |sort: SearchSort| match sort {
                    SearchSort::Relevance => text("Relevance", "Relevans"),
                    SearchSort::Filename => text("File name", "Filnavn"),
                    SearchSort::Modified => text("Last changed", "Sist endret"),
                    SearchSort::Created => text("Created", "Opprettet"),
                };
                h_flex()
                    .w_full()
                    .gap_1()
                    .flex_wrap()
                    .items_center()
                    .child(
                        ui.choice(
                            option(
                                "search-filters",
                                assets::IconName::Funnel,
                                text("Filters", "Filtre"),
                            ),
                            self.filters_open,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filters_open = !this.filters_open;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui.choice(
                            option(
                                "search-match-case",
                                assets::IconName::CaseSensitive,
                                text("Match case", "Skill store og små"),
                            ),
                            match_case,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.match_case = !this.match_case;
                            this.schedule_search(cx);
                        })),
                    )
                    .child(
                        ui.choice(
                            option(
                                "search-replace-toggle",
                                assets::IconName::Replace,
                                text("Replace", "Erstatt"),
                            ),
                            replace_open,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.replace_open = !this.replace_open;
                            this.pending_replace = None;
                            this.replace_message = None;
                            cx.notify();
                        })),
                    )
                    .child(div().flex_1())
                    .child(
                        option("search-sort", assets::IconName::ArrowDownUp, order(sort))
                            .min_h(ui.target)
                            .tooltip(sorting)
                            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, {
                                let view = this.clone();
                                move |menu, _, _| {
                                    [
                                        SearchSort::Relevance,
                                        SearchSort::Filename,
                                        SearchSort::Modified,
                                        SearchSort::Created,
                                    ]
                                    .into_iter()
                                    .fold(
                                        menu.accessibility_label(sorting),
                                        |menu, choice| {
                                            let view = view.clone();
                                            menu.item(
                                                PopupMenuItem::new(order(choice))
                                                    .checked(choice == sort)
                                                    .on_click(move |_, _, cx| {
                                                        view.update(cx, |this, cx| {
                                                            this.sort = choice;
                                                            this.schedule_search(cx);
                                                        });
                                                    }),
                                            )
                                        },
                                    )
                                }
                            }),
                    )
                    .child(
                        option(
                            "bookmark-search",
                            assets::IconName::Bookmark,
                            text("Bookmark", "Bokmerk"),
                        )
                        .min_h(ui.target)
                        .tooltip(text(
                            "Keep this search among the bookmarks",
                            "Ta vare på søket blant bokmerkene",
                        ))
                        .disabled(query.is_empty() || bookmark_root.is_none())
                        .on_click({
                            let workspace = self.workspace.clone();
                            let query = query.clone();
                            move |_, _, cx| {
                                if let Some(workspace) = workspace.upgrade() {
                                    workspace.update(cx, |workspace, cx| {
                                        workspace.bookmark_search(
                                            query.clone(),
                                            match_case,
                                            sort,
                                            cx,
                                        );
                                    });
                                }
                            }
                        }),
                    )
            })
            .when(replace_open, |this| {
                this.child(match pending_replace.as_ref() {
                    Some(plan) => {
                        let files = plan.files.len();
                        let total = plan.total;
                        let confirm_plan = plan.clone();
                        let cancel_view = search_entity.clone();
                        let confirm_view = search_entity.clone();
                        let confirm_workspace = replace_workspace.clone();
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                LiveRegion::new(
                                    "replace-question",
                                    if norwegian {
                                        format!("Erstatt {total} forekomster i {files} notater?")
                                    } else {
                                        format!("Replace {total} occurrences across {files} notes?")
                                    },
                                )
                                .flex_1()
                                .text_caption()
                                .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                Button::new("replace-cancel")
                                    .ghost()
                                    .small()
                                    .label(if norwegian { "Avbryt" } else { "Cancel" })
                                    .on_click(move |_, _, cx| {
                                        cancel_view.update(cx, |search, cx| {
                                            search.pending_replace = None;
                                            search.replace_message = None;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("replace-confirm")
                                    .primary()
                                    .small()
                                    .label(if norwegian { "Erstatt" } else { "Replace" })
                                    .on_click(move |_, window, cx| {
                                        let plan = confirm_plan.clone();
                                        let Some(workspace) = confirm_workspace.upgrade() else {
                                            return;
                                        };
                                        let result = workspace.update(cx, |workspace, cx| {
                                            workspace.apply_replace_in_project(&plan, window, cx)
                                        });
                                        confirm_view.update(cx, |search, cx| {
                                            match result {
                                                Ok(message) => {
                                                    search.pending_replace = None;
                                                    search.replace_message = Some((message, false));
                                                    search.schedule_search(cx);
                                                }
                                                Err(message) => {
                                                    search.replace_message = Some((message, true));
                                                }
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                    }
                    None => h_flex()
                        .gap_1()
                        .child(
                            div().flex_1().child(
                                Input::new(&replace_input)
                                    .aria_label(if norwegian {
                                        "Erstatt med"
                                    } else {
                                        "Replace with"
                                    })
                                    .appearance(true),
                            ),
                        )
                        .child(
                            Button::new("replace-all")
                                .small()
                                .label(if norwegian {
                                    "Erstatt alle"
                                } else {
                                    "Replace all"
                                })
                                .disabled(query.is_empty())
                                .on_click({
                                    let workspace = replace_workspace.clone();
                                    let input = replace_input.clone();
                                    let view = search_entity.clone();
                                    let query = query.clone();
                                    move |_, _, cx| {
                                        let replacement = input.read(cx).value().to_string();
                                        let Some(workspace) = workspace.upgrade() else {
                                            return;
                                        };
                                        let result = workspace.read(cx).plan_replace_in_project(
                                            &query,
                                            &replacement,
                                            match_case,
                                            cx,
                                        );
                                        view.update(cx, |search, cx| {
                                            match result {
                                                Ok(plan) => {
                                                    search.pending_replace = Some(plan);
                                                    search.replace_message = None;
                                                }
                                                Err(message) => {
                                                    search.pending_replace = None;
                                                    search.replace_message = Some((message, true));
                                                }
                                            }
                                            cx.notify();
                                        });
                                    }
                                }),
                        ),
                })
            })
            .when_some(replace_message, |this, (message, is_error)| {
                let said = LiveRegion::new("replace-message", message).text_caption();
                this.child(if is_error {
                    said.assertive().text_color(cx.theme().danger)
                } else {
                    said.text_color(cx.theme().muted_foreground)
                })
            })
            .child(
                Settled::new("search-outcome", outcome.unwrap_or_default())
                    .problem(status_is_error),
            )
            .when_some(status, |this, status| {
                this.child(
                    div()
                        .text_caption()
                        .text_color(if status_is_error {
                            cx.theme().danger
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(status.to_string()),
                )
            })
            .when(self.total > 0 || explanation.is_some(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .flex_wrap()
                        .justify_between()
                        .gap_2()
                        .when_some(count, |row, count| {
                            row.child(
                                div()
                                    .text_caption()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(count),
                            )
                        })
                        .when(explanation.is_some(), |row| {
                            row.child(
                                Button::new("search-explain")
                                    .toggled(explanation_open)
                                    .ghost()
                                    .small()
                                    .label(if explanation_open {
                                        if norwegian {
                                            "Skjul forklaring"
                                        } else {
                                            "Hide explanation"
                                        }
                                    } else if norwegian {
                                        "Forklar søket"
                                    } else {
                                        "Explain query"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.explanation_open = !this.explanation_open;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
            .when_some(
                explanation.filter(|_| explanation_open),
                |this, explanation| {
                    this.child(
                        div()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .child(explanation),
                    )
                },
            )
            .child({
                let selected_hit = results.get(selected_index).cloned();
                let preview_pane = selected_hit.as_ref().map(|hit| {
                    let ctx_lines = load_hit_context(hit, &self.terms, replace_open);
                    let focus_line = hit.first_line;
                    let note_title = hit
                        .path
                        .file_stem()
                        .or_else(|| hit.path.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let open_hit_btn = hit.clone();
                    let open_this = this.clone();
                    let theme = cx.theme();
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h(results_height)
                        .rounded(theme.radius)
                        .bg(theme.muted.opacity(0.28))
                        .border_1()
                        .border_color(theme.border.opacity(0.6))
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .w_full()
                                .px_3()
                                .py_2()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .border_b_1()
                                .border_color(theme.border.opacity(0.5))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .truncate()
                                                .text_color(theme.foreground)
                                                .child(note_title),
                                        )
                                        .child(
                                            div()
                                                .text_caption()
                                                .truncate()
                                                .text_color(theme.muted_foreground)
                                                .child(emphasize(
                                                    hit.sample.clone(),
                                                    self.terms.path_span(&hit.sample),
                                                    mark,
                                                )),
                                        ),
                                )
                                .child(
                                    Button::new("search-preview-open")
                                        .outline()
                                        .small()
                                        .label(if let Some(line) = focus_line {
                                            if norwegian {
                                                format!("Åpne på linje {line}")
                                            } else {
                                                format!("Open at line {line}")
                                            }
                                        } else if norwegian {
                                            "Åpne".to_string()
                                        } else {
                                            "Open".to_string()
                                        })
                                        .on_click(move |_, window, cx| {
                                            open_this.update(cx, |search, cx| {
                                                search.open_hit(&open_hit_btn, window, cx);
                                            });
                                        }),
                                ),
                        )
                        .child(
                            v_flex()
                                .id(("search-preview-lines", selected_index))
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p_2()
                                .gap_0p5()
                                .children(ctx_lines.into_iter().map(|(line_no, line_text)| {
                                    let is_match = focus_line == Some(line_no);
                                    let mut span = is_match
                                        .then(|| first_span(&line_text, &self.terms.body))
                                        .flatten();
                                    let text = if line_text.is_empty() {
                                        " ".to_string()
                                    } else if is_match
                                        && line_text.graphemes(true).nth(96).is_some()
                                    {
                                        windowed(&line_text, &mut span)
                                    } else {
                                        line_text
                                    };
                                    h_flex()
                                        .w_full()
                                        .px_2()
                                        .py_0p5()
                                        .gap_2()
                                        .rounded(px(4.))
                                        .when(is_match, |row| row.bg(theme.secondary))
                                        .child(
                                            div()
                                                .w(px(28.))
                                                .flex_shrink_0()
                                                .text_caption()
                                                .text_color(theme.muted_foreground)
                                                .child(format!("{line_no}")),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_label()
                                                .when(!is_match, |row| row.truncate())
                                                .text_color(if is_match {
                                                    theme.foreground
                                                } else {
                                                    theme.muted_foreground
                                                })
                                                .child(emphasize(text, span, mark)),
                                        )
                                })),
                        )
                });
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .child(
                        v_flex()
                            .id("project-search-results")
                            .role(Role::ListBox)
                            .aria_label(if norwegian {
                                "Søkeresultater"
                            } else {
                                "Search results"
                            })
                            .when(preview_pane.is_some(), |col| {
                                col.w(list_width).flex_shrink_0()
                            })
                            .when(preview_pane.is_none(), |col| col.w_full())
                            .track_scroll(&self.results_scroll)
                            .gap_0p5()
                            .children(results.iter().enumerate().map(|(ix, hit)| {
                                let name = hit
                                    .path
                                    .file_stem()
                                    .or_else(|| hit.path.file_name())
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let theme = cx.theme();
                                let selected = ix == selected_index;
                                let folder = std::path::Path::new(&hit.sample)
                                    .parent()
                                    .filter(|dir| {
                                        hit.first_line.is_some() && !dir.as_os_str().is_empty()
                                    })
                                    .map(|dir| dir.display().to_string());
                                ListItem::new(ix)
                                    .role(Role::ListBoxOption)
                                    .aria_selected(selected)
                                    .selected(selected)
                                    .accessibility_label(if hit.first_line.is_some() {
                                        format!(
                                            "{name}, {}, {} · {}",
                                            hit.count, hit.subtitle, hit.sample
                                        )
                                    } else {
                                        format!("{name}, {}, {}", hit.count, hit.sample)
                                    })
                                    .w_full()
                                    .flex_shrink_0()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(theme.radius)
                                    .child(
                                        v_flex()
                                            .w_full()
                                            .gap_0p5()
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(13.))
                                                            .truncate()
                                                            .text_color(theme.foreground)
                                                            .when(selected, |title| {
                                                                title.font_weight(
                                                                    FontWeight::SEMIBOLD,
                                                                )
                                                            })
                                                            .child(name),
                                                    )
                                                    .when_some(folder, |row, folder| {
                                                        row.child(
                                                            div()
                                                                .min_w_0()
                                                                .max_w(relative(0.45))
                                                                .truncate()
                                                                .text_caption()
                                                                .text_color(theme.muted_foreground)
                                                                .child(folder),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_caption()
                                                            .text_color(theme.muted_foreground)
                                                            .child(format!("{}", hit.count)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_label()
                                                    .text_color(theme.muted_foreground)
                                                    .truncate()
                                                    .child(emphasize(
                                                        hit.subtitle.clone(),
                                                        hit.span.clone(),
                                                        mark,
                                                    )),
                                            ),
                                    )
                                    .on_click({
                                        let this = this.clone();
                                        let hit = hit.clone();
                                        move |ev, window, cx| {
                                            this.update(cx, |search, cx| {
                                                if opens_result(ev) {
                                                    search.open_hit(&hit, window, cx);
                                                } else {
                                                    search.selected_index = ix;
                                                    search.query_input.update(cx, |input, cx| {
                                                        input.focus(window, cx)
                                                    });
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    })
                                    .into_any_element()
                            }))
                            .max_h(results_height)
                            .overflow_y_scroll(),
                    )
                    .when_some(preview_pane, |row, pane| row.child(pane))
            })
    }
}

/// Open the project-search dialog from anywhere with a workspace handle.
pub fn open_project_search(workspace: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    open_project_search_for(workspace, None, window, cx);
}

/// As [`open_project_search`], with the query field pre-filled.
pub fn open_project_search_for(
    workspace: Entity<Workspace>,
    query: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let query = query.map(str::to_owned);
    window.defer(cx, move |window, cx| {
        show_project_search(workspace, query, None, window, cx);
    });
}

pub fn open_project_search_saved(
    workspace: Entity<Workspace>,
    query: String,
    match_case: bool,
    sort: SearchSort,
    window: &mut Window,
    cx: &mut App,
) {
    window.defer(cx, move |window, cx| {
        show_project_search(workspace, Some(query), Some((match_case, sort)), window, cx);
    });
}

fn show_project_search(
    workspace: Entity<Workspace>,
    query: Option<String>,
    options: Option<(bool, SearchSort)>,
    window: &mut Window,
    cx: &mut App,
) {
    let search = cx.new(|cx| ProjectSearch::new(workspace.downgrade(), window, cx));
    if let Some((match_case, sort)) = options {
        search.update(cx, |search, _cx| {
            search.match_case = match_case;
            search.sort = sort;
        });
    }
    let input = search.read(cx).query_input.clone();
    let seeded = search.clone();
    let language = workspace.read(cx).language();
    window.open_dialog(cx, move |dialog, _window, cx| {
        dialog
            .named_dialog(
                language.text("Search vault contents", "Søk i hvelvets innhold"),
                DialogSize::Large,
                language,
                cx,
            )
            .overlay_closable(true)
            // PressEnter opens the hit; the dialog must not also restore its old focus.
            .on_ok(|_, _, _| false)
            .child(search.clone())
    });
    window.defer(cx, move |window, cx| {
        input.update(cx, |input, cx| {
            if let Some(query) = &query {
                input.set_value(query.clone(), window, cx);
            }
            input.focus(window, cx);
        });
        if query.is_some() {
            // set_value suppresses Change — run the search explicitly.
            seeded.update(cx, |search, cx| search.schedule_search(cx));
        }
    });
}

impl Drop for ProjectSearch {
    fn drop(&mut self) {
        self.cancellation.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::opens_result;
    use gpui_kit::{ClickEvent, MouseClickEvent, MouseUpEvent};

    #[test]
    fn search_shows_a_readable_match_without_hiding_literal_targets_or_code() {
        let line = "- [ ] See [[Harbour|Pier]]";
        assert_eq!(super::search_excerpt(&[line], "pier"), "See Pier");
        assert_eq!(super::search_excerpt(&[line], "Harbour"), line);
        assert_eq!(super::search_excerpt(&["```", line], "Pier"), line);
    }

    #[test]
    fn long_utf8_subtitles_retain_the_matched_graphemes_and_byte_range() {
        let line = format!(
            "{}Halyards {}",
            "ø🎧e\u{301} ".repeat(22),
            "aft ".repeat(40)
        );
        let terms = super::MatchTerms::new("path:Logbook halyards -deck", false);
        let mut hit = super::first_span(&line, &terms.body);
        let subtitle = super::windowed(&line, &mut hit);
        assert!(subtitle.starts_with('…') && subtitle.ends_with('…'));
        assert_eq!(&subtitle[hit.unwrap()], "Halyards");
        assert_eq!(super::first_span("Logbook deck", &terms.body), None);
        assert_eq!(
            super::first_span("Logbook/deck.md", &terms.path),
            Some(0..7)
        );
    }

    #[test]
    fn table_preview_keeps_line_numbers_and_preserves_source_for_replace_and_code() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let line = "| [[Port|Pier]] | Halyards |";
        std::fs::write(
            &path,
            format!("|Place|Sound|\n|---|---|\n{line}\n```\n{line}\n```"),
        )
        .unwrap();
        let hit = super::SearchHit {
            path,
            count: 2,
            first_line: Some(3),
            sample: String::new(),
            subtitle: String::new(),
            span: None,
        };
        let terms = super::MatchTerms::new("halyards", false);
        let preview = super::load_hit_context(&hit, &terms, false);
        assert_eq!(preview[1], (3, "Pier · Halyards".into()));
        assert_eq!(preview[3], (5, line.into()));
        assert_eq!(super::load_hit_context(&hit, &terms, true)[2].1, line);
        let hidden = super::MatchTerms::new("Port", false);
        assert_eq!(super::load_hit_context(&hit, &hidden, false)[1].1, line);
    }

    #[test]
    fn excerpts_respect_phrases_explicit_case_and_regex() {
        let line = "sail ON. Sail on.";
        let file = super::MatchTerms::new("file:deck", false);
        assert_eq!(file.path_span("deck/Deck.md"), Some(5..9));
        let terms = super::MatchTerms::new(r#"match-case:"Sail on""#, false);
        assert_eq!(super::first_span(line, &terms.body), Some(9..16));
        let terms = super::MatchTerms::new("ignore-case:/sail +on/", true);
        assert_eq!(super::first_span(line, &terms.body), Some(0..7));
    }

    #[test]
    fn preview_clicks_never_activate_but_double_click_and_keyboard_do() {
        let click = |click_count| {
            ClickEvent::Mouse(MouseClickEvent {
                up: MouseUpEvent {
                    click_count,
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        assert!(!opens_result(&click(1)));
        assert!(opens_result(&click(2)));
        assert!(opens_result(&ClickEvent::Keyboard(Default::default())));
    }
}
