//! First launch uses the same actions, editors and vault opener as the workspace.

use super::*;
use std::{fs, io};

pub(super) fn default_directory() -> PathBuf {
    directories::UserDirs::new()
        .map(|dirs| {
            dirs.document_dir()
                .filter(|dir| dir.is_dir())
                .unwrap_or(dirs.home_dir())
                .to_owned()
        })
        .unwrap_or_default()
}

macro_rules! coast_journal {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_bytes!(concat!("../docs/fixtures/Coast Journal/", $name)) as &[u8])),+]
    };
}

const EXAMPLE: &[(&str, &[u8])] = coast_journal![
    "Start here.md",
    "2026-06-12.md",
    "Reading list.md",
    "Places/Herføl.md",
    "Places/Skjærhalden.md",
    "Logbook/Logbook.md",
    "Logbook/Index.base",
    "Logbook/The last ferry.md",
    "Logbook/Sound map.md",
    "Logbook/Blue hour.md",
    "Logbook/Granite paths.md",
    "Logbook/Low water.md",
    "Logbook/coast.svg",
];

fn create_vault(root: &Path, example: bool) -> io::Result<()> {
    // Never populate a pre-existing directory, even an empty one.
    fs::create_dir(root)?;
    if example {
        fs::create_dir(root.join("Places"))?;
        fs::create_dir(root.join("Logbook"))?;
        for (name, bytes) in EXAMPLE {
            crate::cli::write_new_file(&root.join(name), bytes)?;
        }
    }
    Ok(())
}

fn action_button(
    id: &'static str,
    label: &'static str,
    icon: assets::IconName,
    cx: &App,
) -> Button {
    Button::new(id)
        .ghost()
        .w_full()
        .icon(icon)
        .label(label)
        .child(div().flex_1())
        .when_some(
            crate::hotkeys::shortcut_label(cx, id),
            |button, shortcut| {
                button.child(
                    div()
                        .text_caption()
                        .when(id != "new_file", |hint| {
                            hint.text_color(cx.theme().muted_foreground)
                        })
                        .flex_shrink_0()
                        .child(shortcut),
                )
            },
        )
}

/// The day a vault was last opened, as a reader says it.
fn opened_label(
    at: i64,
    today: chrono::NaiveDate,
    language: crate::settings::Language,
) -> Option<String> {
    let day = chrono::DateTime::from_timestamp(at, 0)?
        .with_timezone(&chrono::Local)
        .date_naive();
    // A clock set back leaves a time in the future: say nothing about it.
    (day <= today).then(|| crate::workspace_design::day_label(day, today, language))
}

/// The carved R from the app icon, in a theme color.
fn brand_mark(height: f32, color: Hsla) -> Div {
    // Coordinates from public/logos/rista-mark.svg.
    const STEM: &[(f32, f32)] = &[
        (72., 58.),
        (138., 58.),
        (182., 98.),
        (182., 126.),
        (148., 156.),
        (108., 156.),
        (108., 198.),
        (72., 198.),
    ];
    const BOWL: &[(f32, f32)] = &[
        (108., 90.),
        (108., 126.),
        (133., 126.),
        (148., 113.),
        (123., 90.),
    ];
    const LEG: &[(f32, f32)] = &[(122., 164.), (160., 164.), (192., 198.), (149., 198.)];
    let scale = height / 140.;
    div().w(px(120. * scale)).h(px(height)).flex_none().child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut path = PathBuilder::fill();
                for shape in [STEM, BOWL, LEG] {
                    for (ix, &(x, y)) in shape.iter().enumerate() {
                        let at =
                            bounds.origin + point(px((x - 72.) * scale), px((y - 58.) * scale));
                        if ix == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                    path.close();
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .size_full(),
    )
}

impl Workspace {
    pub(super) fn prompt_new_vault(
        &mut self,
        example: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = if example {
            "Coast Journal"
        } else {
            self.tr("My notes", "Mine notater")
        };
        let receiver = cx.prompt_for_new_path(&default_directory(), Some(name));
        cx.spawn_in(window, async move |view, window| {
            let result = receiver.await;
            let _ = window.update(|window, cx| {
                view.update(cx, |this, cx| {
                    let root = match result {
                        Ok(Ok(Some(root))) => root,
                        Ok(Ok(None)) => return,
                        _ => {
                            this.note_problem(
                                this.tr("Could not choose a folder.", "Kunne ikke velge mappe."),
                                cx,
                            );
                            return;
                        }
                    };
                    if this.save_all(cx).is_err() {
                        this.note_problem(
                            this.tr(
                                "Save your changes before creating a vault.",
                                "Lagre endringene før du oppretter et hvelv.",
                            ),
                            cx,
                        );
                        return;
                    }
                    if let Err(err) = create_vault(&root, example) {
                        let message = if err.kind() == io::ErrorKind::AlreadyExists {
                            this.tr(
                                "Choose a new folder name. This one is in use.",
                                "Velg et nytt mappenavn. Dette er i bruk.",
                            )
                        } else {
                            this.tr(
                                "Could not create the vault. Try another location.",
                                "Kunne ikke opprette hvelvet. Prøv et annet sted.",
                            )
                        };
                        this.note_problem(message, cx);
                        return;
                    }
                    let start = root.join("Start here.md");
                    if this.open_vault_at(root, window, cx) && example {
                        this.open_document(start, window, cx);
                    }
                })
            });
        })
        .detach();
    }

    pub(super) fn render_empty_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        if self.vault.read(cx).is_open() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .child(brand_mark(36., muted).mb_2())
                .child(
                    action_button(
                        "quick_open",
                        self.tr("Open a file or folder", "Åpne en fil eller mappe"),
                        assets::IconName::FolderSearch,
                        cx,
                    )
                    .max_w(px(340.))
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.on_quick_open(&QuickOpen, window, cx)
                        }),
                    ),
                )
                .child(
                    action_button(
                        "open_command_palette",
                        self.tr("Command palette", "Kommandopalett"),
                        assets::IconName::Command,
                        cx,
                    )
                    .max_w(px(340.))
                    .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx))),
                )
                .child(
                    action_button(
                        "open_project_search",
                        self.tr("Search vault contents", "Søk i hvelvets innhold"),
                        assets::IconName::Search,
                        cx,
                    )
                    .max_w(px(340.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_open_project_search(&OpenProjectSearch, window, cx)
                    })),
                )
                .into_any_element();
        }

        let introduction = self.tr(
            "Write in plain Markdown. Your notes stay in local files. A vault is a folder of notes.",
            "Skriv i vanlig Markdown. Notatene lagres som lokale filer. Et hvelv er en mappe med notater.",
        );
        let example = self.tr(
            "Explore links, properties, daily notes and folder pages in a new copy of Coast Journal.",
            "Utforsk lenker, egenskaper, dagsnotater og mappesider i en ny kopi av Coast Journal.",
        );
        let heading = |label: &'static str| {
            div()
                .px_3()
                .pb_1()
                .text_caption()
                .font_semibold()
                .text_color(muted)
                .child(label)
        };
        let start = v_flex()
            .flex_1()
            .min_w(px(300.))
            .gap_1()
            .child(heading(self.tr("Start", "Start")))
            .child(
                action_button(
                    "new_file",
                    self.tr("New note", "Nytt notat"),
                    assets::IconName::FilePlus,
                    cx,
                )
                .primary()
                .on_click(
                    cx.listener(|this, _, window, cx| this.on_new_file(&NewFile, window, cx)),
                ),
            )
            .child(
                action_button(
                    "new_folder",
                    self.tr("Create vault…", "Opprett hvelv…"),
                    assets::IconName::FolderPlus,
                    cx,
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.on_new_folder(&NewFolder, window, cx)),
                ),
            )
            .child(
                action_button(
                    "open_folder",
                    self.tr("Open vault…", "Åpne hvelv…"),
                    assets::IconName::FolderOpen,
                    cx,
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.on_open_folder(&OpenFolder, window, cx)),
                ),
            )
            .child(
                action_button(
                    "open_file",
                    self.tr("Open file…", "Åpne fil…"),
                    assets::IconName::FileText,
                    cx,
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.on_open_file(&OpenFile, window, cx)),
                ),
            )
            .child(
                div()
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new("example-vault")
                            .ghost()
                            .w_full()
                            .icon(assets::IconName::BookOpen)
                            .label(self.tr("Create example vault…", "Opprett eksempelhvelv…"))
                            .child(div().flex_1())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prompt_new_vault(true, window, cx)
                            })),
                    ),
            )
            .child(div().px_3().text_caption().text_color(muted).child(example));

        let language = self.settings.language;
        let today = chrono::Local::now().date_naive();
        let has_recent = !self.settings.recent_vaults.is_empty();
        let vaults =
            v_flex()
                .flex_1()
                .min_w(px(300.))
                .gap_1()
                .when(has_recent, |list| {
                    list.child(heading(self.tr("Recent vaults", "Nylig brukte hvelv")))
                        .children(self.settings.recent_vaults.iter().enumerate().map(
                            |(ix, root)| {
                                let path = root.clone();
                                let name = path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned();
                                // The row shows where the vault is at a glance; the
                                // whole path is one hover away.
                                let whole = path.display().to_string();
                                let location = crate::dialogs::shown_path(&path, None);
                                let opened = self
                                    .settings
                                    .recent_vault_opened
                                    .get(root)
                                    .and_then(|at| opened_label(*at, today, language));
                                let spoken = match &opened {
                                    Some(day) => format!(
                                        "{name}, {whole}, {} {day}",
                                        self.tr("last opened", "sist åpnet")
                                    ),
                                    None => format!("{name}, {whole}"),
                                };
                                Button::new(("welcome-recent", ix))
                                    .ghost()
                                    .w_full()
                                    .icon(assets::IconName::FolderOpen)
                                    .accessibility_label(spoken)
                                    .label(name)
                                    .tooltip(whole)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_caption()
                                            .text_color(muted)
                                            .truncate()
                                            .child(location),
                                    )
                                    .when_some(opened, |row, day| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .text_caption()
                                                .text_color(muted)
                                                .child(day),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_vault_at(path.clone(), window, cx);
                                    }))
                            },
                        ))
                })
                .child(
                    // Where a folder from Finder lands. The whole page takes
                    // the drop; this says so.
                    v_flex()
                        .when(has_recent, |target| target.mt_2())
                        .when(!has_recent, |target| target.flex_1().min_h(px(148.)))
                        .mx_3()
                        .p_3()
                        .gap_1()
                        .items_center()
                        .justify_center()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_dashed()
                        .border_color(cx.theme().border)
                        .text_center()
                        .child(
                            Icon::new(assets::IconName::FolderOpen)
                                .size(px(16.))
                                .text_color(muted),
                        )
                        .child(
                            div()
                                .text_label()
                                .child(self.tr("Drop a folder here", "Slipp en mappe her")),
                        )
                        .child(div().text_caption().text_color(muted).child(self.tr(
                            "It opens as a vault. Nothing is copied or moved.",
                            "Den åpnes som et hvelv. Ingenting kopieres eller flyttes.",
                        ))),
                );

        let content = v_flex()
            .w_full()
            .max_w(px(760.))
            .gap_1()
            .child(
                h_flex()
                    .px_3()
                    .items_center()
                    .gap_2()
                    .child(brand_mark(24., cx.theme().foreground))
                    .child(div().text_xl().font_semibold().child("Rísta")),
            )
            .child(
                div()
                    .px_3()
                    .text_label()
                    .text_color(muted)
                    .mt_1()
                    .mb_4()
                    .child(introduction),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_start()
                    .gap_x_6()
                    .gap_y_5()
                    .child(start)
                    .child(vaults),
            );

        div()
            .id("welcome")
            .size_full()
            .overflow_y_scroll()
            .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent.opacity(0.08)))
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.open_dropped(paths.paths(), window, cx);
            }))
            .child(
                v_flex()
                    .min_h_full()
                    .w_full()
                    .p_5()
                    .items_center()
                    .justify_center()
                    .child(content),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{create_vault, fs, EXAMPLE};

    #[test]
    fn blank_and_example_vaults_require_separate_new_folders() {
        let root = std::env::temp_dir().join(format!("rista-welcome-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let blank = root.join("Blank");
        create_vault(&blank, false).unwrap();
        assert!(create_vault(&blank, true).is_err());
        assert_eq!(fs::read_dir(&blank).unwrap().count(), 0);
        fs::write(blank.join("Start here.md"), b"My note").unwrap();
        assert!(create_vault(&blank, true).is_err());
        assert_eq!(fs::read(blank.join("Start here.md")).unwrap(), b"My note");
        assert_eq!(fs::read_dir(&blank).unwrap().count(), 1);

        let example = root.join("Coast Journal");
        create_vault(&example, true).unwrap();
        for (name, bytes) in EXAMPLE {
            assert_eq!(fs::read(example.join(name)).unwrap(), *bytes);
        }
        let read = |name: &str| fs::read_to_string(example.join(name)).unwrap();
        assert!(read("Start here.md").contains("[[2026-06-12]]"));
        assert!(read("2026-06-12.md").contains("[[Sound map]]"));
        assert!(read("Logbook/Logbook.md").contains("dashboard:"));
        assert!(read("Logbook/The last ferry.md").contains("status: Draft"));
        fs::write(example.join("Start here.md"), b"My edits").unwrap();
        assert!(create_vault(&example, true).is_err());
        assert_eq!(read("Start here.md"), "My edits");
        fs::remove_dir_all(root).unwrap();
    }
}
