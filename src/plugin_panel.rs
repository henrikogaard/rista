//! V2 contributes only explicit palette actions and transient native dialogs.
//! Resolve against the current vault and grants again at the point of use.
use super::*;
use crate::accessibility::KeyboardStopExt as _;
use crate::extensions::v2::{self, Access, Action, Capability, Choices, Installed};
use gpui_kit::component::checkbox::Checkbox;

pub(super) fn describe_command(command: &v2::Command, lang: Language) -> String {
    let (open, close) = lang.pick(("“", "”"), ("«", "»"));
    let quoted = |verb: &str, text: &str| format!("{verb} {open}{text}{close}");
    let description = match &command.action {
        Action::Insert(text) => quoted(lang.text("Insert", "Sett inn"), text.text(lang)),
        Action::Message(text) => quoted(lang.text("Show", "Vis"), text.text(lang)),
        Action::Panel(id) => format!("{} {id}", lang.text("Open panel", "Åpne panel")),
    };
    format!("{} · {description}", command.name.text(lang))
}

/// What the Plugins list was read from disk as. Read once, then on Reload.
pub(super) struct Listing {
    root: PathBuf,
    targets: Vec<Rc<Target>>,
    errors: Vec<crate::extensions::RegistryError>,
    access: Option<Access>,
}

struct Target {
    root: PathBuf,
    item: Installed,
}

impl Target {
    fn current(&self, workspace: &Workspace, cx: &App) -> bool {
        workspace.settings.toolbar_layout.show_developer_tools
            && workspace.vault.read(cx).root.as_ref() == Some(&self.root)
            && workspace.extension_registry(cx).native.contains(&self.item)
    }

    fn label(&self, lang: Language) -> String {
        let plugin = &self.item.plugin;
        format!(
            "{} · {} · {}",
            plugin.name.text(lang),
            plugin.id,
            plugin.version
        )
    }
}

#[derive(Clone)]
pub(super) struct Invocation {
    target: Rc<Target>,
    index: usize,
}

impl Workspace {
    pub(super) fn plugin_commands(
        &self,
        installed: Vec<Installed>,
        cx: &App,
    ) -> (Vec<PaletteEntry>, Vec<CommandItem>) {
        let Some(root) = self
            .vault
            .read(cx)
            .root
            .as_ref()
            .filter(|_| !installed.is_empty())
        else {
            return Default::default();
        };
        let Ok(access) = Access::load() else {
            return Default::default();
        };
        let lang = self.settings.language;
        let mut entries = Vec::new();
        let mut items = Vec::new();
        for item in installed {
            let choices = access.choices(root, &item);
            if !choices.enabled() {
                continue;
            }
            let target = Rc::new(Target {
                root: root.clone(),
                item,
            });
            let plugin = &target.item.plugin;
            for (index, command) in plugin.commands.iter().enumerate() {
                if choices.allows(plugin, command) {
                    entries.push(PaletteEntry::Plugin(Invocation {
                        target: target.clone(),
                        index,
                    }));
                    let label = format!("{} · {}", plugin.name.text(lang), command.name.text(lang));
                    items.push(
                        CommandItem::new()
                            .label(label.clone())
                            .keywords([plugin.id.clone(), command.id.clone()])
                            .child(move |_, _| {
                                div()
                                    .id("plugin-command")
                                    .role(Role::Label)
                                    .aria_label(label.clone())
                                    .flex_1()
                                    .truncate()
                                    .child(label.clone())
                            }),
                    );
                }
            }
        }
        (entries, items)
    }

    pub(super) fn run_plugin(
        &mut self,
        invocation: Invocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Invocation { target, index } = invocation;
        let lang = self.settings.language;
        let plugin = &target.item.plugin;
        let command = &plugin.commands[index];
        let choices = Access::load()
            .map(|a| a.choices(&target.root, &target.item))
            .unwrap_or_default();
        if !target.current(self, cx) || !choices.allows(plugin, command) {
            self.note_problem(
                lang.text(
                    "Command unavailable. Reload plugins.",
                    "Kommandoen er utilgjengelig. Last inn utvidelsene på nytt.",
                ),
                cx,
            );
            return;
        }
        match &command.action {
            Action::Message(text) => self.note_status(
                format!("{} · {}", plugin.name.text(lang), text.text(lang)),
                cx,
            ),
            Action::Insert(text) => {
                let Some(doc) = self
                    .writing_document(cx)
                    .filter(|doc| {
                        let doc = doc.read(cx);
                        self.settings.view_mode != ViewMode::Preview
                            && !doc.conflict
                            && doc
                                .path
                                .canonicalize()
                                .is_ok_and(|path| path.starts_with(&target.root))
                    })
                    .cloned()
                else {
                    self.note_status(
                        lang.text(
                            "Edit a saved Markdown note in this vault first.",
                            "Åpne et lagret Markdown-notat i dette hvelvet for redigering først.",
                        ),
                        cx,
                    );
                    return;
                };
                doc.update(cx, |doc, cx| {
                    // Preserve any selected text. This capability only adds text.
                    let at = doc.editor.read(cx).selected_range().end;
                    doc.replace_live_range(at..at, text.text(lang), window, cx);
                });
            }
            Action::Panel(id) => {
                let view = plugin.views.iter().position(|v| &v.id == id);
                if let Some(index) = view {
                    PluginForm::open(
                        cx.weak_entity(),
                        target,
                        choices,
                        Some(index),
                        lang,
                        window,
                        cx,
                    );
                }
            }
        }
    }

    /// The plugins of this vault and what each may do, on the Extensions page.
    pub(crate) fn plugins_page(&mut self, cx: &mut Context<Self>) -> Div {
        let lang = self.settings.language;
        let muted = cx.theme().muted_foreground;
        let ui = Metrics::get(cx);
        let heading = lang.text("Plugins", "Programtillegg");
        let mut list = v_flex().w_full().gap_2().text_label();
        let note = |text: &'static str| div().text_color(muted).child(text);
        let root = self.vault.read(cx).root.clone();
        let blocked = if v2::safe_mode() {
            Some(lang.text(
                "Safe mode skips all third-party plugins.",
                "Sikker modus hopper over alle tredjepartsutvidelser.",
            ))
        } else if root.is_none() {
            Some(lang.text(
                "Open a vault to manage plugins.",
                "Åpne et hvelv for å administrere utvidelser.",
            ))
        } else {
            None
        };
        let title = ui
            .section(heading, cx)
            .id("plugins-heading")
            .role(Role::Heading)
            .aria_label(heading)
            .font_semibold()
            .text_color(cx.theme().foreground);
        let (Some(root), None) = (root, blocked) else {
            return list.child(title).children(blocked.map(note));
        };
        if self
            .plugin_listing
            .as_ref()
            .is_none_or(|listing| listing.root != root)
        {
            let registry = self.extension_registry(cx);
            self.plugin_listing = Some(Listing {
                targets: registry
                    .native
                    .into_iter()
                    .map(|item| {
                        Rc::new(Target {
                            root: root.clone(),
                            item,
                        })
                    })
                    .collect(),
                errors: registry.errors,
                access: Access::load().ok(),
                root: root.clone(),
            });
        }
        let listing = self.plugin_listing.as_ref().unwrap();
        list = list.child(
            h_flex()
                .w_full()
                .gap_3()
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(title)
                        .child(div().text_caption().text_color(muted).child(lang.text(
                            "Review what each plugin may do in this vault. Run enabled commands from the command palette.",
                            "Se gjennom hva hver utvidelse får gjøre i dette hvelvet. Kjør aktiverte kommandoer fra kommandopaletten.",
                        ))),
                )
                .child(
                    Button::new("reload-plugins")
                        .small()
                        .ghost()
                        .flex_none()
                        .icon(assets::IconName::RefreshCw)
                        .label(lang.text("Reload", "Last på nytt"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.plugin_listing = None;
                            cx.notify();
                        })),
                )
                .keyboard_stop(),
        );
        if listing.targets.is_empty() {
            list = list.child(
                crate::dialogs::empty_panel(
                    assets::IconName::Blocks,
                    lang.text(
                        "No plugins in this vault",
                        "Ingen utvidelser i dette hvelvet",
                    ),
                    lang.text(
                        "Install one from a catalog on the Directory tab, or put its JSON file in .rista/plugins and choose Reload.",
                        "Installer en fra en katalog på fanen Katalog, eller legg JSON-filen i .rista/plugins og velg Last på nytt.",
                    ),
                    cx,
                )
                .id("plugins-empty")
                .role(Role::Status),
            );
        }
        for (i, error) in listing.errors.iter().enumerate() {
            let text = error.text(lang);
            list = list.child(
                div()
                    .id(("plugin-error", i))
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .text_color(cx.theme().danger)
                    .child(text),
            );
        }
        let Some(access) = &listing.access else {
            let error = lang.text(
                "Could not read plugin-access.json. Plugins are disabled.",
                "Kunne ikke lese plugin-access.json. Utvidelsene er deaktivert.",
            );
            return list.child(
                div()
                    .id("access-error")
                    .role(Role::Alert)
                    .aria_label(error)
                    .text_color(cx.theme().danger)
                    .child(error),
            );
        };
        let workspace = cx.weak_entity();
        for (i, target) in listing.targets.iter().enumerate() {
            let choices = access.choices(&root, &target.item);
            let status = if access.changed(&root, &target.item) {
                lang.text(
                    "Changed · review update",
                    "Endret · se gjennom oppdateringen",
                )
            } else if choices.enabled() {
                lang.text("Enabled", "Aktivert")
            } else {
                lang.text("Disabled", "Deaktivert")
            };
            let label = target.label(lang);
            let review = lang.text("Review…", "Se gjennom…");
            let target = target.clone();
            let workspace = workspace.clone();
            list = list.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_medium().child(label.clone()))
                            .child(div().text_caption().text_color(muted).child(status)),
                    )
                    .child(
                        Button::new(("review-plugin", i))
                            .small()
                            .label(review)
                            .accessibility_label(format!("{review} {label} · {status}"))
                            .on_click(move |_, window, cx| {
                                PluginForm::open(
                                    workspace.clone(),
                                    target.clone(),
                                    choices.clone(),
                                    None,
                                    lang,
                                    window,
                                    cx,
                                );
                            }),
                    )
                    .keyboard_stop(),
            );
        }
        list
    }
}

struct PluginForm {
    workspace: WeakEntity<Workspace>,
    target: Rc<Target>,
    original: Choices,
    draft: Choices,
    view: Option<usize>,
    language: Language,
    removing: bool,
    error: Option<&'static str>,
}

impl PluginForm {
    fn open(
        workspace: WeakEntity<Workspace>,
        target: Rc<Target>,
        original: Choices,
        view: Option<usize>,
        language: Language,
        window: &mut Window,
        cx: &mut App,
    ) {
        let title = match view {
            Some(index) => format!(
                "{} · {}",
                target.item.plugin.name.text(language),
                target.item.plugin.views[index].name.text(language)
            ),
            None => language
                .text("Plugin access", "Tilgang for utvidelsen")
                .to_owned(),
        };
        let form = cx.new(|_| Self {
            workspace,
            target,
            draft: original.clone(),
            original,
            view,
            language,
            removing: false,
            error: None,
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .named_dialog(title.clone(), DialogSize::Medium, language, cx)
                .on_ok(|_, _, _| false)
                .child(form.clone())
        });
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.language;
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        if !self.target.current(workspace.read(cx), cx) {
            self.error = Some(lang.text(
                "Plugin or vault changed. Reload plugins.",
                "Utvidelsen eller hvelvet er endret. Last inn utvidelsene på nytt.",
            ));
            cx.notify();
            return;
        }
        let result = if self.removing {
            self.target.item.remove()
        } else {
            Access::save(
                &self.target.root,
                &self.target.item,
                &self.original,
                self.draft.clone(),
            )
        };
        if result.is_err() {
            self.error = Some(lang.text(
                "Could not apply changes. Reload and check file access.",
                "Kunne ikke lagre endringene. Last inn på nytt og sjekk filtilgangen.",
            ));
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        workspace.update(cx, |ws, cx| {
            ws.palette_sections.clear();
            // The list on the Extensions page reads the new grants.
            ws.plugin_listing = None;
            ws.refocus(window, cx);
            cx.notify();
        });
    }
}

impl Render for PluginForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let plugin = &self.target.item.plugin;
        let muted = cx.theme().muted_foreground;
        let view = self.view.map(|i| &plugin.views[i]);
        let mut body = v_flex().w_full().gap_2().text_label();
        if let Some(view) = view {
            let text = view.body.text(lang).to_owned();
            body = body.child(
                div()
                    .id("plugin-body")
                    .role(Role::Label)
                    .aria_value(text.clone())
                    .child(text),
            );
        } else {
            body = body
                .child(div().font_semibold().child(self.target.label(lang)))
                .child(
                    div().text_caption().text_color(muted).child(
                        crate::native_path::desktop(&self.target.item.path)
                            .display()
                            .to_string(),
                    ),
                );
            if self.removing {
                body = body.child(lang.text(
                    "Move this manifest into a backup folder and clear its permissions and settings in every vault? Notes stay unchanged.",
                    "Flytte dette manifestet til en sikkerhetskopimappe og fjerne tilganger og innstillinger i alle hvelv? Notatene forblir uendret."
                ));
            } else {
                body = body.child(lang.text(
                    "Choose permissions for this vault. Actions run only when selected. Plugins cannot launch programs or read your notes.",
                    "Velg tilganger for dette hvelvet. Handlingene kjører bare når du velger dem. Utvidelser kan ikke starte programmer eller lese notatene dine."
                ));
                for (i, &permission) in plugin.permissions.iter().enumerate() {
                    let label = permission.description(lang);
                    body = body.child(
                        Checkbox::new(("plugin-permission", i))
                            .label(label)
                            .accessibility_label(label)
                            .checked(self.draft.permissions.contains(&permission))
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if *checked {
                                    this.draft.permissions.insert(permission);
                                } else {
                                    this.draft.permissions.remove(&permission);
                                }
                                cx.notify();
                            })),
                    );
                }
                body = body.child(
                    div()
                        .mt_2()
                        .font_semibold()
                        .child(lang.text("Commands", "Kommandoer")),
                );
                for command in &plugin.commands {
                    body = body.child(div().text_caption().child(describe_command(command, lang)));
                }
            }
        }
        let mut can_configure = false;
        if !self.removing && self.draft.permissions.contains(&Capability::Settings) {
            for (i, setting) in plugin.settings.iter().enumerate() {
                if view.is_some_and(|v| !v.settings.contains(&setting.id)) {
                    continue;
                }
                if !can_configure {
                    body = body.child(
                        div()
                            .mt_2()
                            .font_semibold()
                            .child(lang.text("Settings", "Innstillinger")),
                    );
                    can_configure = true;
                }
                let key = setting.id.clone();
                let name = setting.name.text(lang).to_owned();
                body = body.child(
                    Checkbox::new(("plugin-setting", i))
                        .label(name.clone())
                        .accessibility_label(name)
                        .checked(self.draft.value(setting))
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.draft.values.insert(key.clone(), *checked);
                            cx.notify();
                        })),
                );
            }
        }
        let mut actions = h_flex().w_full().flex_wrap().gap_2().justify_end();
        if view.is_none() && !self.removing {
            actions = actions.child(
                Button::new("remove-plugin")
                    .small()
                    .ghost()
                    .label(lang.text("Remove…", "Fjern…"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.removing = true;
                        this.error = None;
                        cx.notify();
                    })),
            );
            let disable = if self.original.enabled() {
                lang.text("Disable", "Deaktiver")
            } else {
                lang.text("Deny", "Avslå")
            };
            actions = actions.child(Button::new("deny-plugin").small().label(disable).on_click(
                cx.listener(|this, _, window, cx| {
                    this.draft = this.original.clone();
                    this.draft.permissions.clear();
                    this.save(window, cx);
                }),
            ));
        }
        if view.is_none() || can_configure {
            let save = if self.removing {
                lang.text("Confirm removal", "Bekreft fjerning")
            } else if self.original.enabled() {
                lang.text("Save", "Lagre")
            } else {
                lang.text("Enable", "Aktiver")
            };
            actions = actions.child(
                Button::new("save-plugin")
                    .primary()
                    .small()
                    .label(save)
                    .disabled(!self.removing && !self.draft.enabled())
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );
        }
        v_flex()
            .w_full()
            .gap_3()
            .child(
                body.max_h(px(420.).min(window.viewport_size().height - px(220.)))
                    .overflow_y_scrollbar(),
            )
            .when_some(self.error, |el, message| {
                el.child(
                    div()
                        .id("plugin-save-error")
                        .role(Role::Alert)
                        .aria_label(message)
                        .text_label()
                        .text_color(cx.theme().danger)
                        .child(message),
                )
            })
            .child(actions)
    }
}
