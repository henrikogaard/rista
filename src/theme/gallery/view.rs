//! The gallery is a page of the settings window. The sample is isolated.
//! Trying a palette switches only this window's snapshot, so an unrelated save
//! cannot accidentally persist the preview. The settings window covers the
//! note, so a preview leaves it and keeps a strip at the bottom instead.
use super::store::{Failure, Gallery};
use super::{browse, change, pair, theme, Change, Item, Language, Style, BASES, MODES};
use crate::accessibility::ActionExt;
use crate::app::Workspace;
use crate::settings::{config_dir, Appearance};
use crate::workspace_design::Metrics;
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, Theme, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

struct Browser {
    workspace: WeakEntity<Workspace>,
    lang: Language,
    search: Entity<InputState>,
    gallery: Gallery,
    mode: Option<usize>,
    style: Option<Style>,
    matches: Vec<usize>,
    selected: usize,
    side: usize,
    scroll: ScrollHandle,
    preview: bool,
    /// The preview strip is up, and the settings window is closed.
    strip: bool,
    /// The settings window was on the app defaults when the strip took over.
    app_defaults: bool,
    preview_focus: FocusHandle,
    confirm_remove: bool,
    status: Option<&'static str>,
}

impl Focusable for Browser {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.strip {
            self.preview_focus.clone()
        } else {
            self.search.read(cx).focus_handle(cx)
        }
    }
}

/// The gallery as a page of the settings window.
pub(crate) fn page(
    ws: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyView {
    let lang = ws.language();
    let workspace = cx.weak_entity();
    // Coming back from a preview, the palette that was tried is still chosen.
    let back = ws.gallery_return.take();
    let search = cx.new(|cx| {
        InputState::new(window, cx).placeholder(lang.text(
            "Search themes, creators or licences…",
            "Søk etter tema, skaper eller lisens…",
        ))
    });
    cx.new(|cx: &mut Context<Browser>| {
        cx.subscribe_in(&search, window, |view, _, event, window, cx| match event {
            InputEvent::Change => view.filter(None, cx),
            InputEvent::PressEnter { .. } => view.try_on(window, cx),
            _ => {}
        })
        .detach();
        cx.on_release(|view, cx| view.cancel(cx)).detach();
        let mut view = Browser {
            workspace,
            lang,
            search: search.clone(),
            gallery: browse(&config_dir()),
            mode: None,
            style: None,
            matches: Vec::new(),
            selected: 0,
            side: usize::from(!cx.theme().is_dark()),
            scroll: ScrollHandle::new(),
            preview: false,
            strip: false,
            app_defaults: false,
            preview_focus: cx.focus_handle(),
            confirm_remove: false,
            status: None,
        };
        let (keep, side) = match &back {
            Some((id, side)) => (id.as_str(), Some(*side)),
            None => ("tidepool", None),
        };
        view.filter(Some(keep), cx);
        if let Some(side) = side.filter(|&side| {
            view.current()
                .is_some_and(|item| item.entry.variant(MODES[side]).is_some())
        }) {
            view.side = side;
        }
        view
    })
    .into()
}

impl Browser {
    fn current(&self) -> Option<&Item> {
        self.matches
            .get(self.selected)
            .map(|&i| &self.gallery.items[i])
    }

    fn filter(&mut self, keep: Option<&str>, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value();
        self.matches = self
            .gallery
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.entry
                    .matches(&query, self.mode.map(|i| MODES[i]), self.style)
            })
            .map(|(i, _)| i)
            .collect();
        let index = self
            .matches
            .iter()
            .position(|&i| Some(self.gallery.items[i].entry.id.as_str()) == keep)
            .unwrap_or_default();
        self.select(index, cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index;
        self.status = None;
        self.confirm_remove = false;
        self.side = self.mode.unwrap_or(usize::from(!cx.theme().is_dark()));
        if let Some(item) = self.current() {
            if item.entry.variant(MODES[self.side]).is_none() {
                self.side = 1 - self.side;
            }
            self.scroll.scroll_to_item(index);
        }
        cx.notify();
    }

    fn try_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self
            .current()
            .and_then(|i| i.entry.variant(MODES[self.side]))
            .cloned()
        else {
            return;
        };
        let Ok(mut config) = serde_json::from_value::<theme::ThemeConfig>(v.clone()) else {
            return;
        };
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        ws.update(cx, |ws, cx| {
            if let Some(snippets) = cx.try_global::<crate::style_snippets::StyleSnippetCatalog>() {
                config = crate::style_snippets::patch_theme(
                    &config,
                    &snippets.snapshot,
                    &ws.settings().enabled_style_snippets,
                    self.side == 0,
                );
            }
            Theme::update(cx, |t| t.apply_config(&Rc::new(config)));
            crate::apply_ui_settings(ws.settings(), cx);
            ws.window_theme = theme::Snapshot::current(Some(v), ws.settings(), cx);
            ws.retheme_previews(cx);
            cx.notify();
        });
        self.confirm_remove = false;
        self.preview = true;
        if !std::mem::replace(&mut self.strip, true) {
            self.open_strip(&ws, window, cx);
        }
        let focus = self.preview_focus.clone();
        window.on_next_frame(move |window, cx| focus.focus(window, cx));
        cx.notify();
    }

    /// Leave the settings window, which covers the note, and keep only a
    /// strip along the bottom while the palette is tried on.
    fn open_strip(&mut self, ws: &Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) {
        self.app_defaults = ws.update(cx, |ws, cx| {
            let app_defaults = ws.settings_on_app_defaults(cx);
            ws.close_settings(window, cx);
            app_defaults
        });
        let browser = cx.entity();
        window.open_dialog(cx, move |dialog, window, _| {
            let size = window.viewport_size();
            let view = browser.clone();
            dialog
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| {
                    view.update(cx, |view, cx| view.cancel(cx));
                })
                .child(browser.clone())
                .overlay(false)
                .close_button(false)
                .overlay_closable(false)
                .margin_top((size.height - px(150.)).max(px(12.)))
                .w(px(554.))
        });
    }

    /// Back to the gallery page, with the palette that was tried still chosen
    /// and the settings still on the app defaults or the vault, as they were.
    fn back_to_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel(cx);
        let back = self
            .current()
            .map(|item| (item.entry.id.clone(), self.side));
        let app_defaults = self.app_defaults;
        let workspace = self.workspace.clone();
        window.close_dialog(cx);
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |ws, cx| {
                ws.gallery_return = back;
                ws.open_settings_at(Some(crate::settings_panel::Target::GALLERY), window, cx);
                if app_defaults {
                    ws.edit_app_defaults(window, cx);
                }
            });
        });
    }

    fn cancel(&mut self, cx: &mut App) {
        if std::mem::take(&mut self.preview) {
            let _ = self.workspace.update(cx, |ws, cx| {
                ws.window_theme = theme::Snapshot::capture(ws.settings(), cx);
                ws.retheme_previews(cx);
                cx.notify();
            });
        }
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.current() else { return };
        let Some(variant) = item.entry.variant(MODES[self.side]) else {
            return;
        };
        let name = variant["name"].as_str().unwrap().to_owned();
        let root = config_dir();
        let catalog = theme::load_catalog(&root.join("themes"));
        if !browse(&root).items.contains(item) || catalog.sources.get(&name) != Some(variant) {
            self.status = Some(self.lang.text(
                "Palette changed or name in use. Reopen the gallery.",
                "Paletten er endret eller navnet er i bruk. Åpne galleriet på nytt.",
            ));
            cx.notify();
            return;
        }
        cx.set_global(catalog);
        let _ = self.workspace.update(cx, |ws, cx| {
            let mut settings = ws.preference_settings(cx).clone();
            if self.side == 0 {
                settings.dark_theme = name;
                settings.appearance = Appearance::Dark;
            } else {
                settings.light_theme = name;
                settings.appearance = Appearance::Light;
            }
            ws.apply_preference_settings(settings, window, cx);
        });
        self.status = Some(self.lang.text(
            "In use. Appearance lists it with your other palettes.",
            "I bruk. Utseende viser den sammen med de andre palettene.",
        ));
        cx.notify();
    }

    fn commit(&mut self, action: Change, cx: &mut Context<Self>) {
        let Some(item) = self.current() else { return };
        let id = item.entry.id.clone();
        let root = config_dir();
        let result = change(&root, item, action);
        let l = self.lang;
        let side = self.side;
        self.gallery = browse(&root);
        self.filter(Some(&id), cx);
        if self
            .current()
            .is_some_and(|i| i.entry.variant(MODES[side]).is_some())
        {
            self.side = side;
        }
        self.status = Some(match result {
            Ok(()) => {
                theme::install_themes(cx);
                match action {
                    Change::Install => l.text("Installed. Choose a variant to use it.", "Installert. Velg en variant for å ta den i bruk."),
                    Change::Update => l.text("Updated. You can revert to the previous version.", "Oppdatert. Du kan gå tilbake til forrige versjon."),
                    Change::Remove => l.text("Removed. Missing palettes fall back to Graphite.", "Fjernet. Graphite erstatter manglende paletter."),
                    Change::Revert => l.text("Previous version restored.", "Forrige versjon er gjenopprettet."),
                    Change::Restore => l.text("Original restored. Any edits are in a .backup file.", "Originalen er gjenopprettet. Eventuelle endringer ligger i en .backup-fil."),
                }
            }
            Err(Failure::Collision) => l.text("Name or file already in use. Keep the original and rename the new palette.", "Navnet eller filen er i bruk. Behold originalen og gi den nye paletten et annet navn."),
            Err(Failure::Changed) => l.text("Files changed. Review the refreshed gallery.", "Filene er endret. Se gjennom det oppdaterte galleriet."),
            Err(Failure::Write) => l.text("Could not save. Check the gallery folder and file permissions.", "Kunne ikke lagre. Sjekk gallerimappen og filrettighetene."),
        });
        cx.notify();
    }
}

fn side_name(side: usize, l: Language) -> &'static str {
    if side == 0 {
        l.text("Night", "Natt")
    } else {
        l.text("Day", "Dag")
    }
}

impl Browser {
    fn filters(&self, cx: &Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let ui = Metrics::get(cx);
        let all = l.text("All", "Alle");
        let modes =
            h_flex()
                .gap_1()
                .children(
                    [None, Some(0), Some(1)]
                        .into_iter()
                        .enumerate()
                        .map(|(i, mode)| {
                            let label = mode.map_or(all, |s| side_name(s, l));
                            ui.choice(
                                Button::new(("gallery-mode", i))
                                    .small()
                                    .ghost()
                                    .label(label)
                                    .accessibility_label(format!(
                                        "{} · {label}",
                                        l.text("Appearance", "Utseende")
                                    ))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.mode = mode;
                                        view.filter(None, cx);
                                    })),
                                mode == self.mode,
                                cx,
                            )
                        }),
                );
        let styles = h_flex().gap_1().children(
            [
                None,
                Some(Style::Cool),
                Some(Style::Warm),
                Some(Style::Quiet),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, style)| {
                let label = style.map_or(all, |s| s.label(l));
                ui.choice(
                    Button::new(("gallery-style", i))
                        .small()
                        .ghost()
                        .label(label)
                        .accessibility_label(format!("{} · {label}", l.text("Style", "Stil")))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.style = style;
                            view.filter(None, cx);
                        })),
                    style == self.style,
                    cx,
                )
            }),
        );
        let name = |text: &'static str| {
            div()
                .text_caption()
                .text_color(cx.theme().muted_foreground)
                .child(text)
        };
        h_flex()
            .flex_none()
            .flex_wrap()
            .gap_x_3()
            .gap_y_1()
            .child(
                h_flex()
                    .gap_1()
                    .child(name(l.text("Appearance", "Utseende")))
                    .child(modes),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(name(l.text("Style", "Stil")))
                    .child(styles),
            )
    }

    fn variants(&self, item: &Item, cx: &Context<Self>) -> impl IntoElement {
        let ui = Metrics::get(cx);
        h_flex()
            .gap_1()
            .children(MODES.iter().enumerate().filter_map(|(i, mode)| {
                let variant = item.entry.variant(mode)?;
                Some(
                    ui.choice(
                        Button::new(("gallery-variant", i))
                            .small()
                            .ghost()
                            .label(side_name(i, self.lang))
                            .accessibility_label(variant["name"].as_str().unwrap().to_owned())
                            .on_click(cx.listener(move |view, _, w, cx| {
                                view.side = i;
                                view.confirm_remove = false;
                                if view.preview {
                                    view.try_on(w, cx);
                                }
                                cx.notify();
                            })),
                        i == self.side,
                        cx,
                    ),
                )
            }))
    }

    fn card(&self, index: usize, item: &Item, cx: &Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let entry = &item.entry;
        let side = if entry.variant(MODES[self.side]).is_some() {
            self.side
        } else {
            1 - self.side
        };
        let variant = entry.variant(MODES[side]).unwrap();
        let swatch = |key| pair::color(variant, key, &BASES[side]);
        let modes = if entry.themes.len() == 2 {
            l.text("Night + Day", "Natt + dag")
        } else {
            side_name(side, l)
        };
        let summary = format!("{} · {modes}", entry.style.label(l));
        let selected = self.selected == index;
        let theme = cx.theme().colors;
        let state = match item.revision() {
            Some(_) if item.modified() => l.text("Edited", "Endret"),
            Some(r) if r < entry.revision => l.text("Update", "Oppdater"),
            Some(_) => l.text("Installed", "Installert"),
            None => "",
        };
        v_flex()
            .id(("gallery-card", index))
            .named_action(format!("{} · {summary} {state}", entry.name), theme.ring)
            .aria_selected(selected)
            .cursor_pointer()
            .flex_none()
            .w_full()
            .rounded_md()
            .border_1()
            .border_color(if selected { theme.ring } else { theme.border })
            .hover(move |s| s.bg(theme.muted))
            .p_2()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .gap_1()
                    .child(div().min_w_0().truncate().font_semibold().child(format!(
                        "{}{}",
                        if selected { "✓ " } else { "" },
                        entry.name
                    )))
                    .child(div().text_color(theme.muted_foreground).child(state)),
            )
            .child(
                h_flex().rounded_sm().overflow_hidden().h(px(20.)).children(
                    [
                        "background",
                        "group_box.background",
                        "primary.background",
                        "syntax.string",
                        "syntax.function",
                        "foreground",
                    ]
                    .iter()
                    .map(|key| div().h_full().flex_1().bg(swatch(key))),
                ),
            )
            .child(div().text_color(theme.muted_foreground).child(summary))
            .on_click(cx.listener(move |view, _, _, cx| view.select(index, cx)))
    }

    fn actions(&self, item: &Item, status: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let button = |id: &'static str, label: &'static str, action| {
            Button::new(id)
                .small()
                .label(label)
                .on_click(cx.listener(move |view, _, _, cx| view.commit(action, cx)))
        };
        let row = h_flex().gap_2().flex_wrap().items_center();
        if self.confirm_remove {
            return row
                .child(l.text(
                    "Remove this theme and its installed variants?",
                    "Fjerne alle installerte varianter av temaet?",
                ))
                .child(
                    Button::new("keep")
                        .small()
                        .label(l.text("Keep", "Behold"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.confirm_remove = false;
                            cx.notify();
                        })),
                )
                .child(
                    button("remove-confirm", l.text("Remove", "Fjern"), Change::Remove)
                        .with_variant(crate::theme::destructive_action(cx)),
                );
        }
        let has_note = self.workspace.upgrade().is_some_and(|ws| {
            ws.read(cx).active_doc().is_some_and(|doc| {
                let doc = doc.read(cx);
                doc.is_untitled() || doc.path.extension().is_some_and(|e| e == "md")
            })
        });
        let row = row
            .child(
                Button::new("preview-gallery")
                    .small()
                    .label(if has_note {
                        l.text("Preview on note", "Vis i notatet")
                    } else {
                        l.text("Preview in window", "Vis i vinduet")
                    })
                    .on_click(cx.listener(|view, _, w, cx| view.try_on(w, cx))),
            )
            .child(
                div()
                    .id("gallery-status")
                    .role(Role::Status)
                    .aria_label(status)
                    .flex_1()
                    .min_w(px(120.))
                    .text_caption()
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            );
        let Some(revision) = item.revision() else {
            return row.child(
                button("install", l.text("Install", "Installer"), Change::Install).primary(),
            );
        };
        if item.modified() {
            return row.child(button(
                "restore",
                l.text(
                    "Back up edits and restore",
                    "Sikkerhetskopier og gjenopprett",
                ),
                Change::Restore,
            ));
        }
        let row = row
            .child(
                Button::new("remove")
                    .small()
                    .ghost()
                    .label(l.text("Remove…", "Fjern…"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_remove = true;
                        cx.notify();
                    })),
            )
            .when_some(item.previous(), |row, prev| {
                row.child(
                    Button::new("revert")
                        .small()
                        .label(format!("{} v{prev}", l.text("Revert to", "Tilbake til")))
                        .on_click(cx.listener(|view, _, _, cx| view.commit(Change::Revert, cx))),
                )
            });
        if revision < item.entry.revision {
            row.child(button("update", l.text("Update", "Oppdater"), Change::Update).primary())
        } else {
            row.child(
                Button::new("use")
                    .small()
                    .primary()
                    .label(format!(
                        "{} {}",
                        l.text("Use", "Bruk"),
                        side_name(self.side, l)
                    ))
                    .on_click(cx.listener(|view, _, w, cx| view.apply(w, cx))),
            )
        }
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let base = v_flex().w_full().gap_2().text_size(Metrics::get(cx).label);
        // The strip keeps its shape while it closes, after the preview has ended.
        if self.strip {
            let Some(item) = self.current() else {
                return base;
            };
            return base
                .track_focus(&self.preview_focus)
                .key_context("ThemePreview")
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .justify_between()
                        .child(div().font_semibold().child(item.entry.name.clone()))
                        .child(self.variants(item, cx))
                        .child(
                            Button::new("back-gallery")
                                .small()
                                .label(l.text("Back to gallery", "Til galleriet"))
                                .on_click(
                                    cx.listener(|view, _, w, cx| view.back_to_gallery(w, cx)),
                                ),
                        )
                        .child(
                            Button::new("cancel-preview")
                                .small()
                                .label(l.text("Cancel", "Avbryt"))
                                .on_click(cx.listener(|view, _, w, cx| {
                                    view.cancel(cx);
                                    w.close_dialog(cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .text_caption()
                        .text_color(cx.theme().muted_foreground)
                        .child(l.text(
                            "Temporary preview · Esc to cancel",
                            "Midlertidig forhåndsvisning · Esc for å avbryte",
                        )),
                );
        }
        // The page shares the settings window with the categories and a header.
        let viewport = window.viewport_size();
        let compact = viewport.width < px(880.);
        // The filters share the search row unless the window is narrow.
        let chrome = if compact { 270. } else { 240. };
        let height =
            ((viewport.height - px(72.)).min(px(660.)) - px(chrome)).clamp(px(230.), px(424.));
        let search = Input::new(&self.search)
            .small()
            .aria_label(l.text("Search themes", "Søk etter tema"));
        let mut panel = base.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap_x_3()
                .gap_y_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .capture_key_down(cx.listener(|view, e: &KeyDownEvent, _, cx| {
                            let next = match e.keystroke.key.as_str() {
                                "up" => view.selected.saturating_sub(1),
                                "down" => {
                                    (view.selected + 1).min(view.matches.len().saturating_sub(1))
                                }
                                _ => return,
                            };
                            view.select(next, cx);
                            cx.stop_propagation();
                        }))
                        .child(search),
                )
                .child(self.filters(cx)),
        );
        if self.gallery.skipped > 0 {
            panel = panel.child(
                div()
                    .id("gallery-warning")
                    .role(Role::Status)
                    .text_color(cx.theme().warning)
                    .child(format!(
                        "{} · {}",
                        self.gallery.skipped,
                        l.text(
                            "Skipped invalid, incompatible or duplicate files",
                            "Ugyldige, inkompatible eller dupliserte filer er hoppet over"
                        )
                    )),
            );
        }
        let Some(item) = self.current() else {
            return panel.child(div().id("gallery-empty").role(Role::Status).py_4().child(
                self.status.unwrap_or(l.text(
                    "No matches. Clear the search or try another filter.",
                    "Ingen treff. Tøm søket eller prøv et annet filter.",
                )),
            ));
        };
        let variant = item.entry.variant(MODES[self.side]).unwrap();
        let entry = &item.entry;
        let status = self.status.unwrap_or_else(|| if item.modified() {
            l.text("Local changes protected. Back them up before updating or removing.", "Lokale endringer er beskyttet. Ta sikkerhetskopi før oppdatering eller fjerning.")
        } else {
            l.text("Local files only · ↑ ↓ to browse · Enter to preview", "Kun lokale filer · ↑ ↓ for å bla · Enter for å forhåndsvise")
        });
        let details = format!(
            "{} · {} · {} v1",
            entry.creator,
            entry.licence,
            l.text("Rísta format", "Rísta-format")
        );
        let title = match item.revision() {
            Some(r) if r < entry.revision => format!(
                "{}  v{} · {} v{r}",
                entry.name,
                entry.revision,
                l.text("Installed", "Installert")
            ),
            _ => format!("{}  v{}", entry.name, entry.revision),
        };
        let list = v_flex()
            .w(px(if compact { 166. } else { 218. }))
            .flex_none()
            .id("gallery-list")
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(&self.scroll)
            .pr_2()
            .gap_2()
            .children(
                self.matches
                    .iter()
                    .enumerate()
                    .map(|(i, &index)| self.card(i, &self.gallery.items[index], cx)),
            );
        let sample = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(div().truncate().font_semibold().text_label().child(title))
                            .child(
                                div()
                                    .text_caption()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(details),
                            ),
                    )
                    .child(self.variants(item, cx)),
            )
            .child(theme::studio::sample::note(
                variant,
                &BASES[self.side],
                l,
                compact,
                cx,
            ));
        panel
            .child(
                h_flex()
                    .gap_2()
                    .items_stretch()
                    .w_full()
                    .h(height)
                    .child(list)
                    .child(sample),
            )
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(self.actions(item, status, cx)),
            )
    }
}
