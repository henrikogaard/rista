use super::*;
use crate::extensions::{self, Launcher, Localized, WorkingDirectory};

pub(super) struct TerminalTab {
    pub id: usize,
    pub terminal: Entity<crate::terminal::Terminal>,
    pub name: String,
    pub cwd: PathBuf,
}

impl Workspace {
    pub(super) fn on_toggle_terminal(
        &mut self,
        _: &ToggleTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active_terminal.and_then(|ix| self.terminals.get(ix)) {
            self.terminal_visible = !self.terminal_visible;
            if self.terminal_visible {
                tab.terminal.focus_handle(cx).focus(window, cx);
            } else {
                self.focus_handle.focus(window, cx);
            }
            cx.notify();
        } else {
            self.confirm_tool(self.shell_launcher(), window, cx);
        }
    }

    fn shell_launcher(&self) -> Launcher {
        Launcher {
            id: "shell".into(),
            name: Localized {
                en: "Shell".into(),
                nb: "Skall".into(),
            },
            program: if !self.settings.terminal_shell.trim().is_empty() {
                self.settings.terminal_shell.trim().to_string()
            } else if cfg!(windows) {
                "powershell.exe".into()
            } else {
                std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
            },
            args: if cfg!(windows) {
                vec!["-NoLogo".into()]
            } else {
                vec!["-l".into(), "-i".into()]
            },
            working_directory: WorkingDirectory::Folder,
        }
    }

    pub(super) fn extension_registry(&self, cx: &App) -> extensions::Registry {
        let root = self.vault.read(cx).root.as_deref();
        extensions::Registry::load(&extensions::user_dir(), root)
    }

    pub(super) fn tool_launchers(&self, plugins: Vec<extensions::Manifest>) -> Vec<Launcher> {
        let mut tools = vec![self.shell_launcher()];
        tools.extend(extensions::bundled_launchers());
        tools.extend(plugins.into_iter().flat_map(|p| p.commands));
        tools
    }

    pub(super) fn on_open_tools(
        &mut self,
        _: &OpenTools,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tools_for(None, window, cx);
    }

    pub(super) fn open_tools_for(
        &mut self,
        context: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let registry = self.extension_registry(cx);
        let tools = self.tool_launchers(registry.plugins);
        let errors = registry.errors;
        let view = cx.entity();
        let language = self.settings.language;
        window.open_dialog(cx, move |dialog, _, cx| {
            let mut content = v_flex().gap_3()
                .child(div().text_label().text_color(cx.theme().muted_foreground).child(language.text(
                    "Run installed command-line tools in a native terminal. Nothing runs until you confirm. JSON extensions reload each time this panel opens.",
                    "Kjør installerte kommandolinjeverktøy i en innebygd terminal. Ingenting kjører før du bekrefter. JSON-utvidelser lastes på nytt når panelet åpnes.")))
                .child(h_flex().gap_2().flex_wrap()
                    .child(Button::new("plugins-manage").small()
                        .label(language.text("Manage plugins…", "Administrer utvidelser…"))
                        .on_click({ let view = view.clone(); move |_, window, cx| {
                            window.close_dialog(cx);
                            view.update(cx, |this, cx| this.open_plugins(window, cx));
                        }}))
                    .child(Button::new("plugins-folder").ghost().small().icon(assets::IconName::FolderOpen)
                        .label(language.text("Open extensions folder", "Åpne utvidelsesmappen"))
                        .on_click({ let view = view.clone(); move |_, _, cx| {
                            let dir = extensions::user_dir();
                            if std::fs::create_dir_all(&dir).is_ok() { cx.reveal_path(&dir); }
                            else { view.update(cx, |this, cx| this.note_status(this.tr("Could not open extensions folder", "Kunne ikke åpne utvidelsesmappen"), cx)); }
                        }}))
                    .child(Button::new("plugins-reload").ghost().small().icon(assets::IconName::RefreshCw)
                        .label(language.text("Reload", "Last på nytt"))
                        .on_click({ let view = view.clone(); let context = context.clone(); move |_, window, cx| { window.close_dialog(cx); view.update(cx, |this, cx| this.open_tools_for(context.clone(), window, cx)); }})));
            let browse = language.text("Plugin directory…", "Utvidelseskatalog…");
            content = content.child(h_flex().gap_2()
                .child(Button::new("plugin-directory").small().label(browse).accessibility_label(browse)
                    .on_click({ let view = view.clone(); move |_, window, cx| {
                        window.close_dialog(cx);
                        view.update(cx, |this, cx| this.open_plugin_directory(window, cx));
                    }}))
                .child(div().flex_1().min_w_0().text_caption().text_color(cx.theme().muted_foreground)
                    .child(language.text("Browse a local catalog or restore a previous version.",
                        "Bla i en lokal katalog eller gjenopprett en tidligere versjon."))));
            if let Some(context) = &context {
                content = content.child(div().text_caption().text_color(cx.theme().muted_foreground).child(context.display().to_string()));
            }
            for (ix, tool) in tools.iter().enumerate() {
                content = content.child(h_flex().w_full().gap_3().items_center()
                    .child(Icon::new(assets::IconName::Terminal).size_4().text_color(cx.theme().muted_foreground))
                    .child(v_flex().flex_1().min_w_0().child(div().text_label().child(tool.name.text(language).to_string()))
                        .child(div().text_caption().truncate().text_color(cx.theme().muted_foreground).child(tool.program.clone())))
                    .child(Button::new(("launch-tool", ix)).ghost().small().label(language.text("Launch…", "Start…"))
                        .on_click({ let view = view.clone(); let tool = tool.clone(); let context = context.clone(); move |_, window, cx| {
                            window.close_dialog(cx); view.update(cx, |this, cx| this.confirm_tool_in(tool.clone(), context.clone(), window, cx));
                        }})));
            }
            if !errors.is_empty() {
                content = content.child(div().text_label().text_color(cx.theme().warning).child(format!("{} ({})",
                    language.text("Some extensions could not be loaded", "Noen utvidelser kunne ikke lastes"), errors.len())));
                for error in errors.iter().take(8) {
                    content = content.child(div().text_caption().child(error.text(language)));
                }
            }
            dialog.named_dialog(language.text("Tools & extensions", "Verktøy og utvidelser"), DialogSize::Medium, language, cx)
                .child(div().id("tools-scroll").max_h(px(470.)).overflow_y_scroll().child(content))
        });
    }

    pub(super) fn confirm_tool(
        &mut self,
        tool: Launcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_tool_in(tool, None, window, cx);
    }

    pub(super) fn open_terminal_here(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_tool_in(self.shell_launcher(), Some(folder), window, cx);
    }

    fn confirm_tool_in(
        &mut self,
        tool: Launcher,
        context: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.vault.read(cx).root.clone() else {
            self.note_status(
                self.tr(
                    "Open a vault before launching a tool",
                    "Åpne et hvelv før du starter et verktøy",
                ),
                cx,
            );
            return;
        };
        let file = match &context {
            Some(path) if path.is_file() => Some(path.clone()),
            Some(_) => None,
            None if self.folder.is_some() => None,
            None => self.active_doc().map(|d| d.read(cx).path.clone()),
        };
        let folder = context
            .map(|path| {
                if path.is_file() {
                    path.parent().unwrap_or(&root).to_path_buf()
                } else {
                    path
                }
            })
            .unwrap_or_else(|| {
                self.folder
                    .as_ref()
                    .map(|p| p.path.clone())
                    .or_else(|| {
                        self.active_doc()
                            .and_then(|d| d.read(cx).path.parent().map(Path::to_path_buf))
                    })
                    .filter(|p| p.starts_with(&root))
                    .unwrap_or_else(|| root.clone())
            });
        let cwd = match tool.working_directory {
            WorkingDirectory::Vault => root.clone(),
            WorkingDirectory::Folder => folder.clone(),
        };
        let Ok(cwd) = cwd.canonicalize() else {
            self.note_status(
                self.tr(
                    "Working folder is unavailable",
                    "Arbeidsmappen er utilgjengelig",
                ),
                cx,
            );
            return;
        };
        if !cwd.starts_with(&root) {
            self.note_status(
                self.tr(
                    "Working folder must be inside the vault",
                    "Arbeidsmappen må være i hvelvet",
                ),
                cx,
            );
            return;
        }
        let args = match expand_tool_args(&tool.args, &root, &folder, file.as_deref()) {
            Some(args) => args,
            None => {
                self.note_status(
                    self.tr(
                        "This tool requires a selected or open file",
                        "Dette verktøyet krever en valgt eller åpen fil",
                    ),
                    cx,
                );
                return;
            }
        };
        let program = tool.program.clone();
        let title = tool.name.text(self.settings.language).to_string();
        let language = self.settings.language;
        let view = cx.entity();
        let command = crate::dialogs::command_line(
            std::iter::once(program.as_str()).chain(args.iter().map(String::as_str)),
        );
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let cwd = cwd.clone();
            let program = program.clone();
            let args = args.clone();
            let title = title.clone();
            let root = root.clone();
            let view = view.clone();
            dialog
                .question(
                    match language {
                        Language::English => format!("Start {title}?"),
                        Language::Norwegian => format!("Starte {title}?"),
                    },
                    language.text("Start", "Start"),
                    ButtonVariant::Primary,
                    language,
                    cx,
                )
                .description(language.text(
                    "It can read and change files and use the network, just like you can. The folder below is where it starts, not a limit.",
                    "Det kan lese og endre filer og bruke nettverket, akkurat som deg. Mappen under er bare der det starter, ikke en grense.",
                ))
                .child(crate::dialogs::facts(
                    [
                        (language.text("Command", "Kommando"), command.clone()),
                        (
                            language.text("Starts in", "Starter i"),
                            crate::dialogs::home_path(&cwd),
                        ),
                    ],
                    cx,
                ))
                .on_ok(move |_, window, cx| {
                    // Avoid the animated close restoring focus after the terminal opens.
                    window.close_dialog(cx);
                    view.update(cx, |this, cx| {
                        if this.vault.read(cx).root.as_ref() != Some(&root) { return; }
                        match crate::terminal_session::Session::spawn(&program, &args, &cwd) {
                            Ok(session) => {
                                let terminal = cx.new(|cx| crate::terminal::Terminal::new(session, &this.settings, cx));
                                let focus = terminal.focus_handle(cx);
                                window.on_next_frame(move |window, cx| focus.focus(window, cx));
                                this.next_terminal_id += 1;
                                this.terminals.push(TerminalTab { id: this.next_terminal_id, terminal, name: title.clone(), cwd: cwd.clone() });
                                this.active_terminal = Some(this.terminals.len() - 1);
                                this.terminal_visible = true;
                                this.zen = false;
                                cx.notify();
                            },
                            Err(_) => this.note_status(this.tr("Could not launch tool. Check that it is installed and its executable path is correct.", "Kunne ikke starte verktøyet. Kontroller at det er installert og at programstien er riktig."), cx),
                        }
                    }); false
                })
        });
    }

    pub(super) fn render_terminal_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(active) = self.active_terminal.and_then(|ix| self.terminals.get(ix)) else {
            return div().into_any_element();
        };
        let terminal = active.terminal.clone();
        let tabs = self.terminals.iter().map(|tab| {
            let id = tab.id;
            Self::content_tab(
                format!(
                    "{} {} · {}",
                    tab.name,
                    id,
                    tab.cwd.file_name().unwrap_or_default().to_string_lossy()
                ),
                assets::IconName::Terminal,
            )
            .suffix(
                Button::new(("close-terminal", id))
                    .ghost()
                    .xsmall()
                    .icon(assets::IconName::Close)
                    .tooltip(self.tr(
                        "Close terminal (stops process)",
                        "Lukk terminalen (stopper prosessen)",
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_terminal(id, window, cx);
                    })),
            )
        });
        v_flex()
            .size_full()
            .bg(cx.theme().group_box)
            .rounded(cx.theme().radius_lg)
            .overflow_hidden()
            .child(
                h_flex()
                    .h_9()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .child(
                        div().flex_1().min_w_0().child(
                            TabBar::new("terminal-tabs")
                                .segmented()
                                .small()
                                .bg(cx.theme().transparent)
                                .selected_index(self.active_terminal.unwrap_or(0))
                                .children(tabs)
                                .on_click(cx.listener(|this, &ix, window, cx| {
                                    if let Some(tab) = this.terminals.get(ix) {
                                        this.active_terminal = Some(ix);
                                        tab.terminal.focus_handle(cx).focus(window, cx);
                                        cx.notify();
                                    }
                                })),
                        ),
                    )
                    .child(
                        Button::new("terminal-new")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::Plus)
                            .tooltip(self.tr("New terminal", "Ny terminal"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_tool(this.shell_launcher(), window, cx);
                            })),
                    )
                    .child(
                        Button::new("terminal-tools")
                            .ghost()
                            .small()
                            .label(self.tr("Tools…", "Verktøy…"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_open_tools(&OpenTools, window, cx)
                            })),
                    )
                    .child(
                        Button::new("terminal-start-folder")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::FolderOpen)
                            .tooltip(self.tr(
                                "Reveal launch folder (shell cd does not change this)",
                                "Vis startmappe (cd i skallet endrer ikke denne)",
                            ))
                            .on_click(cx.listener({
                                let cwd = active.cwd.clone();
                                move |this, _, window, cx| {
                                    this.open_folder_page(cwd.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("terminal-copy")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::Copy)
                            .tooltip(self.tr("Copy visible output", "Kopier synlig utdata"))
                            .on_click({
                                let terminal = terminal.clone();
                                move |_, _, cx| terminal.update(cx, |t, cx| t.copy_output(cx))
                            }),
                    )
                    .child(
                        Button::new("terminal-interrupt")
                            .ghost()
                            .small()
                            .label("Ctrl+C")
                            .on_click({
                                let terminal = terminal.clone();
                                move |_, _, cx| terminal.update(cx, |t, cx| t.interrupt(cx))
                            }),
                    )
                    .child(
                        Button::new("terminal-stop")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::Square)
                            .tooltip(self.tr("Stop process", "Stopp prosessen"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(tab) =
                                    this.active_terminal.and_then(|ix| this.terminals.get(ix))
                                {
                                    this.close_terminal(tab.id, window, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("terminal-hide")
                            .ghost()
                            .xsmall()
                            .icon(assets::IconName::ChevronDown)
                            .tooltip(self.tr(
                                "Hide terminal (keeps running)",
                                "Skjul terminalen (fortsetter å kjøre)",
                            ))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_toggle_terminal(&ToggleTerminal, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .text_caption()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(active.cwd.display().to_string()),
            )
            .child(div().flex_1().min_h_0().px_3().pb_2().child(terminal))
            .into_any_element()
    }

    fn close_terminal(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.terminals.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.terminals.remove(ix);
        self.active_terminal =
            active_after_close(self.active_terminal.unwrap_or(0), ix, self.terminals.len());
        if let Some(tab) = self.active_terminal.and_then(|ix| self.terminals.get(ix)) {
            tab.terminal.focus_handle(cx).focus(window, cx);
        } else {
            self.terminal_visible = false;
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }
}

fn active_after_close(active: usize, removed: usize, remaining: usize) -> Option<usize> {
    if remaining == 0 {
        None
    } else {
        Some(if removed < active { active - 1 } else { active }.min(remaining - 1))
    }
}

fn expand_tool_args(
    args: &[String],
    vault: &Path,
    folder: &Path,
    file: Option<&Path>,
) -> Option<Vec<String>> {
    args.iter()
        .map(|arg| {
            if arg.contains("{{file}}") && file.is_none() {
                return None;
            }
            Some(
                arg.replace("{{vault}}", &vault.to_string_lossy())
                    .replace("{{folder}}", &folder.to_string_lossy())
                    .replace(
                        "{{file}}",
                        &file.map(|p| p.to_string_lossy()).unwrap_or_default(),
                    ),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::expand_tool_args;
    use std::path::Path;
    #[test]
    fn closing_tabs_preserves_selection_or_selects_a_neighbor() {
        assert_eq!(super::active_after_close(2, 0, 2), Some(1));
        assert_eq!(super::active_after_close(0, 2, 2), Some(0));
        assert_eq!(super::active_after_close(1, 1, 2), Some(1));
        assert_eq!(super::active_after_close(2, 2, 2), Some(1));
        assert_eq!(super::active_after_close(0, 0, 0), None);
    }
    #[test]
    fn context_remains_literal_arguments_and_requires_active_file() {
        let args = vec!["{{file}}".into(), "{{vault}}".into()];
        assert!(expand_tool_args(&args, Path::new("/v"), Path::new("/v"), None).is_none());
        assert_eq!(
            expand_tool_args(
                &args,
                Path::new("/my vault"),
                Path::new("/my vault"),
                Some(Path::new("/my vault/$(touch pwned).md"))
            )
            .unwrap(),
            ["/my vault/$(touch pwned).md", "/my vault"]
        );
    }
}
