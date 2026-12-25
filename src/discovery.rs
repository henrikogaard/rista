//! Shared result rows and ways to move between the command palette,
//! the file switcher and full-text search.
use super::*;
use crate::accessibility::{arrows_came_to, back_to_field, ArrowsExt as _, Settled};
use crate::hotkeys;

pub(crate) struct TabTitle {
    pub name: String,
    pub folder: Option<String>,
}

impl TabTitle {
    pub fn label(&self) -> String {
        match &self.folder {
            Some(folder) => format!("{} · {folder}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Qualify only collisions, using the shortest distinguishing directory suffix.
/// A document mirrored in another pane is still the same file.
pub(crate) fn tab_titles(docs: Vec<(String, &Path)>) -> Vec<TabTitle> {
    let mut peers = HashMap::new();
    let mut filenames = HashSet::new();
    for (title, path) in &docs {
        if let Some(name) = path.file_name() {
            filenames.insert(name);
        }
        peers
            .entry(title.as_str())
            .or_insert_with(Vec::new)
            .push(*path);
    }
    docs.iter()
        .map(|(title, path)| {
            let parent = path.parent().unwrap_or(Path::new(""));
            let mut depth = 0;
            // An expanded "Map.canvas" can itself be the title of "Map.canvas.md".
            let mut show_extension = filenames.contains(std::ffi::OsStr::new(title));
            for other in &peers[title.as_str()] {
                if other == path {
                    continue;
                }
                let folder = other.parent().unwrap_or(Path::new(""));
                if folder == parent {
                    show_extension = true;
                } else {
                    let shared = parent
                        .iter()
                        .rev()
                        .zip(folder.iter().rev())
                        .take_while(|(a, b)| a == b)
                        .count();
                    depth = depth.max(shared + 1);
                }
            }
            let folder = (depth > 0 && !parent.as_os_str().is_empty()).then(|| {
                let mut parts = parent
                    .iter()
                    .rev()
                    .take(depth)
                    .map(|part| part.to_string_lossy())
                    .collect::<Vec<_>>();
                parts.reverse();
                parts.join("/")
            });
            let name = path
                .file_name()
                .and_then(|file| file.to_str())
                .filter(|_| show_extension)
                .unwrap_or(title)
                .to_owned();
            TabTitle { name, folder }
        })
        .collect()
}

/// Promote useful actions without duplicating them or changing their IDs.
pub(super) fn prioritize(available: &[PaletteCmd], vault: bool, note: bool) -> Vec<PaletteCmd> {
    use PaletteCmd::*;
    let first: &[PaletteCmd] = match (vault, note) {
        (true, true) => &[
            QuickSwitcher,
            ProjectSearch,
            Backlinks,
            EditProperties,
            Outline,
            NewFile,
            DailyNote,
            QuickCapture,
            TaskAgenda,
            ToggleZen,
            Settings,
        ],
        (true, false) => &[QuickSwitcher, ProjectSearch, NewFile, DailyNote],
        (false, true) => &[SaveAs, Outline, OpenFolder],
        (false, false) => &[OpenFolder, OpenFile, RecentVaults, Settings],
    };
    let mut commands = available.to_vec();
    commands.sort_by_key(|cmd| {
        first
            .iter()
            .position(|item| item == cmd)
            .unwrap_or(first.len())
    });
    commands
}

/// The mark for a file by its kind, the same one the file tree shows.
pub(crate) fn file_icon(path: &Path) -> assets::IconName {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("md" | "markdown") => assets::IconName::FileText,
        Some("base") => assets::IconName::Database,
        Some("canvas") => assets::IconName::LayoutDashboard,
        Some(ext) if IMAGE_EXTS.contains(&ext) => assets::IconName::FileImage,
        _ => assets::IconName::File,
    }
}

pub(super) fn path_item(path: &Path, root: Option<&Path>) -> CommandItem {
    let is_dir = path.is_dir();
    let icon = if is_dir {
        assets::IconName::Folder
    } else {
        file_icon(path)
    };
    let relative_path = root
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let title = if !is_dir {
        name.strip_suffix(".md").unwrap_or(&name).to_string()
    } else {
        name.to_string()
    };
    let folder = relative_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned());
    // A palette can contain thousands of notes. Read a snippet only when
    // its row actually appears, once per picker session.
    let path = path.to_path_buf();
    let preview = std::cell::OnceCell::new();
    let label = relative_path.to_string_lossy().into_owned();
    CommandItem::new()
        .label(label.clone())
        // Links are written with `/`, and Windows shows the path with `\`.
        .keywords([title.clone(), crate::native_path::portable(relative_path)])
        .child(move |_, cx| {
            let snippet =
                preview.get_or_init(|| (!is_dir).then(|| note_preview_snippet(&path)).flatten());
            let muted = cx.theme().muted_foreground;
            let line = h_flex()
                .child(Icon::new(icon).size_3p5().flex_shrink_0().text_color(muted))
                .child(div().min_w_0().text_label().truncate().child(title.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_caption()
                        .truncate()
                        .text_color(muted)
                        .children(snippet.clone()),
                )
                .when_some(folder.clone(), |row, folder| {
                    row.child(
                        div()
                            .max_w(relative(0.5))
                            .min_w_0()
                            .text_caption()
                            .truncate()
                            .text_color(muted)
                            .child(folder),
                    )
                });
            one_line("path-result", &label, snippet.clone(), line)
        })
}

/// What a row of a picker shows. The list takes every row to be as high as
/// one line of its text until the row is in sight, and one of another height
/// moves the others and is measured again and again. So `line` lies over such
/// a line and changes no height. The item has given the row its `name`, so only
/// what stands `beside` that is said here.
pub(super) fn one_line(
    id: &'static str,
    name: &str,
    beside: Option<String>,
    line: Div,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| format!("row:{name}"))
        .when_some(beside, |row, text| row.role(Role::Label).aria_value(text))
        .relative()
        .w_full()
        .child("\u{a0}")
        .child(line.absolute().inset_0().items_center().gap_2())
}

/// A picker draws its own frame, so the dialog around it adds none. The kit
/// names a dialog only after a title it draws, and a picker shows none.
pub(super) fn picker_dialog(
    dialog: gpui_kit::component::dialog::Dialog,
    name: impl Into<SharedString>,
    picker: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    let picker = div()
        .id("picker")
        .role(Role::Dialog)
        .aria_label(name)
        .w_full()
        .child(picker);
    (dialog.w(px(600.)).close_button(false).p_0().border_0()).child(picker)
}

/// What a picker shows when nothing matches.
pub(super) fn no_match(words: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .px_3()
        .py_4()
        .text_label()
        .text_color(cx.theme().muted_foreground)
        .child(words)
        .child(Settled::new("picker-empty", words))
}

/// The list of a picker is `most` high at most. In a low window it gets what
/// the field above it, the foot below it and the margins of the dialog leave.
/// The foot takes the lines it needs: `Ctrl+Shift+F` is longer than `⇧⌘F`.
pub(super) fn fit(command: Command, most: Pixels, window: &Window) -> Command {
    let room = crate::workspace_design::content_bounds(window).size.height - px(32.);
    let mut command = command.max_h(most);
    command.style().max_size.height = Some(room.max(px(0.)).into());
    command
}

/// The list of a picker, where a screen reader hears the row the arrows came to.
pub(super) fn heard(state: &Entity<CommandState>, command: Command) -> Div {
    let state = state.clone();
    let arrows_at = Rc::new(Cell::new(None));
    let chosen_by_arrows = arrows_at.clone();
    // The pointer chooses the row it comes over, also under somebody who types.
    let command = command.on_select(move |row, window, cx| {
        if chosen_by_arrows.get() != Some(row) {
            back_to_field(window, cx);
        }
    });
    let host = div().w_full().child(command);
    host.after_arrows(move |window, cx| {
        arrows_at.set(state.read(cx).selected_index());
        if let Some(row) = arrows_at.get() {
            let row = [
                "command-list-container".into(),
                "command-scroll-bounce".into(),
                "command-list".into(),
                row.into(),
            ];
            arrows_came_to("command", row, window, cx);
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Commands,
    Files,
}

impl Picker {
    // Dialogs own focus outside the Workspace dispatch path. Route the same
    // actions here so each footer shortcut also works while typing a query.
    pub(super) fn render(
        self,
        workspace: &Entity<Workspace>,
        state: &Entity<CommandState>,
        command: Command,
    ) -> Div {
        let footer = workspace.clone();
        let mut command = command.footer(move |state, _, cx| self.footer(&footer, state, cx));
        if self == Self::Files {
            command = command.on_query(|query, window, cx| {
                if query.trim_start().starts_with('>') {
                    window.dispatch_action(OpenCommandPalette.boxed_clone(), cx);
                }
            });
        }
        let switch_view = workspace.clone();
        let switch_state = state.clone();
        let search_view = workspace.clone();
        let search_state = state.clone();
        let host = heard(state, command).on_action(move |_: &OpenProjectSearch, window, cx| {
            let query = search_state.read(cx).query(cx);
            window.close_dialog(cx);
            search::open_project_search_for(
                search_view.clone(),
                Some(content_query(&query)),
                window,
                cx,
            );
        });
        match self {
            Self::Files => host.on_action(move |_: &OpenCommandPalette, window, cx| {
                let query = switch_state.read(cx).query(cx);
                window.close_dialog(cx);
                let view = switch_view.clone();
                window.defer(cx, move |window, cx| {
                    view.update(cx, |ws, cx| ws.open_palette_for(query, window, cx));
                });
            }),
            Self::Commands => host.on_action(move |_: &QuickOpen, window, cx| {
                let query = switch_state.read(cx).query(cx);
                window.close_dialog(cx);
                let view = switch_view.clone();
                window.defer(cx, move |window, cx| {
                    view.update(cx, |ws, cx| {
                        ws.open_quick_for(content_query(&query).to_owned(), window, cx)
                    });
                });
            }),
        }
    }

    fn footer(self, workspace: &Entity<Workspace>, state: &CommandState, cx: &App) -> Div {
        let ws = workspace.read(cx);
        let vault = ws.vault.read(cx);
        let language = ws.settings.language;
        let query = state.query(cx);
        let query = query.trim();
        let switch = match self {
            Self::Files => hotkeys::hint(
                cx,
                "open_command_palette",
                language.text("Commands", "Kommandoer"),
            ),
            Self::Commands => hotkeys::hint(
                cx,
                "quick_open",
                language.text("Files and folders", "Filer og mapper"),
            ),
        };
        let search_view = workspace.clone();
        h_flex()
            .debug_selector(|| "picker-foot".into())
            .w_full()
            .items_center()
            .flex_wrap()
            .gap_1()
            .px_2()
            .py_1p5()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("switch-picker")
                    .ghost()
                    .small()
                    .label(switch)
                    .on_click(move |_, window, cx| {
                        let action = match self {
                            Self::Files => OpenCommandPalette.boxed_clone(),
                            Self::Commands => QuickOpen.boxed_clone(),
                        };
                        window.dispatch_action(action, cx);
                    }),
            )
            .child(
                Button::new("picker-search-vault")
                    .ghost()
                    .small()
                    .label(if vault.is_open() {
                        hotkeys::hint(
                            cx,
                            "open_project_search",
                            language.text("Search contents", "Søk i innhold"),
                        )
                    } else {
                        hotkeys::hint(
                            cx,
                            "open_folder",
                            language.text("Open folder…", "Åpne mappe…"),
                        )
                    })
                    .on_click(move |_, window, cx| {
                        if search_view.read(cx).vault.read(cx).is_open() {
                            window.dispatch_action(OpenProjectSearch.boxed_clone(), cx);
                        } else {
                            window.close_dialog(cx);
                            let view = search_view.clone();
                            window.defer(cx, move |window, cx| {
                                view.update(cx, |ws, cx| ws.on_open_folder(&OpenFolder, window, cx))
                            });
                        }
                    }),
            )
            .when(
                self == Self::Files
                    && state.matched_count() == 0
                    && vault.is_open()
                    && can_create_note(query)
                    && vault.resolve_wikilink(query).is_none(),
                |row| {
                    let view = workspace.clone();
                    let target = query.to_owned();
                    row.child(
                        Button::new("quick-open-create")
                            .ml_auto()
                            .primary()
                            .small()
                            .icon(assets::IconName::FilePlus)
                            .label(language.text("Create note", "Opprett notat"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let target = target.clone();
                                let view = view.clone();
                                window.defer(cx, move |window, cx| {
                                    view.update(cx, |ws, cx| {
                                        ws.open_wikilink(&target, window, cx);
                                    })
                                });
                            }),
                    )
                },
            )
    }
}

fn content_query(query: &str) -> &str {
    let query = query.trim();
    if query.starts_with('>') {
        ""
    } else {
        query
    }
}

fn can_create_note(query: &str) -> bool {
    let stem = query.trim_end_matches(".md");
    !stem.is_empty()
        && !stem.contains("..")
        && !stem.contains(['#', ':', '<', '>', '"', '|', '?', '*', '\\'])
        && stem
            .split('/')
            .all(|part| !part.trim().is_empty() && part != ".")
        && Path::new(query).extension().is_none_or(|ext| ext == "md")
}

#[cfg(test)]
mod tests {
    use super::{can_create_note, content_query, prioritize, HashSet, PaletteCmd};

    #[test]
    fn file_review_distinguishes_nested_duplicates_and_ignores_mirrored_tabs() {
        use std::path::Path;
        let tabs = super::tab_titles(vec![
            ("Report".into(), Path::new("Trips/A/Notes/Report.md")),
            ("Report".into(), Path::new("Trips/B/Notes/Report.md")),
            ("Report".into(), Path::new("Trips/Ås/Report.md")),
            ("Log".into(), Path::new("Trips/Log.md")),
            ("Log".into(), Path::new("Trips/Log.md")),
            ("Untitled".into(), Path::new("")),
        ]);
        let labels = tabs.iter().map(super::TabTitle::label).collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                "Report · A/Notes",
                "Report · B/Notes",
                "Report · Ås",
                "Log",
                "Log",
                "Untitled"
            ]
        );
    }

    #[test]
    fn file_review_keeps_root_notes_and_same_folder_extensions_distinct() {
        use std::path::Path;
        let tabs = super::tab_titles(vec![
            ("Map".into(), Path::new("Map.md")),
            ("Map".into(), Path::new("Map.canvas")),
            ("Map".into(), Path::new("Sea/Map.md")),
            ("Map.canvas".into(), Path::new("Map.canvas.md")),
        ]);
        let labels = tabs.iter().map(super::TabTitle::label).collect::<Vec<_>>();
        assert_eq!(
            labels,
            ["Map.md", "Map.canvas", "Map · Sea", "Map.canvas.md"]
        );
    }

    #[test]
    fn commands_follow_context_without_reintroducing_hidden_actions() {
        use PaletteCmd::*;
        for (vault, note, first) in [
            (true, true, QuickSwitcher),
            (false, false, OpenFolder),
            (true, false, QuickSwitcher),
            (false, true, SaveAs),
        ] {
            let commands = prioritize(PaletteCmd::ALL, vault, note);
            assert_eq!(commands[0], first);
            assert_eq!(commands.len(), PaletteCmd::ALL.len());
            assert_eq!(
                commands
                    .iter()
                    .map(|cmd| cmd.id())
                    .collect::<HashSet<_>>()
                    .len(),
                commands.len()
            );
        }
        assert_eq!(
            prioritize(&[Settings, ProjectSearch], true, true),
            [ProjectSearch, Settings]
        );
    }

    #[test]
    fn search_handoff_preserves_operators_and_tags_but_not_command_queries() {
        assert_eq!(content_query(" > local graph"), "");
        assert_eq!(content_query(" #travel "), "#travel");
        assert_eq!(
            content_query("path:Projects -draft"),
            "path:Projects -draft"
        );
    }

    #[test]
    fn only_note_names_offer_creation() {
        for query in ["Trip", "Ås/Plan.md", "My note"] {
            assert!(can_create_note(query), "{query}");
        }
        for query in [
            "",
            ".md",
            "> save",
            "#intro",
            "file:test",
            "topic#link",
            "note|alias",
            "../test",
            "/tmp/file",
            "tmp/",
            "image.png",
            "Test.pdf",
        ] {
            assert!(!can_create_note(query), "{query}");
        }
    }
}
