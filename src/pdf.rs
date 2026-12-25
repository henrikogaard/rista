use crate::accessibility::Settled;
use crate::workspace_design::{find_count, Metrics, TypeScale as _};
use crate::{pdf_backend as backend, settings::Language};
use gpui_kit::{
    assets,
    base::ElementExt,
    component::{
        button::{Button, ButtonVariants},
        h_flex,
        input::{self, Input, InputEvent, InputState},
        v_flex, ActiveTheme, Disableable, Icon, Sizable,
    },
    prelude::FluentBuilder,
    *,
};
use std::{
    cell::Cell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};
use unicode_normalization::UnicodeNormalization;

type RasterKey = (usize, u32);

/// Space on each side of a page, and the widest a page gets at 100 %. A
/// page as wide as a large window is harder to read than one with margins.
const PAGE_MARGIN: f32 = 24.;
const PAGE_WIDTH: f32 = 880.;

/// How long typing rests before the search runs.
const SEARCH_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

fn visible_page_index(scroll: &UniformListScrollHandle, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let state = scroll.0.borrow();
    if let Some(deferred) = &state.deferred_scroll_to_item {
        return deferred.item_index.min(count - 1);
    }
    let Some(size) = state.last_item_size else {
        return 0;
    };
    let row_height = f32::from(size.contents.height) / count as f32;
    if row_height <= 0. || !row_height.is_finite() {
        return 0;
    }
    // Use the visible page's midpoint, not a fractional sliver of the preceding page.
    let inset = f32::from(size.item.height).min(row_height).max(0.) / 2.;
    ((((-f32::from(state.base_handle.offset().y)).max(0.) + inset) / row_height)
        .max(0.)
        .floor() as usize)
        .min(count - 1)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PdfTarget {
    pub file: String,
    pub page: usize,
    pub height: u32,
}

impl PdfTarget {
    pub fn parse(target: &str) -> Option<Self> {
        let target = target.split('|').next()?.trim();
        let (file, options) = target.split_once('#').unwrap_or((target, ""));
        if crate::file_preview::extension(Path::new(file)) != "pdf" || file.contains("://") {
            return None;
        }
        let mut result = Self {
            file: file.to_string(),
            page: 0,
            height: 400,
        };
        for option in options.split(['&', '#']) {
            if let Some((name, value)) = option.split_once('=') {
                if let Ok(value) = value.parse::<u32>() {
                    match name {
                        "page" => result.page = value.saturating_sub(1) as usize,
                        "height" => result.height = value.clamp(120, 1600),
                        _ => {}
                    }
                }
            }
        }
        Some(result)
    }

    pub fn resolve(
        &self,
        document: Option<&Path>,
        root: Option<&Path>,
        files: &[PathBuf],
    ) -> Option<PathBuf> {
        // A vault on a server may name its own files in full.
        let in_vault = root.is_some_and(|root| Path::new(&self.file).starts_with(root));
        if !in_vault && crate::native_path::names_a_server(&self.file) {
            return None;
        }
        if let Some(path) = document
            .and_then(Path::parent)
            .map(|parent| parent.join(&self.file))
            .filter(|path| path.is_file())
        {
            return Some(path);
        }
        if let Some(path) = root
            .map(|root| root.join(&self.file))
            .filter(|path| path.is_file())
        {
            return Some(path);
        }
        let name = Path::new(&self.file)
            .file_name()?
            .to_string_lossy()
            .nfc()
            .collect::<String>()
            .to_lowercase();
        files
            .iter()
            .find(|path| {
                path.file_name().is_some_and(|file| {
                    file.to_string_lossy()
                        .nfc()
                        .collect::<String>()
                        .to_lowercase()
                        == name
                })
            })
            .cloned()
    }
}

pub fn init(cx: &mut App) {
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    cx.bind_keys([KeyBinding::new(copy, input::Copy, Some("PdfViewer"))]);
}

pub struct PdfView {
    path: PathBuf,
    file_stamp: Option<(u64, std::time::SystemTime)>,
    language: Language,
    info: Option<backend::PdfInfo>,
    error: Option<backend::PdfError>,
    generation: u64,
    zoom: f32,
    width: f32,
    initial_page: usize,
    displayed_page: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    page_input: Entity<InputState>,
    search_input: Entity<InputState>,
    search_open: bool,
    search_busy: bool,
    search_results: backend::SearchResults,
    search_index: usize,
    search_epoch: u64,
    selected: Option<(usize, backend::Selection)>,
    selection_epoch: u64,
    drag: Option<(usize, [f64; 2])>,
    images: HashMap<RasterKey, Result<Arc<Image>, backend::PdfError>>,
    raster_tasks: HashMap<RasterKey, Task<()>>,
    load_task: Option<Task<()>>,
    search_task: Option<Task<()>>,
    search_delay: Option<Task<()>>,
    /// A query was typed and its search has not started yet.
    search_waiting: bool,
    selection_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PdfView {
    pub fn new(
        path: PathBuf,
        page: usize,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let page_input = cx.new(|cx| InputState::new(window, cx).placeholder("1"));
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(language.text("Find in PDF", "Finn i PDF"))
        });
        let subscriptions = vec![
            cx.subscribe_in(&page_input, window, |this, input, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    if let Ok(page) = input.read(cx).value().trim().parse::<usize>() {
                        this.jump(page.saturating_sub(1), cx);
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                        this.focus.focus(window, cx);
                    }
                }
            }),
            // Search while typing, once the typing rests. Return and the
            // arrows then step through what was found.
            cx.subscribe_in(&search_input, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_epoch = this.search_epoch.wrapping_add(1);
                    let epoch = this.search_epoch;
                    this.search_task = None;
                    this.search_results = backend::SearchResults::default();
                    this.search_busy = false;
                    this.search_waiting = !this.search_input.read(cx).value().trim().is_empty();
                    this.search_delay = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
                        smol::Timer::after(SEARCH_DELAY).await;
                        let _ = this.update(&mut *cx, |this, cx| {
                            if this.search_epoch == epoch {
                                this.search_waiting = false;
                                this.search(cx);
                                cx.notify();
                            }
                        });
                    }));
                    cx.notify();
                }
            }),
        ];
        let mut view = Self {
            path,
            file_stamp: None,
            language,
            info: None,
            error: None,
            generation: 0,
            zoom: 1.,
            width: 640.,
            initial_page: page,
            displayed_page: 0,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            page_input,
            search_input,
            search_open: false,
            search_busy: false,
            search_results: backend::SearchResults::default(),
            search_index: 0,
            search_epoch: 0,
            selected: None,
            selection_epoch: 0,
            drag: None,
            images: HashMap::new(),
            raster_tasks: HashMap::new(),
            load_task: None,
            search_task: None,
            search_delay: None,
            search_waiting: false,
            selection_task: None,
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view
    }

    pub fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language != language {
            self.language = language;
            self.search_input.update(cx, |input, cx| {
                input.set_placeholder(language.text("Find in PDF", "Finn i PDF"), window, cx)
            });
            cx.notify();
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.file_stamp = file_stamp(&self.path);
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.info = None;
        self.error = None;
        self.images.clear();
        self.raster_tasks.clear();
        self.search_task = None;
        self.selection_task = None;
        self.search_epoch = self.search_epoch.wrapping_add(1);
        self.selection_epoch = self.selection_epoch.wrapping_add(1);
        self.search_busy = false;
        self.search_results = backend::SearchResults::default();
        self.selected = None;
        self.drag = None;
        let response = backend::inspect(self.path.clone());
        self.load_task = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = response
                .recv()
                .await
                .unwrap_or(Err(backend::PdfError::Unavailable));
            let _ = this.update(&mut *cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(info) => {
                        this.info = Some(info);
                        this.jump(this.initial_page, cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn set_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            self.reload(cx);
        }
    }

    pub fn check_external(&mut self, cx: &mut Context<Self>) {
        if file_stamp(&self.path) != self.file_stamp {
            self.reload(cx);
        }
    }

    pub fn jump(&mut self, page: usize, cx: &mut Context<Self>) {
        self.initial_page = page;
        if let Some(info) = &self.info {
            self.scroll.scroll_to_item_strict(
                page.min(info.pages.len().saturating_sub(1)),
                ScrollStrategy::Top,
            );
        }
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let count = self.info.as_ref().map_or(0, |info| info.pages.len());
        let page = visible_page_index(&self.scroll, count);
        self.zoom = zoom.clamp(0.5, 3.);
        self.jump(page, cx);
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = true;
        let input = self.search_input.clone();
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx))
        });
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().trim().to_string();
        if query.is_empty() || self.info.is_none() {
            return;
        }
        self.search_epoch = self.search_epoch.wrapping_add(1);
        let epoch = self.search_epoch;
        self.search_waiting = false;
        self.search_busy = true;
        self.selected = None;
        let response = backend::search(self.path.clone(), query);
        self.search_task = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = response
                .recv()
                .await
                .unwrap_or(Err(backend::PdfError::Unavailable));
            let _ = this.update(&mut *cx, |this, cx| {
                if this.search_epoch != epoch {
                    return;
                }
                this.search_busy = false;
                match result {
                    Ok(results) => {
                        this.search_results = results;
                        this.search_index = 0;
                        this.go_to_match(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Return in the field: the next match, or the search itself when the
    /// typing has not rested long enough for it to have run.
    fn step_search(&mut self, previous: bool, cx: &mut Context<Self>) {
        let count = self.search_results.matches.len();
        if count == 0 {
            if !self.search_busy {
                self.search_waiting = false;
                self.search(cx);
            }
            return;
        }
        self.search_index = if previous {
            (self.search_index + count - 1) % count
        } else {
            (self.search_index + 1) % count
        };
        self.go_to_match(cx);
        cx.notify();
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Width of a page on screen at the current zoom.
    fn page_width(&self) -> f32 {
        (self.width - PAGE_MARGIN * 2.).clamp(80., PAGE_WIDTH) * self.zoom
    }

    fn go_to_match(&mut self, cx: &mut Context<Self>) {
        if let Some(found) = self.search_results.matches.get(self.search_index) {
            self.jump(found.page, cx);
        }
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if self.info.as_ref().is_some_and(|info| info.can_copy) {
            if let Some((_, selection)) = &self.selected {
                if !selection.text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(selection.text.clone()));
                }
            }
        }
    }

    fn select(&mut self, page: usize, from: [f64; 2], to: [f64; 2], cx: &mut Context<Self>) {
        self.selection_epoch = self.selection_epoch.wrapping_add(1);
        let epoch = self.selection_epoch;
        let response = backend::select(self.path.clone(), page, from, to);
        self.selection_task = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = response
                .recv()
                .await
                .unwrap_or(Err(backend::PdfError::Unavailable));
            let _ = this.update(&mut *cx, |this, cx| {
                if this.selection_epoch != epoch {
                    return;
                }
                match result {
                    Ok(selection) => this.selected = Some((page, selection)),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn request_page(&mut self, page: usize, width: u32, cx: &mut Context<Self>) {
        let key = (page, width);
        if self.images.contains_key(&key)
            || self.raster_tasks.contains_key(&key)
            || self.raster_tasks.len() >= 8
        {
            return;
        }
        let generation = self.generation;
        let response = backend::render_page(self.path.clone(), page, width);
        let task = cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let result = response
                .recv()
                .await
                .unwrap_or(Err(backend::PdfError::Unavailable));
            let _ = this.update(&mut *cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.raster_tasks.remove(&key);
                if this.images.len() >= 8 {
                    let count = this.info.as_ref().map_or(0, |info| info.pages.len());
                    let current = visible_page_index(&this.scroll, count);
                    if let Some(farthest) = this
                        .images
                        .keys()
                        .max_by_key(|(page, _)| page.abs_diff(current))
                        .copied()
                    {
                        this.images.remove(&farthest);
                    }
                }
                this.images.insert(
                    key,
                    result.map(|image| Arc::new(Image::from_bytes(ImageFormat::Png, image.png))),
                );
                cx.notify();
            });
        });
        self.raster_tasks.insert(key, task);
    }

    fn render_page(
        &mut self,
        page: usize,
        row_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dimensions = self.info.as_ref().unwrap().pages[page];
        let width = self.page_width();
        let height = width * (dimensions.height / dimensions.width) as f32;
        let raster_width = (width * window.scale_factor()).round().clamp(64., 2048.) as u32;
        self.request_page(page, raster_width, cx);
        let image = self.images.get(&(page, raster_width)).cloned();
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        // PDF paper stays light even when the chrome uses a dark theme.
        let highlight = Hsla {
            l: cx.theme().selection.l.min(0.5),
            a: 0.3,
            ..cx.theme().selection
        };
        let rectangles = self
            .selected
            .as_ref()
            .filter(|(p, _)| *p == page)
            .map(|(_, s)| s.rects.clone())
            .or_else(|| {
                self.search_results
                    .matches
                    .get(self.search_index)
                    .filter(|m| m.page == page)
                    .map(|m| m.rects.clone())
            })
            .unwrap_or_default();
        let content = div()
            .id(("pdf-page", page))
            .relative()
            .w(px(width))
            .h(px(height))
            .on_prepaint({
                let bounds = bounds.clone();
                move |rect, _, _| bounds.set(rect)
            })
            .on_mouse_down(MouseButton::Left, {
                let bounds = bounds.clone();
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.selection_task = None;
                    this.selection_epoch = this.selection_epoch.wrapping_add(1);
                    this.selected = None;
                    this.drag = Some((page, normalized(event.position, bounds.get())));
                    cx.stop_propagation();
                    cx.notify();
                })
            })
            .on_mouse_up(MouseButton::Left, {
                let bounds = bounds.clone();
                cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                    if let Some((start_page, start)) = this.drag.take() {
                        if start_page == page {
                            this.select(page, start, normalized(event.position, bounds.get()), cx);
                        }
                    }
                    cx.stop_propagation();
                })
            })
            .on_mouse_move({
                let bounds = bounds.clone();
                cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        if let Some((start_page, start)) = this.drag {
                            if start_page == page {
                                this.select(
                                    page,
                                    start,
                                    normalized(event.position, bounds.get()),
                                    cx,
                                );
                            }
                        }
                    }
                })
            })
            .cursor_text()
            .child(match image {
                Some(Ok(image)) => img(image).size_full().into_any_element(),
                Some(Err(error)) => div()
                    .p_4()
                    .child(error_message(error, self.language))
                    .into_any_element(),
                None => div()
                    .p_4()
                    .child(self.language.text("Loading page…", "Laster side…"))
                    .into_any_element(),
            })
            .children(rectangles.into_iter().map(|rect| {
                div()
                    .absolute()
                    .left(px(rect.x as f32 * width))
                    .top(px(rect.y as f32 * height))
                    .w(px(rect.width as f32 * width))
                    .h(px(rect.height as f32 * height))
                    .bg(highlight)
            }));
        v_flex()
            .w_full()
            .h(px(row_height))
            .items_center()
            .pt_2()
            .gap(px(4.))
            // The edge keeps white paper apart from a light theme around it.
            .child(
                div()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(content),
            )
            .child(
                div()
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{}", page + 1)),
            )
            .into_any_element()
    }
}

impl Focusable for PdfView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.language;
        let count = self.info.as_ref().map(|info| info.pages.len()).unwrap_or(0);
        let current = visible_page_index(&self.scroll, count);
        if self.displayed_page != current {
            self.displayed_page = current;
            self.page_input.update(cx, |input, cx| {
                input.set_placeholder((current + 1).to_string(), window, cx)
            });
        }
        let ui = Metrics::get(cx);
        let muted = cx.theme().muted_foreground;
        let group = || h_flex().flex_none().items_center().gap(px(4.));
        let pages = group()
            .child(
                ui.tool(
                    "pdf-prev",
                    assets::IconName::ChevronLeft,
                    language.text("Previous page", "Forrige side"),
                )
                .disabled(current == 0)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.jump(current.saturating_sub(1), cx)),
                ),
            )
            .child(
                div().w(px(44.)).child(
                    Input::new(&self.page_input)
                        .small()
                        .aria_label(language.text("Go to page", "Gå til side")),
                ),
            )
            .child(
                div()
                    .text_label()
                    .text_color(muted)
                    .child(language.pick(format!("of {count}"), format!("av {count}"))),
            )
            .child(
                ui.tool(
                    "pdf-next",
                    assets::IconName::ChevronRight,
                    language.text("Next page", "Neste side"),
                )
                .disabled(current + 1 >= count)
                .on_click(cx.listener(move |this, _, _, cx| this.jump(current + 1, cx))),
            );
        let zoom = group()
            .child(
                ui.tool(
                    "pdf-zoom-out",
                    assets::IconName::ZoomOut,
                    language.text("Zoom out", "Zoom ut"),
                )
                .disabled(self.zoom <= 0.5)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_zoom(this.zoom / 1.25, cx);
                })),
            )
            .child(
                Button::new("pdf-fit")
                    .ghost()
                    .small()
                    .min_h(ui.target)
                    .min_w(px(48.))
                    .label(format!("{}%", (self.zoom * 100.).round() as u32))
                    .tooltip(language.text("Back to 100 %", "Tilbake til 100 %"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_zoom(1., cx);
                    })),
            )
            .child(
                ui.tool(
                    "pdf-zoom-in",
                    assets::IconName::ZoomIn,
                    language.text("Zoom in", "Zoom inn"),
                )
                .disabled(self.zoom >= 3.)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_zoom(this.zoom * 1.25, cx);
                })),
            );
        let result_count = self.search_results.matches.len();
        let found = if self.search_busy || self.search_waiting {
            language.text("Searching…", "Søker…").to_owned()
        } else {
            let mut found = find_count(
                (result_count > 0).then_some(self.search_index),
                result_count,
                self.search_input.read(cx).value().trim().is_empty(),
                language,
            );
            if self.search_results.truncated {
                found.push('+');
            }
            found
        };
        // Find takes the place of the two tools it would sit beside, in the
        // same row, so opening it moves nothing.
        let tools = if self.search_open {
            group()
                .id("pdf-find-field")
                .capture_action::<input::Escape>(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_search(window, cx);
                }))
                .capture_action::<input::Enter>(cx.listener(
                    |this, action: &input::Enter, _, cx| {
                        cx.stop_propagation();
                        this.step_search(action.shift, cx);
                    },
                ))
                .child(
                    div().w(px(220.)).max_w_full().child(
                        Input::new(&self.search_input)
                            .small()
                            .prefix(
                                Icon::new(assets::IconName::Search)
                                    .size_3p5()
                                    .text_color(muted),
                            )
                            .suffix(
                                div()
                                    .flex_none()
                                    .text_caption()
                                    .text_color(muted)
                                    .child(found.clone()),
                            )
                            .aria_label(language.text("Find in PDF", "Finn i PDF")),
                    ),
                )
                .child(Settled::new("pdf-find-said", found))
                .child(
                    ui.tool(
                        "pdf-search-prev",
                        assets::IconName::ChevronUp,
                        language.text("Previous match (⇧↩)", "Forrige treff (⇧↩)"),
                    )
                    .disabled(result_count == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.step_search(true, cx))),
                )
                .child(
                    ui.tool(
                        "pdf-search-next",
                        assets::IconName::ChevronDown,
                        language.text("Next match (↩)", "Neste treff (↩)"),
                    )
                    .disabled(result_count == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.step_search(false, cx))),
                )
                .child(
                    ui.tool(
                        "pdf-search-close",
                        assets::IconName::Close,
                        language.text("Close Find (Esc)", "Lukk søk (Esc)"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))),
                )
                .into_any_element()
        } else {
            group()
                .child(
                    ui.tool(
                        "pdf-find",
                        assets::IconName::Search,
                        language.text("Find in PDF", "Finn i PDF"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.focus_search(window, cx))),
                )
                .child(
                    ui.tool(
                        "pdf-copy",
                        assets::IconName::Copy,
                        language.text("Copy the selected text", "Kopier den merkede teksten"),
                    )
                    .disabled(
                        self.selected
                            .as_ref()
                            .is_none_or(|(_, s)| s.text.is_empty()),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                )
                .into_any_element()
        };
        let toolbar = ui
            .page_header()
            .child(pages)
            .child(group().gap(ui.gap).child(zoom).child(tools));
        let view = cx.entity();
        let max_ratio = self
            .info
            .as_ref()
            .map(|info| {
                info.pages
                    .iter()
                    .map(|s| s.height / s.width)
                    .fold(1.0, f64::max)
            })
            .unwrap_or(1.);
        let row_height = self.page_width() * max_ratio as f32 + 36.;
        let name = self.path.file_name().unwrap_or_default();
        v_flex()
            .id("pdf")
            .role(Role::Group)
            .aria_label(name.to_string_lossy().into_owned())
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("PdfViewer")
            .on_action(
                cx.listener(|this, _: &input::Search, window, cx| this.focus_search(window, cx)),
            )
            .on_action(cx.listener(|this, _: &input::Copy, _, cx| this.copy(cx)))
            .child(toolbar)
            .when_some(self.error, |column, error| {
                column.child(
                    v_flex()
                        .p_2()
                        .gap_2()
                        .text_label()
                        .child(error_message(error, language))
                        .child(
                            Button::new("pdf-open-external")
                                .ghost()
                                .small()
                                .label(language.text("Open in default app", "Åpne i standardappen"))
                                .on_click({
                                    let path = self.path.clone();
                                    move |_, _, cx| {
                                        crate::native_path::open_in_default_app(&path, cx)
                                    }
                                }),
                        ),
                )
            })
            .when(self.info.is_none() && self.error.is_none(), |column| {
                column.child(
                    div()
                        .p_4()
                        .child(language.text("Opening PDF…", "Åpner PDF…")),
                )
            })
            .child(
                div()
                    .id("pdf-pages-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_x_scroll()
                    .on_prepaint({
                        let view = cx.entity();
                        move |bounds, window, cx| {
                            let width = f32::from(bounds.size.width);
                            if width > 0. && (view.read(cx).width - width).abs() > 1. {
                                let view = view.clone();
                                window.defer(cx, move |_, cx| {
                                    view.update(cx, |this, cx| {
                                        let page =
                                            this.info.as_ref().map_or(this.initial_page, |info| {
                                                visible_page_index(&this.scroll, info.pages.len())
                                            });
                                        this.width = width;
                                        this.jump(page, cx);
                                    })
                                });
                            }
                        }
                    })
                    .child(
                        uniform_list("pdf-pages", count, move |range, window, cx| {
                            view.update(cx, |this, cx| {
                                range
                                    .map(|page| this.render_page(page, row_height, window, cx))
                                    .collect::<Vec<_>>()
                            })
                        })
                        .h_full()
                        .w(px(self.width.max(self.page_width() + PAGE_MARGIN * 2.)))
                        .track_scroll(&self.scroll),
                    ),
            )
    }
}

fn normalized(point: Point<Pixels>, bounds: Bounds<Pixels>) -> [f64; 2] {
    [
        ((point.x - bounds.origin.x) / bounds.size.width.max(px(1.))).clamp(0., 1.) as f64,
        ((point.y - bounds.origin.y) / bounds.size.height.max(px(1.))).clamp(0., 1.) as f64,
    ]
}

fn file_stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

fn error_message(error: backend::PdfError, language: Language) -> &'static str {
    use backend::PdfError::*;
    match error {
        Unavailable => language.text(
            "Could not read this PDF. Check that the file is available.",
            "Kunne ikke lese PDF-filen. Kontroller at filen er tilgjengelig.",
        ),
        Invalid => language.text(
            "This PDF could not be opened.",
            "Denne PDF-filen kunne ikke åpnes.",
        ),
        Locked => language.text(
            "This PDF requires a password. Open it in your default PDF app.",
            "Denne PDF-filen krever passord. Åpne den i standardappen for PDF.",
        ),
        TooLarge => language.text(
            "This PDF exceeds the viewer’s size limit.",
            "Denne PDF-filen overskrider størrelsesgrensen for visning.",
        ),
        PageMissing => language.text(
            "This page is unavailable.",
            "Denne siden er ikke tilgjengelig.",
        ),
        CopyDenied => language.text(
            "Copying is not permitted by this PDF.",
            "Denne PDF-filen tillater ikke kopiering.",
        ),
        Unsupported => language.text(
            "In-app PDF viewing is currently available on macOS.",
            "PDF-visning i appen er foreløpig tilgjengelig på macOS.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::PdfTarget;

    #[test]
    fn pdf_page_index_uses_uniform_content_offset_after_layout() {
        use super::visible_page_index;
        use gpui_kit::{point, px, ScrollStrategy, UniformListScrollHandle};
        let scroll = UniformListScrollHandle::new();
        assert_eq!(visible_page_index(&scroll, 0), 0);
        scroll.0.borrow_mut().last_item_size = Some(Default::default());
        scroll
            .0
            .borrow_mut()
            .last_item_size
            .as_mut()
            .unwrap()
            .contents
            .height = px(2500.);
        scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-530.)));
        assert_eq!(visible_page_index(&scroll, 5), 1);
        scroll.scroll_to_item_strict(3, ScrollStrategy::Top);
        assert_eq!(visible_page_index(&scroll, 5), 3);
        scroll.0.borrow_mut().deferred_scroll_to_item = None;
        scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-1500.)));
        assert_eq!(visible_page_index(&scroll, 5), 3);
        scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-9999.)));
        assert_eq!(visible_page_index(&scroll, 5), 4);
        scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(12.)));
        assert_eq!(visible_page_index(&scroll, 5), 0);
    }

    #[test]
    fn pdf_page_index_preserves_fractional_and_bottom_clamped_targets() {
        use super::visible_page_index;
        use gpui_kit::{point, px, UniformListScrollHandle};

        let scroll = UniformListScrollHandle::new();
        for row_height in [(1324_f32 - 24.) * (792_f32 / 612.) + 32., 890.] {
            {
                let mut state = scroll.0.borrow_mut();
                let size = state.last_item_size.get_or_insert_with(Default::default);
                size.contents.height = px(row_height * 5.);
                size.item.height = px(940.);
                // A strict jump is clamped when the last page is shorter than the viewport.
                let offset = (row_height * 4.).min(row_height * 5. - 940.);
                state.base_handle.set_offset(point(px(0.), px(-offset)));
            }
            assert_eq!(visible_page_index(&scroll, 5), 4);
        }
    }

    #[test]
    fn pdf_targets_keep_local_names_and_parse_bounded_options() {
        assert_eq!(
            PdfTarget::parse("folder/Årsrapport.PDF#page=3&height=400|Alias"),
            Some(PdfTarget {
                file: "folder/Årsrapport.PDF".into(),
                page: 2,
                height: 400,
            })
        );
        let target = PdfTarget::parse("file.pdf#page=0#height=99999").unwrap();
        assert_eq!((target.page, target.height), (0, 1600));
        assert_eq!(PdfTarget::parse("file.pdf#page=wrong").unwrap().page, 0);
        assert!(PdfTarget::parse("note.md#page=3").is_none());
        assert!(PdfTarget::parse("https://example.com/file.pdf").is_none());
    }

    #[test]
    fn pdf_basename_resolution_matches_canonically_equivalent_unicode() {
        let path = std::path::PathBuf::from("/vault/Assets/Bla\u{30a} rapport.pdf");
        let target = PdfTarget::parse("BLÅ RAPPORT.PDF#page=2").unwrap();
        assert_eq!(
            target.resolve(None, None, std::slice::from_ref(&path)),
            Some(path)
        );
    }

    #[test]
    fn pdf_resolution_prefers_note_relative_then_vault_path() {
        let root = std::env::temp_dir().join(format!("rista-pdf-resolve-{}", std::process::id()));
        std::fs::create_dir_all(root.join("notes")).unwrap();
        let local = root.join("notes/report.pdf");
        let at_root = root.join("report.pdf");
        std::fs::write(&local, b"local").unwrap();
        std::fs::write(&at_root, b"root").unwrap();
        let target = PdfTarget::parse("report.pdf#page=2").unwrap();
        let doc = root.join("notes/Note.md");
        assert_eq!(
            target.resolve(Some(&doc), Some(&root), std::slice::from_ref(&at_root)),
            Some(local.clone())
        );
        std::fs::remove_file(&local).unwrap();
        assert_eq!(
            target.resolve(Some(&doc), Some(&root), &[]),
            Some(at_root.clone())
        );
        // This machine answers as a server, where an administrator can reach it.
        #[cfg(windows)]
        {
            let local = at_root.canonicalize().unwrap();
            let local = local.to_str().unwrap().trim_start_matches(r"\\?\");
            let shared = format!("//localhost/{}", local.replacen(':', "$", 1));
            let target = PdfTarget::parse(&shared).unwrap();
            assert_eq!(target.resolve(Some(&doc), Some(&root), &[]), None);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
