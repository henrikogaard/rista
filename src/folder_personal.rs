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

impl Workspace {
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
        let label = self.tr("My view", "Min visning");
        let mut picker = h_flex()
            .max_w_full()
            .items_center()
            .gap_x(px(2.))
            .gap_y(px(6.))
            .flex_wrap()
            .when(show_path, |row| row.child(ui.section(label, cx).mr(ui.gap)));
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
        let picker = picker
            .when(!files, |picker| {
                picker.child(
                    ui.choice(
                        Button::new("folder-sections")
                            .ghost()
                            .small()
                            .ml(ui.gap - px(2.))
                            .icon(assets::IconName::SlidersHorizontal)
                            .label(self.tr("Sections", "Seksjoner")),
                        page.customizing,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(page) = &mut this.folder {
                            page.customizing = !page.customizing;
                            page.scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        }
                    })),
                )
            })
            .when(*prefs != Preferences::default(), |picker| {
                picker.child(
                    Button::new("folder-reset")
                        .ghost()
                        .small()
                        .min_h(ui.target)
                        .icon(assets::IconName::RotateCcw)
                        .label(self.tr("Reset my view", "Tilbakestill min visning"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.update_folder_preferences(
                                |prefs| *prefs = Preferences::default(),
                                cx,
                            );
                        })),
                )
            });

        // The vault home already shows its name in the title below this row.
        let location = if show_path {
            self.folder_breadcrumb(&page.path, cx)
        } else {
            ui.section(label, cx)
        };
        ui.page_header().child(location).child(picker)
    }

    pub(super) fn edit_sections(&self, prefs: &Preferences, cx: &mut Context<Self>) -> Div {
        let order = prefs.sections();
        let mut list = v_flex()
            .w_full()
            .max_w(px(420.))
            .gap_1()
            .child(div().text_sm().font_medium().child(self.tr(
                "My sections in this folder",
                "Mine seksjoner i denne mappen",
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr(
                        "Only you see these changes. Empty sections hide automatically.",
                        "Bare du ser endringene. Tomme seksjoner skjules automatisk.",
                    )),
            );
        for (index, &section) in order.iter().enumerate() {
            let label = section.label(self.settings.language);
            let visible = prefs.visible(section);
            let mut row = h_flex()
                .gap_1()
                .w_full()
                .child(
                    Button::new(("show-section", section as usize))
                        .ghost()
                        .small()
                        .icon(if visible {
                            assets::IconName::Eye
                        } else {
                            assets::IconName::EyeOff
                        })
                        .accessibility_label(format!("{} {label}", self.tr("Show", "Vis")))
                        .tooltip(if visible {
                            self.tr("Hide", "Skjul")
                        } else {
                            self.tr("Show", "Vis")
                        })
                        .toggled(visible)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_folder_preferences(|p| p.toggle(section), cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .when(!visible, |d| d.text_color(cx.theme().muted_foreground))
                        .child(label),
                );
            for (offset, icon, action, disabled) in [
                (
                    -1,
                    assets::IconName::ChevronUp,
                    self.tr("Move up", "Flytt opp"),
                    index == 0,
                ),
                (
                    1,
                    assets::IconName::ChevronDown,
                    self.tr("Move down", "Flytt ned"),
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
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_folder_preferences(|p| p.shift(section, offset), cx);
                        })),
                );
            }
            list = list.child(row);
        }
        list
    }

    pub(super) fn sort_folder_files(&mut self, sort: TreeSort, cx: &mut Context<Self>) {
        self.update_folder_preferences(|prefs| prefs.file_sort = Some(sort), cx);
    }

    pub(super) fn shortcut_section(
        &self,
        page: &FolderPage,
        prefs: &Preferences,
        section: Section,
        today: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let vault = self.vault.read(cx);
        let path = page.path.as_path();
        let mut rows = Vec::new();
        let indexed = |p: &Path| vault.contains_file(p);
        let icon = match section {
            Section::Continue | Section::Recent => {
                let skip =
                    usize::from(section == Section::Recent && prefs.visible(Section::Continue));
                let count = if section == Section::Continue { 1 } else { 5 };
                rows.extend(
                    in_scope(
                        self.home(cx)?.recent.iter().map(PathBuf::as_path),
                        path,
                        indexed,
                    )
                    .skip(skip)
                    .take(count)
                    .map(|p| (p.to_owned(), None)),
                );
                if section == Section::Continue {
                    assets::IconName::SquarePen
                } else {
                    assets::IconName::Clock
                }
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
                .text_xs()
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
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_document(target.clone(), window, cx);
                        if let Some(doc) = this.active_doc().filter(|d| d.read(cx).path == target) {
                            if let Some(line) = line {
                                doc.update(cx, |doc, cx| doc.jump_to_line(line, window, cx));
                            } else if section == Section::Continue
                                && this.settings.view_mode == ViewMode::Preview
                            {
                                this.set_view_mode(ViewMode::Source, window, cx);
                            }
                        }
                    })),
            );
        }
        Some(group)
    }
}
