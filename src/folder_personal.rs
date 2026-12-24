//! Per-folder controls and shortcuts. Only explicit shared actions edit the introduction.
use super::*;
use crate::folder::home::{in_scope, Home};

impl Section {
    pub(super) fn label(self, language: Language) -> &'static str {
        let (en, nb) = match self {
            Self::Introduction => ("Introduction", "Introduksjon"),
            Self::Continue => ("Continue writing", "Fortsett å skrive"),
            Self::Recent => ("Recent notes", "Nylige notater"),
            Self::Favourites => ("Favourites", "Favoritter"),
            Self::Today => ("Today’s tasks", "Dagens oppgaver"),
            Self::Pinned => ("Pinned pages", "Festede sider"),
            Self::Folders => ("Folders", "Mapper"),
            Self::Notes => ("Notes", "Notater"),
            Self::Databases => ("Databases", "Databaser"),
            Self::Images => ("Images", "Bilder"),
            Self::Other => ("Other files", "Andre filer"),
            Self::Tasks => ("Open tasks", "Åpne oppgaver"),
            Self::Unknown => ("", ""),
        };
        language.text(en, nb)
    }
}

/// A visible pin owns the shortcut. Hidden or paginated pins never suppress it.
#[derive(Default)]
pub(super) struct Visits {
    resume: Option<PathBuf>,
    pub(super) resume_on_pin: Option<PathBuf>,
    recent: Vec<PathBuf>,
}

impl Visits {
    fn new<'a>(
        mut history: impl Iterator<Item = &'a Path>,
        show_continue: bool,
        pins: &[&Path],
    ) -> Self {
        let resume = if show_continue { history.next() } else { None };
        Self {
            resume: resume.filter(|p| !pins.contains(p)).map(Path::to_owned),
            resume_on_pin: resume.filter(|p| pins.contains(p)).map(Path::to_owned),
            recent: history
                .filter(|p| !pins.contains(p))
                .take(5)
                .map(Path::to_owned)
                .collect(),
        }
    }
}

impl Workspace {
    pub(super) fn visits(&self, page: &FolderPage, prefs: &Preferences, cx: &App) -> Visits {
        let Some(home) = self.home(cx) else {
            return Visits::default();
        };
        let vault = self.vault.read(cx);
        let recent = in_scope(home.recent.iter().map(PathBuf::as_path), &page.path, |p| {
            vault.contains_file(p)
        });
        let mut pins: Vec<&FolderCard> = Vec::new();
        if prefs.visible(Section::Pinned) && !page.config.pinned.is_empty() {
            pins.extend(
                page.cards
                    .iter()
                    .filter(|c| c.kind == Kind::Note && c.pin_order.is_some()),
            );
        }
        let range = folder::page_range(pins.len(), page.pages[0]);
        if range.len() < pins.len() {
            pins.sort_by_key(|c| c.pin_order);
        }
        let paths: Vec<_> = pins[range].iter().map(|c| c.path.as_path()).collect();
        Visits::new(recent, prefs.visible(Section::Continue), &paths)
    }

    pub(super) fn continue_writing(
        &mut self,
        target: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_document(target.to_owned(), window, cx);
        if self.active_doc().is_some_and(|d| d.read(cx).path == target)
            && self.settings.view_mode == ViewMode::Preview
        {
            self.set_view_mode(ViewMode::Source, window, cx);
        }
    }

    fn home(&self, cx: &App) -> Option<&Home> {
        self.settings.homes.get(self.vault.read(cx).root.as_ref()?)
    }

    pub(super) fn folder_preferences(&self, page: &FolderPage, cx: &App) -> Preferences {
        self.home(cx)
            .and_then(|h| h.folders.get(&page.path))
            .cloned()
            .unwrap_or_default()
    }

    fn update_folder_preferences(
        &mut self,
        change: impl FnOnce(&mut Preferences),
        cx: &mut Context<Self>,
    ) {
        let (Some(page), Some(root)) = (&mut self.folder, self.vault.read(cx).root.clone()) else {
            return;
        };
        let folders = &mut self.settings.homes.entry(root).or_default().folders;
        let prefs = folders.entry(page.path.clone()).or_default();
        change(prefs);
        if *prefs == Preferences::default() {
            folders.remove(&page.path);
        }
        page.pages.fill(0);
        page.scroll.set_offset(point(px(0.), px(0.)));
        self.persist_settings(cx);
        cx.notify();
    }

    pub(super) fn folder_header(
        &self,
        page: &FolderPage,
        prefs: &Preferences,
        show_path: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let ui = Metrics::get(cx);
        let files = prefs.files.unwrap_or(self.settings.folder_file_list);
        let current = (!files).then_some(prefs.layout.unwrap_or(page.config.layout));
        // Use the label's position for reset so changing the layout never
        // inserts another action after the view choices.
        let label = if *prefs == Preferences::default() {
            ui.section(self.tr("My view", "Min visning"), cx)
        } else {
            h_flex().child(
                Button::new("folder-reset")
                    .ghost()
                    .small()
                    .min_h(ui.target)
                    .icon(assets::IconName::RotateCcw)
                    .label(self.tr("Reset my view", "Tilbakestill min visning"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_folder_preferences(|prefs| *prefs = Preferences::default(), cx);
                    })),
            )
        };
        let mut picker = h_flex()
            .max_w_full()
            .items_center()
            .justify_end()
            .gap_x(px(2.))
            .gap_y(px(6.))
            .flex_wrap();
        for (ix, (layout, en, nb)) in [
            (Some(folder::Layout::List), "List", "Liste"),
            (Some(folder::Layout::Cards), "Cards", "Kort"),
            (Some(folder::Layout::Gallery), "Gallery", "Galleri"),
            (None, "Files", "Filer"),
        ]
        .into_iter()
        .enumerate()
        {
            picker = picker.child(
                ui.choice(
                    Button::new(("folder-view", ix))
                        .ghost()
                        .small()
                        .label(self.tr(en, nb)),
                    current == layout,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_folder_preferences(
                        |p| {
                            p.files = Some(layout.is_none());
                            if layout.is_some() {
                                p.layout = layout;
                            }
                        },
                        cx,
                    );
                })),
            );
        }
        if !files {
            // The list opens over the page, so the page keeps its place.
            let view = cx.entity();
            picker = picker.child(
                gpui_kit::component::popover::Popover::new("folder-sections-popover")
                    .anchor(gpui_kit::Anchor::TopRight)
                    .trigger(
                        Button::new("folder-sections")
                            .ghost()
                            .small()
                            .min_h(ui.target)
                            .ml(ui.gap - px(2.))
                            .icon(assets::IconName::SlidersHorizontal)
                            .label(self.tr("Sections", "Seksjoner")),
                    )
                    .content(move |_, _, cx| {
                        let workspace = view.read(cx);
                        let prefs = workspace
                            .folder
                            .as_ref()
                            .map(|page| workspace.folder_preferences(page, cx))
                            .unwrap_or_default();
                        sections_editor(&prefs, workspace.settings.language, &view, cx)
                    }),
            );
        }

        // The auto margins alone align the picker, including after a wrap.
        ui.page_header()
            .justify_start()
            .when(show_path, |row| {
                row.child(self.folder_breadcrumb(&page.path, cx))
            })
            .child(
                h_flex()
                    .max_w_full()
                    .ml_auto()
                    .when(!show_path, |row| row.w_full())
                    .flex_wrap()
                    .gap(ui.gap)
                    .child(label)
                    .child(picker.ml_auto()),
            )
    }

    pub(super) fn sort_folder_files(&mut self, sort: TreeSort, cx: &mut Context<Self>) {
        self.update_folder_preferences(|prefs| prefs.file_sort = Some(sort), cx);
    }

    pub(super) fn shortcut_section(
        &self,
        page: &FolderPage,
        prefs: &Preferences,
        section: Section,
        visits: &Visits,
        today: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let vault = self.vault.read(cx);
        let path = page.path.as_path();
        let mut rows = Vec::new();
        let indexed = |p: &Path| vault.contains_file(p);
        let icon = match section {
            Section::Continue => {
                rows.push((visits.resume.clone()?, None));
                assets::IconName::SquarePen
            }
            Section::Recent => {
                rows.extend(visits.recent.iter().cloned().map(|path| (path, None)));
                assets::IconName::Clock
            }
            Section::Favourites => {
                rows.extend(
                    in_scope(self.settings.starred.iter().map(Path::new), path, indexed)
                        .take(5)
                        .map(|p| (p.to_owned(), None)),
                );
                assets::IconName::Star
            }
            Section::Today => {
                let daily = today.filter(|p| p.starts_with(path))?;
                rows.extend(
                    vault
                        .note_tasks(daily)
                        .iter()
                        .take(5)
                        .map(|(line, text, _)| {
                            (
                                daily.to_owned(),
                                Some((*line, folder::inline_plain_text(text))),
                            )
                        }),
                );
                assets::IconName::Square
            }
            Section::Tasks => {
                rows.extend(
                    vault
                        .tasks
                        .iter()
                        .filter(|task| {
                            task.path.starts_with(path)
                                && (Some(task.path.as_path()) != today
                                    || !prefs.visible(Section::Today))
                        })
                        .take(5)
                        .map(|t| {
                            (
                                t.path.clone(),
                                Some((t.line, folder::inline_plain_text(&t.text))),
                            )
                        }),
                );
                assets::IconName::Square
            }
            _ => return None,
        };
        if rows.is_empty() {
            return None;
        }
        let heading = section.label(self.settings.language);
        let mut group = v_flex().w_full().gap_1().child(
            div()
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(heading),
        );
        for (ix, (target, task)) in rows.into_iter().enumerate() {
            let relative = target.strip_prefix(path).ok()?;
            let (line, label, detail) = if let Some((line, text)) = task {
                (Some(line), text, relative.to_string_lossy().into_owned())
            } else {
                (
                    None,
                    relative.file_stem()?.to_string_lossy().into_owned(),
                    relative.parent()?.to_string_lossy().into_owned(),
                )
            };
            let name = format!("{heading} · {label} {detail}");
            group = group.child(
                Button::new(SharedString::from(format!("shortcut-{section:?}-{ix}")))
                    .ghost()
                    .small()
                    .w_full()
                    .accessibility_label(name.clone())
                    .tooltip(name)
                    .child(
                        h_flex()
                            .gap_2()
                            .w_full()
                            .min_w_0()
                            .child(Icon::new(icon).size_4())
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .child(
                                div()
                                    .max_w(gpui::relative(0.4))
                                    .truncate()
                                    .text_caption()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if section == Section::Continue {
                            this.continue_writing(&target, window, cx);
                            return;
                        }
                        this.open_document(target.clone(), window, cx);
                        if let (Some(line), Some(doc)) = (
                            line,
                            this.active_doc()
                                .filter(|d| d.read(cx).path == target)
                                .cloned(),
                        ) {
                            this.go_to_line(&doc, line, window, cx);
                        }
                    })),
            );
        }
        Some(group)
    }
}

#[cfg(test)]
mod tests {
    use super::Visits;
    use std::path::Path;

    #[test]
    fn visible_pins_share_resume_and_leave_room_for_older_visits() {
        let paths = ["Ferry.md", "Sound.md", "Day.md"].map(Path::new);
        let visits = Visits::new(paths.into_iter(), true, &paths[..2]);
        assert_eq!(visits.resume, None);
        assert_eq!(visits.resume_on_pin.as_deref(), Some(paths[0]));
        assert_eq!(visits.recent, [paths[2].to_owned()]);
    }

    #[test]
    fn hidden_or_off_page_pins_keep_their_shortcuts() {
        let paths = ["Ferry.md", "Sound.md"].map(Path::new);
        let visits = Visits::new(paths.into_iter(), true, &[]);
        assert_eq!(visits.resume.as_deref(), Some(paths[0]));
        assert_eq!(visits.resume_on_pin, None);
        assert_eq!(visits.recent, [paths[1].to_owned()]);
        let visits = Visits::new(paths.into_iter(), false, &paths[1..]);
        assert_eq!(visits.resume_on_pin, None);
        assert_eq!(visits.recent, [paths[0].to_owned()]);
    }
}

/// Which sections this reader sees in the folder, and in what order. The
/// arrows sit beside each name.
fn sections_editor(prefs: &Preferences, lang: Language, view: &Entity<Workspace>, cx: &App) -> Div {
    let theme = cx.theme();
    let order = prefs.sections();
    let change = |edit: Rc<dyn Fn(&mut Preferences)>| {
        let view = view.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let edit = edit.clone();
            view.update(cx, |this, cx| {
                this.update_folder_preferences(|prefs| edit(prefs), cx)
            });
        }
    };
    let mut list = v_flex()
        .w(px(280.))
        .child(div().text_label().font_medium().child(lang.text(
            "My sections in this folder",
            "Mine seksjoner i denne mappen",
        )))
        .child(
            div()
                .pb_2()
                .text_caption()
                .text_color(theme.muted_foreground)
                .child(lang.text(
                    "Only you see these changes. Empty sections hide automatically.",
                    "Bare du ser endringene. Tomme seksjoner skjules automatisk.",
                )),
        );
    for (index, &section) in order.iter().enumerate() {
        let label = section.label(lang);
        let visible = prefs.visible(section);
        let mut row = h_flex()
            .w_full()
            .gap_0p5()
            .items_center()
            .child(
                Button::new(("show-section", section as usize))
                    .ghost()
                    .small()
                    .icon(if visible {
                        assets::IconName::Eye
                    } else {
                        assets::IconName::EyeOff
                    })
                    .accessibility_label(format!("{} {label}", lang.text("Show", "Vis")))
                    .tooltip(if visible {
                        lang.text("Hide", "Skjul")
                    } else {
                        lang.text("Show", "Vis")
                    })
                    .toggled(visible)
                    .on_click(change(Rc::new(move |prefs| prefs.toggle(section)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_label()
                    .when(!visible, |d| d.text_color(theme.muted_foreground))
                    .child(label),
            );
        for (offset, icon, action, disabled) in [
            (
                -1,
                assets::IconName::ChevronUp,
                lang.text("Move up", "Flytt opp"),
                index == 0,
            ),
            (
                1,
                assets::IconName::ChevronDown,
                lang.text("Move down", "Flytt ned"),
                index + 1 == order.len(),
            ),
        ] {
            let name = format!("{action} · {label}");
            row = row.child(
                Button::new(SharedString::from(format!("move-{section:?}-{offset}")))
                    .ghost()
                    .small()
                    .icon(icon)
                    .disabled(disabled)
                    .accessibility_label(name.clone())
                    .tooltip(name)
                    .on_click(change(Rc::new(move |prefs| prefs.shift(section, offset)))),
            );
        }
        list = list.child(row);
    }
    list
}
