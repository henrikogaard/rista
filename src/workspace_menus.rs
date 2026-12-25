//! The workspace's menus: files, tabs, the notes header and vaults.
use super::*;
use crate::menus::MenuRowExt;
use gpui_kit::assets::IconName;

impl Workspace {
    pub(super) fn show_file_menu(
        &mut self,
        path: PathBuf,
        is_folder: bool,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.peek = None;
        let action_context = window
            .focused(cx)
            .unwrap_or_else(|| self.focus_handle.clone());
        let bookmark = if is_folder {
            BookmarkKind::Folder {
                path: path.clone(),
                root: self.vault.read(cx).root.clone(),
            }
        } else {
            BookmarkKind::file(path.clone())
        };
        let bookmarked = self.settings.bookmarks.find_kind(&bookmark).is_some();
        let language = self.settings.language;
        let view = cx.entity();
        self.clear_file_menu();
        let developer_tools = self.settings.toolbar_layout.show_developer_tools;
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            file_menu(
                menu,
                path,
                is_folder,
                bookmarked,
                language,
                view,
                developer_tools,
            )
            .action_context(action_context)
        });
        self.present_workspace_menu(menu, position, window, cx);
    }

    pub(super) fn present_workspace_menu(
        &mut self,
        menu: Entity<PopupMenu>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        menu.focus_handle(cx).focus(window, cx);
        self.file_menu_sub = Some(cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.clear_file_menu();
            cx.notify();
        }));
        self.file_menu = Some((menu, position));
        cx.notify();
    }

    /// The “…” beside Notes.
    pub(super) fn notes_menu(
        menu: PopupMenu,
        view: &Entity<Self>,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let workspace = view.read(cx);
        let language = workspace.settings.language;
        let sort = workspace.settings.tree_sort;
        let menu = menu
            .accessibility_label(language.text("Notes actions", "Notathandlinger"))
            .item(
                menu_row(
                    view,
                    IconName::FilePlus,
                    language.text("New note", "Nytt notat"),
                    |this, window, cx| this.on_new_file(&NewFile, window, cx),
                )
                .shortcut("new_file"),
            )
            .item(
                menu_row(
                    view,
                    IconName::FolderPlus,
                    language.text("New folder", "Ny mappe"),
                    |this, window, cx| this.on_new_folder(&NewFolder, window, cx),
                )
                .shortcut("new_folder"),
            )
            .item(
                menu_row(
                    view,
                    IconName::LayoutDashboard,
                    language.text("New canvas", "Nytt canvas"),
                    |this, window, cx| this.on_new_canvas(&NewCanvas, window, cx),
                )
                .shortcut("new_canvas"),
            )
            .separator()
            .item(
                menu_row(
                    view,
                    IconName::FolderSearch,
                    language.text("Open file or folder…", "Åpne fil eller mappe…"),
                    |this, window, cx| this.on_quick_open(&QuickOpen, window, cx),
                )
                .shortcut("quick_open"),
            )
            .item(menu_row(
                view,
                IconName::Locate,
                language.text("Reveal active file", "Vis aktiv fil"),
                |this, _, cx| this.reveal_active_file(cx),
            ))
            .item(menu_row(
                view,
                IconName::BookmarkPlus,
                language.text("Bookmark actions…", "Bokmerkehandlinger…"),
                |this, window, cx| this.show_bookmark_actions(window, cx),
            ))
            .item(menu_row(
                view,
                IconName::SlidersHorizontal,
                language.text("Arrange panels…", "Ordne paneler…"),
                |this, window, cx| this.arrange_panels(window, cx),
            ))
            .separator()
            .label(language.text("Sort by", "Sorter etter"));
        [
            (TreeSort::Name, language.text("Name", "Navn")),
            (TreeSort::Modified, language.text("Modified", "Endret")),
            (TreeSort::Type, language.text("Type", "Type")),
            (TreeSort::Size, language.text("Size", "Størrelse")),
        ]
        .into_iter()
        .fold(menu, |menu, (order, label)| {
            let view = view.clone();
            menu.item(
                PopupMenuItem::new(label)
                    .checked(sort == order)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| this.set_tree_sort(order, cx))
                    }),
            )
        })
    }

    /// The vault's mark and name, which open the list of vaults. A narrow
    /// title bar keeps only the mark.
    pub(super) fn vault_switcher(
        &self,
        id: &'static str,
        name: &str,
        named: bool,
        ui: Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let view = cx.entity();
        Button::new(id)
            .debug_selector(move || id.into())
            .ghost()
            .accessibility_label(format!(
                "{} · {name}",
                self.tr("Switch vault", "Bytt hvelv")
            ))
            .h(ui.row)
            .max_w_full()
            .px_1()
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .size(px(20.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .bg(theme.primary.opacity(crate::workspace_design::TINT))
                            .text_size(px(10.))
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(vault_monogram(name)),
                    )
                    .when(named, |row| {
                        row.child(
                            div()
                                .debug_selector(|| "vault-name".into())
                                .min_w_0()
                                .max_w(px(220.))
                                .truncate()
                                .text_size(ui.label + px(1.))
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(name.to_owned()),
                        )
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size_3()
                                .flex_none()
                                .text_color(theme.muted_foreground),
                        )
                    }),
            )
            .when(!named, |button| button.tooltip(name.to_owned()))
            .dropdown_menu(move |menu, _, cx| Self::vault_menu(menu, &view, cx))
    }

    /// The vault name opens this: the other vaults, then a way to another.
    pub(super) fn vault_menu(
        menu: PopupMenu,
        view: &Entity<Self>,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let workspace = view.read(cx);
        let language = workspace.settings.language;
        let current = workspace.vault.read(cx).root.clone();
        let vaults = workspace.settings.recent_vaults.clone();
        let names = vault_names(&vaults);
        let menu = menu
            .accessibility_label(language.text("Vaults", "Hvelv"))
            .min_w(px(220.))
            .max_w(px(360.));
        let menu =
            vaults
                .into_iter()
                .zip(names)
                .fold(menu, |menu, (vault, name)| {
                    let here = current.as_ref() == Some(&vault);
                    let view = view.clone();
                    menu.item(PopupMenuItem::new(name).checked(here).on_click(
                        move |_, window, _| {
                            if here {
                                return;
                            }
                            let (view, vault) = (view.clone(), vault.clone());
                            window.on_next_frame(move |window, cx| {
                                view.update(cx, |this, cx| this.open_vault_at(vault, window, cx));
                            });
                        },
                    ))
                });
        menu.separator().item(
            menu_row(
                view,
                IconName::FolderOpen,
                language.text("Open another folder…", "Åpne en annen mappe…"),
                |this, window, cx| this.on_open_folder(&OpenFolder, window, cx),
            )
            .shortcut("open_folder"),
        )
    }

    pub(super) fn tab_menu(
        menu: PopupMenu,
        view: &Entity<Self>,
        group: GroupId,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let workspace = view.read(cx);
        let Some((token, path)) = workspace
            .tab_menu_token
            .filter(|token| workspace.layout.group_for(*token) == Some(group))
            .or_else(|| workspace.layout.selected(group))
            .and_then(|token| {
                let index = workspace.doc_index_for_token(token)?;
                Some((
                    token,
                    workspace.docs.get(index)?.entity.read(cx).path.clone(),
                ))
            })
        else {
            return menu;
        };
        let language = workspace.settings.language;
        let pinned = workspace.is_pinned(&path);
        let window_id = workspace.window_id;
        menu.accessibility_label(crate::native_path::name(&path))
            .item(menu_row(
                view,
                if pinned {
                    IconName::PinOff
                } else {
                    IconName::Pin
                },
                if pinned {
                    language.text("Unpin tab", "Løsne fane")
                } else {
                    language.text("Pin tab", "Fest fane")
                },
                move |this, _, cx| this.toggle_pin_token(token, cx),
            ))
            .item({
                let path = path.clone();
                menu_row(
                    view,
                    IconName::Locate,
                    language.text("Reveal in tree", "Vis i filtreet"),
                    move |this, _, cx| this.reveal_file(&path, cx),
                )
            })
            .separator()
            .item(
                menu_row(
                    view,
                    IconName::Columns2,
                    language.text("Split right", "Del til høyre"),
                    move |this, window, cx| {
                        this.split_tab_into_group(token, group, Axis::Horizontal, false, window, cx)
                    },
                )
                .shortcut("split_pane_right"),
            )
            .item(
                menu_row(
                    view,
                    IconName::Rows2,
                    language.text("Split down", "Del ned"),
                    move |this, window, cx| {
                        this.split_tab_into_group(token, group, Axis::Vertical, false, window, cx)
                    },
                )
                .shortcut("split_pane_down"),
            )
            .item(
                menu_row(
                    view,
                    IconName::ArrowRight,
                    language.text("Next pane", "Neste redigeringsfelt"),
                    |this, window, cx| this.cycle_pane(1, window, cx),
                )
                .shortcut("next_pane"),
            )
            .item(
                menu_row(
                    view,
                    IconName::ArrowLeft,
                    language.text("Previous pane", "Forrige redigeringsfelt"),
                    |this, window, cx| this.cycle_pane(-1, window, cx),
                )
                .shortcut("previous_pane"),
            )
            .separator()
            .item(new_window_row(view, path, language))
            .item(
                menu_row(
                    view,
                    IconName::SquareArrowOutUpRight,
                    language.text("Move to new window", "Flytt til nytt vindu"),
                    move |_, _, cx| {
                        cx.defer(move |cx| {
                            crate::windows::move_tab_to_new_window(window_id, Some(token), cx)
                        })
                    },
                )
                .shortcut("move_to_new_window"),
            )
            .separator()
            .item(
                menu_row(
                    view,
                    IconName::X,
                    language.text("Close tab", "Lukk fane"),
                    move |this, window, cx| this.close_tab_token(token, window, cx),
                )
                .shortcut("close_tab"),
            )
            .item(menu_row(
                view,
                IconName::ListX,
                language.text("Close other tabs", "Lukk andre faner"),
                move |this, window, cx| this.close_others_except_token(token, window, cx),
            ))
            .item(menu_row(
                view,
                IconName::ArrowRightToLine,
                language.text("Close tabs to the right", "Lukk faner til høyre"),
                move |this, window, cx| this.close_tabs_right_of_token(token, window, cx),
            ))
    }
}

/// Vault names for a menu. Two folders with the same name also say which
/// folder they are in.
fn vault_names(vaults: &[PathBuf]) -> Vec<String> {
    use crate::native_path::name;
    vaults
        .iter()
        .map(|vault| {
            let own = name(vault);
            let shared = vaults.iter().filter(|other| name(other) == own).count() > 1;
            match vault.parent().filter(|_| shared) {
                Some(parent) => format!("{own} · {}", name(parent)),
                None => own,
            }
        })
        .collect()
}

fn new_window_row(view: &Entity<Workspace>, path: PathBuf, language: Language) -> PopupMenuItem {
    menu_row(
        view,
        IconName::AppWindow,
        language.text("Open in new window", "Åpne i nytt vindu"),
        move |_, window, cx| {
            let path = path.to_string_lossy().into_owned();
            window.dispatch_action(OpenPathInNewWindow { path }.boxed_clone(), cx);
        },
    )
}

fn file_menu(
    menu: PopupMenu,
    path: PathBuf,
    is_folder: bool,
    bookmarked: bool,
    language: Language,
    view: Entity<Workspace>,
    developer_tools: bool,
) -> PopupMenu {
    let view = &view;
    let dir = match path.parent() {
        Some(parent) if !is_folder => parent.to_path_buf(),
        _ => path.clone(),
    };
    menu.accessibility_label(crate::native_path::name(&path))
        .item({
            let dir = dir.clone();
            menu_row(
                view,
                IconName::FilePlus,
                language.text("New note here", "Nytt notat her"),
                move |this, window, cx| this.new_file_in(dir.clone(), window, cx),
            )
        })
        .item(menu_row(
            view,
            IconName::LayoutDashboard,
            language.text("New canvas here", "Nytt canvas her"),
            move |this, window, cx| this.new_canvas_in(dir.clone(), window, cx),
        ))
        .when(is_folder, |menu| {
            let path = path.clone();
            menu.item(menu_row(
                view,
                IconName::LayoutTemplate,
                language.text("Template for new notes…", "Mal for nye notater…"),
                move |this, window, cx| {
                    this.show_template_workflows(Some(path.clone()), window, cx)
                },
            ))
        })
        .separator()
        .item(new_window_row(view, path.clone(), language))
        .when(is_note(&path) && !is_folder, |menu| {
            let path = path.clone();
            menu.item(menu_row(
                view,
                IconName::Waypoints,
                language.text("Open local graph", "Åpne lokal graf"),
                move |this, window, cx| this.open_local_graph_for(path.clone(), window, cx),
            ))
        })
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::ExternalLink,
                language.text("Open in default app", "Åpne i standardappen"),
                move |_, _, cx| crate::native_path::open_in_default_app(&path, cx),
            )
        })
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::FolderOpen,
                if cfg!(target_os = "macos") {
                    language.text("Reveal in Finder", "Vis i Finder")
                } else if cfg!(windows) {
                    language.text("Show in File Explorer", "Vis i Filutforsker")
                } else {
                    language.text("Show in file manager", "Vis i filbehandler")
                },
                move |_, _, cx| cx.reveal_path(crate::native_path::desktop(&path)),
            )
        })
        .separator()
        .item({
            let path = path.clone();
            menu_row(
                view,
                if bookmarked {
                    IconName::BookmarkMinus
                } else {
                    IconName::BookmarkPlus
                },
                if bookmarked {
                    language.text("Remove bookmark", "Fjern bokmerke")
                } else {
                    language.text("Add bookmark", "Legg til bokmerke")
                },
                move |this, _, cx| {
                    if is_folder {
                        this.toggle_folder_bookmark(path.clone(), cx)
                    } else {
                        this.toggle_star(path.clone(), cx)
                    }
                },
            )
        })
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::SquarePen,
                language.text("Rename", "Gi nytt navn"),
                move |this, window, cx| this.begin_tree_rename(path.clone(), window, cx),
            )
        })
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::FolderInput,
                language.text("Move…", "Flytt…"),
                move |this, window, cx| this.show_rename_dialog(path.clone(), window, cx),
            )
        })
        .when(!is_folder, |menu| {
            let path = path.clone();
            menu.item(menu_row(
                view,
                IconName::CopyPlus,
                language.text("Duplicate", "Dupliser"),
                move |this, _, cx| this.duplicate_file(path.clone(), cx),
            ))
        })
        // What goes to the clipboard is a group of its own.
        .separator()
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::Link,
                language.text("Copy path", "Kopier sti"),
                move |this, _, cx| this.copy_rel_path(path.clone(), cx),
            )
        })
        .item({
            let path = path.clone();
            menu_row(
                view,
                IconName::Brackets,
                language.text("Copy wikilink", "Kopier wikilenke"),
                move |this, _, cx| {
                    let target = this.vault_wikilink_target(&path, cx);
                    cx.write_to_clipboard(ClipboardItem::new_string(format!("[[{target}]]")));
                },
            )
        })
        .when(developer_tools, |menu| {
            let (tools, terminal, agent) = (path.clone(), path.clone(), path.clone());
            menu.separator()
                .item(menu_row(
                    view,
                    IconName::MessageSquareQuote,
                    language.text("Ask agent about this", "Spør agenten om dette"),
                    move |this, window, cx| {
                        this.show_panel(Panel::Agent, cx);
                        let panel = this.agent_panel.clone();
                        let path = agent.clone();
                        // Attaching a path reads the workspace to check the active vault.
                        window.defer(cx, move |window, cx| {
                            panel.update(cx, |panel, cx| {
                                panel.add_context(path, cx);
                                panel.focus_composer(window, cx);
                            })
                        });
                    },
                ))
                .item(menu_row(
                    view,
                    IconName::Wrench,
                    language.text("Run tool here…", "Kjør verktøy her…"),
                    move |this, window, cx| this.open_tools_for(Some(tools.clone()), window, cx),
                ))
                .when(is_folder, |menu| {
                    menu.item(menu_row(
                        view,
                        IconName::Terminal,
                        language.text("Open terminal here", "Åpne terminal her"),
                        move |this, window, cx| {
                            this.open_terminal_here(terminal.clone(), window, cx)
                        },
                    ))
                })
        })
        .separator()
        .item(menu_row(
            view,
            IconName::Trash,
            language.text("Move to trash…", "Flytt til papirkurven…"),
            move |this, window, cx| this.show_delete_confirm(path.clone(), window, cx),
        ))
}

#[cfg(test)]
mod tests {
    use super::vault_names;

    #[test]
    fn vaults_with_the_same_name_say_where_they_are() {
        let vaults = [
            "/Users/me/Work/Notes",
            "/Users/me/Home/Notes",
            "/Users/me/Journal",
        ];
        assert_eq!(
            vault_names(&vaults.map(Into::into)),
            ["Notes · Work", "Notes · Home", "Journal"]
        );
    }
}
