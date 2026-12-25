//! A picture opened as a file: the whole of it in the pane, zoomed, or at
//! its own size, with the other pictures in its folder one step away.

use super::*;

/// Zoom stops, as multiples of the picture's own size.
const STOPS: &[f32] = &[
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1., 1.5, 2., 3., 4., 6., 8.,
];

/// The room left around a picture that fits its pane.
const MARGIN: f32 = 24.;

/// How one open picture is shown.
#[derive(Clone, Default)]
pub(super) struct Shown {
    /// Width and height in the picture's own pixels, when they can be read.
    size: Option<(f32, f32)>,
    /// A drawing scales without loss; a photo does not.
    vector: bool,
    /// `None` shows the whole picture; otherwise a multiple of its size.
    zoom: Option<f32>,
    /// The room this picture has in its pane, measured when it is laid
    /// out. Each tab has its own: two can be open side by side, and both
    /// can show the same picture.
    room: Rc<std::cell::Cell<Size<Pixels>>>,
}

impl Shown {
    fn read(path: &Path) -> Self {
        let vector = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
        Self {
            size: natural_size(path, vector),
            vector,
            ..Self::default()
        }
    }
}

fn natural_size(path: &Path, vector: bool) -> Option<(f32, f32)> {
    let (width, height) = if vector {
        // The size is all that is read: nothing the drawing links to loads.
        let options = resvg::usvg::Options {
            image_href_resolver: resvg::usvg::ImageHrefResolver {
                resolve_string: Box::new(|_, _| None),
                ..Default::default()
            },
            ..Default::default()
        };
        let size = resvg::usvg::Tree::from_data(&std::fs::read(path).ok()?, &options)
            .ok()?
            .size();
        (size.width(), size.height())
    } else {
        let (width, height) = image::image_dimensions(path).ok()?;
        (width as f32, height as f32)
    };
    (width >= 1. && height >= 1.).then_some((width, height))
}

/// The scale that shows the whole picture in `room`. A photo is not blown
/// up past its own size; a drawing may be.
fn fit_scale(size: (f32, f32), room: (f32, f32), vector: bool) -> Option<f32> {
    let scale = (room.0 / size.0).min(room.1 / size.1);
    (scale.is_finite() && scale > 0.).then(|| if vector { scale } else { scale.min(1.) })
}

/// The next stop above or below `scale`, or none when there is no stop
/// that way: a tiny drawing can fit at more than the largest stop, and a
/// huge photo at less than the smallest.
fn next_stop(scale: f32, larger: bool) -> Option<f32> {
    if larger {
        STOPS.iter().copied().find(|stop| *stop > scale * 1.01)
    } else {
        STOPS
            .iter()
            .rev()
            .copied()
            .find(|stop| *stop < scale * 0.99)
    }
}

/// The pictures in `folder`, in the order a reader lists them by name.
fn pictures_in(folder: &Path) -> Vec<PathBuf> {
    let mut pictures: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            crate::vault::is_image_file(path)
                && path.is_file()
                && path
                    .file_name()
                    .is_some_and(|name| !name.to_string_lossy().starts_with('.'))
        })
        .collect();
    pictures.sort_by_cached_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    });
    pictures
}

/// The picture `steps` away from `current` in `pictures`. The ends do not
/// wrap round.
fn neighbour(pictures: &[PathBuf], current: &Path, steps: isize) -> Option<PathBuf> {
    let here = pictures.iter().position(|path| path == current)?;
    pictures.get(here.checked_add_signed(steps)?).cloned()
}

fn percent(scale: f32) -> String {
    format!("{:.0} %", scale * 100.)
}

impl Workspace {
    /// The pictures in the folder of `path`, read once and again after the
    /// folder changes.
    fn picture_strip(&self, path: &Path) -> Vec<PathBuf> {
        let Some(folder) = path.parent() else {
            return Vec::new();
        };
        let mut strip = self.image_strip.borrow_mut();
        match strip.as_ref() {
            Some((known, pictures)) if known == folder => pictures.clone(),
            _ => {
                let pictures = pictures_in(folder);
                *strip = Some((folder.to_path_buf(), pictures.clone()));
                pictures
            }
        }
    }

    /// How the picture in this tab is shown. It is kept for the tab and
    /// not for the file, so the same picture open in two panes is measured
    /// and zoomed in each.
    fn shown_picture(&self, doc: &Entity<Document>, cx: &App) -> Shown {
        self.image_views
            .borrow_mut()
            .entry(doc.entity_id())
            .or_insert_with(|| Shown::read(&doc.read(cx).path))
            .clone()
    }

    /// The scale a picture has when it shows whole in the pane.
    fn picture_fit(shown: &Shown) -> Option<f32> {
        let room = shown.room.get();
        fit_scale(
            shown.size?,
            (
                f32::from(room.width) - 2. * MARGIN,
                f32::from(room.height) - 2. * MARGIN,
            ),
            shown.vector,
        )
    }

    /// Files changed on disk: the folder is listed again, a picture that
    /// was rewritten gets its size read again, and closed ones are let go.
    pub(super) fn pictures_changed(&mut self, changed: Option<&[PathBuf]>, cx: &App) {
        self.image_strip.borrow_mut().take();
        let open: HashMap<EntityId, PathBuf> = self
            .docs
            .iter()
            .map(|open| (open.entity.entity_id(), open.entity.read(cx).path.clone()))
            .collect();
        self.image_views.borrow_mut().retain(|tab, view| {
            let Some(path) = open.get(tab) else {
                return false;
            };
            if changed.is_none_or(|changed| changed.contains(path)) {
                view.size = natural_size(path, view.vector);
            }
            true
        });
    }

    /// The tab in view, when it shows a picture.
    fn picture_in_view(&self, cx: &App) -> Option<Entity<Document>> {
        if self.folder.is_some() || self.graph.is_some() {
            return None;
        }
        let doc = self.active_doc()?;
        doc.read(cx).is_image.then(|| doc.clone())
    }

    /// Zoom the picture in view. `None` shows it whole again. Says whether
    /// there was a picture to zoom.
    pub(super) fn zoom_picture(&mut self, to: PictureZoom, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.picture_in_view(cx) else {
            return false;
        };
        let shown = self.shown_picture(&doc, cx);
        let zoom = match to {
            PictureZoom::Fit => None,
            PictureZoom::Actual => shown.size.map(|_| 1.),
            // With no stop that way the picture stays as it is.
            PictureZoom::Step(larger) => match shown.zoom.or_else(|| Self::picture_fit(&shown)) {
                Some(scale) => match next_stop(scale, larger) {
                    Some(stop) => Some(stop),
                    None => return true,
                },
                None => None,
            },
        };
        if let Some(view) = self.image_views.borrow_mut().get_mut(&doc.entity_id()) {
            view.zoom = zoom;
        }
        cx.notify();
        true
    }

    /// Show the picture before or after this one in its folder, in the
    /// same tab.
    fn step_picture(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(doc), Some(ix)) = (self.picture_in_view(cx), self.active) else {
            return;
        };
        let path = doc.read(cx).path.clone();
        // The folder is read again here: the list on screen may be stale.
        self.image_strip.borrow_mut().take();
        let Some(next) = neighbour(&self.picture_strip(&path), &path, steps) else {
            cx.notify();
            return;
        };
        // A pinned tab keeps its picture; the next one opens beside it.
        let preview = self.docs[ix].preview;
        self.replace_tab = (!self.is_pinned(&path)).then_some(ix);
        // The next picture may be open in another tab already. The step
        // still shows it here: going to that tab would leave this one as it
        // is and move the reader somewhere else.
        let here = self.replace_tab.is_some();
        self.open_document_impl(next, here, preview, window, cx);
        self.replace_tab = None;
    }

    pub(super) fn render_image_view(
        &self,
        doc: &Entity<Document>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let ui = Metrics::get(cx);
        let path = doc.read(cx).path.clone();
        let shown = self.shown_picture(doc, cx);
        let fit = Self::picture_fit(&shown);
        let scale = shown.zoom.or(fit);
        let pictures = self.picture_strip(&path);
        let place = pictures.iter().position(|picture| *picture == path);
        let caption = {
            let name = doc.read(cx).file_name();
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let kb = bytes as f64 / 1024.;
            let kb = if kb >= 1024. {
                format!("{:.1} MB", kb / 1024.)
            } else if bytes < 1024 {
                format!("{bytes} B")
            } else {
                format!("{} KB", kb.round() as u64)
            };
            match shown.size {
                Some((width, height)) => format!("{name} · {width:.0} × {height:.0} · {kb}"),
                None => format!("{name} · {kb}"),
            }
        };
        let source = gpui::ImageSource::from(path.clone());
        let room = shown.room.clone();
        let measure = canvas(
            move |bounds, window, _| {
                // The percentage and the zoom steps start from the room
                // the picture has, known once it has been laid out.
                if room.replace(bounds.size) != bounds.size {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let picture = match (shown.zoom, shown.size) {
            (Some(zoom), Some((width, height))) => div()
                .id("picture")
                .size_full()
                .overflow_scroll()
                .child(
                    // Smaller than the pane it sits in the middle; larger,
                    // it scrolls from its top left corner.
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w_full()
                        .min_h_full()
                        .w(px(width * zoom + 2. * MARGIN))
                        .h(px(height * zoom + 2. * MARGIN))
                        .child(
                            img(source)
                                .flex_none()
                                .w(px(width * zoom))
                                .h(px(height * zoom)),
                        ),
                )
                .into_any_element(),
            (_, size) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(MARGIN))
                .child(
                    img(source)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain)
                        // A photo stops growing at its own size.
                        .when_some(
                            size.filter(|_| !shown.vector),
                            |picture, (width, height)| picture.max_w(px(width)).max_h(px(height)),
                        ),
                )
                .into_any_element(),
        };
        let step = |id: &'static str, icon: assets::IconName, label: &'static str, steps: isize| {
            ui.tool(id, icon, label)
                .disabled(neighbour(&pictures, &path, steps).is_none())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.step_picture(steps, window, cx);
                }))
        };
        let zoom = |id: &'static str,
                    icon: assets::IconName,
                    label: &'static str,
                    to: PictureZoom,
                    off: bool| {
            ui.tool(id, icon, label)
                .disabled(off)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.zoom_picture(to, cx);
                }))
        };
        let no_size = shown.size.is_none();
        let no_stop = |larger: bool| scale.is_none_or(|scale| next_stop(scale, larger).is_none());
        let size: SharedString = match (shown.zoom, scale) {
            (_, Some(scale)) => percent(scale).into(),
            _ => self.tr("Fit", "Tilpasset").into(),
        };
        let controls = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .text_caption()
            .text_color(muted)
            .child(
                h_flex()
                    .flex_none()
                    .gap_0p5()
                    .items_center()
                    .child(step(
                        "picture-previous",
                        assets::IconName::ChevronLeft,
                        self.tr("Previous picture in this folder", "Forrige bilde i mappen"),
                        -1,
                    ))
                    .child(step(
                        "picture-next",
                        assets::IconName::ChevronRight,
                        self.tr("Next picture in this folder", "Neste bilde i mappen"),
                        1,
                    ))
                    .when_some(place.filter(|_| pictures.len() > 1), |row, place| {
                        row.child(div().pl_1().child(format!(
                            "{} {} {}",
                            place + 1,
                            self.tr("of", "av"),
                            pictures.len()
                        )))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_center()
                    .child(caption),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_0p5()
                    .items_center()
                    .child(zoom(
                        "picture-smaller",
                        assets::IconName::ZoomOut,
                        self.tr("Zoom out", "Zoom ut"),
                        PictureZoom::Step(false),
                        no_size || no_stop(false),
                    ))
                    .child(
                        div()
                            .id("picture-scale")
                            .role(Role::Label)
                            .aria_value(size.clone())
                            .min_w(px(44.))
                            .text_center()
                            .child(size),
                    )
                    .child(zoom(
                        "picture-larger",
                        assets::IconName::ZoomIn,
                        self.tr("Zoom in", "Zoom inn"),
                        PictureZoom::Step(true),
                        no_size || no_stop(true),
                    ))
                    .child(zoom(
                        "picture-fit",
                        assets::IconName::Maximize,
                        self.tr("Fit the pane", "Tilpass ruten"),
                        PictureZoom::Fit,
                        shown.zoom.is_none(),
                    ))
                    .child(
                        Button::new("picture-actual")
                            .ghost()
                            .xsmall()
                            .label("1:1")
                            .named_icon(self.tr("Actual size", "Faktisk størrelse"))
                            .disabled(no_size || shown.zoom == Some(1.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.zoom_picture(PictureZoom::Actual, cx);
                            })),
                    ),
            );
        v_flex()
            .size_full()
            .overflow_hidden()
            .when_some(self.render_document_header(None, doc, cx), |this, crumb| {
                this.child(crumb)
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(measure)
                    .child(picture),
            )
            .child(controls)
    }
}

/// What a zoom control asks for.
#[derive(Clone, Copy)]
pub(super) enum PictureZoom {
    /// The whole picture in the pane.
    Fit,
    /// One pixel of the picture to one point of the screen.
    Actual,
    /// The next stop: larger when true.
    Step(bool),
}

#[cfg(test)]
mod tests {
    use super::{fit_scale, neighbour, next_stop, pictures_in, STOPS};
    use std::path::PathBuf;

    #[test]
    fn a_photo_fits_without_growing_and_a_drawing_fills_the_room() {
        // A wide photo in a narrower room shrinks to the width.
        assert_eq!(fit_scale((2000., 1000.), (500., 800.), false), Some(0.25));
        // A small photo keeps its own size; a drawing of the same size grows.
        assert_eq!(fit_scale((100., 50.), (500., 800.), false), Some(1.));
        assert_eq!(fit_scale((100., 50.), (500., 800.), true), Some(5.));
        // Before the pane has been measured there is no scale to name.
        assert_eq!(fit_scale((100., 50.), (-48., -48.), false), None);
        assert_eq!(fit_scale((100., 50.), (0., 0.), true), None);
    }

    #[test]
    fn zoom_moves_to_the_next_stop_and_never_the_wrong_way() {
        assert_eq!(next_stop(0.43, true), Some(0.5));
        assert_eq!(next_stop(0.43, false), Some(0.33));
        // On a stop, the step leaves it.
        assert_eq!(next_stop(1., true), Some(1.5));
        assert_eq!(next_stop(1., false), Some(0.75));
        // At an end there is nowhere further to go.
        assert_eq!(next_stop(8., true), None);
        assert_eq!(next_stop(0.1, false), None);
        // A tiny drawing that fits at 40 times its size does not shrink
        // when asked to grow, and comes down to the largest stop.
        assert_eq!(next_stop(40., true), None);
        assert_eq!(next_stop(40., false), STOPS.last().copied());
        // A huge photo that fits at 1 % does not grow when asked to shrink.
        assert_eq!(next_stop(0.01, false), None);
        assert_eq!(next_stop(0.01, true), Some(STOPS[0]));
    }

    #[test]
    fn the_folder_lists_its_pictures_by_name_and_the_ends_do_not_wrap() {
        let folder = std::env::temp_dir().join(format!("rista-pictures-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("deeper")).unwrap();
        for name in [
            "b.PNG",
            "a.jpg",
            "C.svg",
            "notes.md",
            ".hidden.png",
            "deeper/d.png",
        ] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let pictures = pictures_in(&folder);
        let names: Vec<String> = pictures
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.jpg", "b.PNG", "C.svg"]);
        let at = |name: &str| folder.join(name);
        assert_eq!(neighbour(&pictures, &at("a.jpg"), 1), Some(at("b.PNG")));
        assert_eq!(neighbour(&pictures, &at("C.svg"), -1), Some(at("b.PNG")));
        assert_eq!(neighbour(&pictures, &at("a.jpg"), -1), None);
        assert_eq!(neighbour(&pictures, &at("C.svg"), 1), None);
        assert_eq!(
            neighbour(&pictures, &PathBuf::from("/elsewhere.png"), 1),
            None
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
