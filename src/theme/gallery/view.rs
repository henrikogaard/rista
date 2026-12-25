//! The gallery is a page of the settings window. The sample is isolated.
//! Trying a palette switches only the workspace's snapshot, so an unrelated
//! save cannot accidentally persist the preview.
use super::store::{Failure, Gallery};
use super::{browse, change, pair, theme, Change, Item, Language, Style, BASES, MODES};
use crate::accessibility::{
    arrows_came_to, ActionExt, KeyboardScroll, KeyboardStopExt as _, Settled,
};
use crate::app::Workspace;
use crate::settings::{config_dir, Appearance};
use crate::workspace_design::Metrics;
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable, Theme};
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
    scroll: KeyboardScroll,
    /// A palette from this page is on the workspace, unless something else
    /// has set its colours since.
    preview: bool,
    confirm_remove: bool,
    /// How the last change went.
    status: Option<Result<&'static str, &'static str>>,
}

impl Focusable for Browser {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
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
    let search = cx.new(|cx| {
        InputState::new(window, cx).placeholder(lang.text(
            "Search themes, creators or licences…",
            "Søk etter tema, skaper eller lisens…",
        ))
    });
    cx.new(|cx: &mut Context<Browser>| {
        cx.subscribe(&search, |view, _, event, cx| match event {
            InputEvent::Change => view.filter(None, cx),
            InputEvent::PressEnter { .. } => view.try_on(cx),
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
            scroll: Default::default(),
            preview: false,
            confirm_remove: false,
            status: None,
        };
        view.filter(Some("tidepool"), cx);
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
        self.follow(cx);
        cx.notify();
    }

    fn previewing(&self, cx: &App) -> bool {
        self.preview
            && self
                .workspace
                .upgrade()
                .is_some_and(|ws| ws.read(cx).window_theme.previewing())
    }

    /// A preview shows the palette that is chosen here, and ends without one.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.previewing(cx) {
            self.try_on(cx);
        }
    }

    fn try_on(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self
            .current()
            .and_then(|i| i.entry.variant(MODES[self.side]))
            .cloned()
        else {
            return self.cancel(cx);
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
            ws.retheme_notes(cx);
            cx.notify();
        });
        self.confirm_remove = false;
        self.preview = true;
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut App) {
        if std::mem::take(&mut self.preview) {
            let _ = self.workspace.update(cx, |ws, cx| ws.end_try_on(cx));
        }
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.current() else { return };
        let Some(variant) = item.entry.variant(MODES[self.side]) else {
            return;
        };
        let name = variant["name"].as_str().unwrap().to_owned();
        let root = config_dir();
        let catalog = theme::load_catalog(&root.join("themes"));
        if !browse(&root).items.contains(item) || catalog.sources.get(&name) != Some(variant) {
            self.status = Some(Err(self.lang.text(
                "Palette changed or name in use. Reopen the gallery.",
                "Paletten er endret eller navnet er i bruk. Åpne galleriet på nytt.",
            )));
            cx.notify();
            return;
        }
        self.cancel(cx);
        cx.set_global(catalog);
        crate::windows::in_workspace(&self.workspace, cx, |ws, window, cx| {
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
        self.status = Some(Ok(self.lang.text(
            "In use. Appearance lists it with your other palettes.",
            "I bruk. Utseende viser den sammen med de andre palettene.",
        )));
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
            self.follow(cx);
        }
        self.status = Some(match result {
            Ok(()) => {
                theme::install_themes(cx);
                Ok(match action {
                    Change::Install => l.text("Installed. Choose a variant to use it.", "Installert. Velg en variant for å ta den i bruk."),
                    Change::Update => l.text("Updated. You can revert to the previous version.", "Oppdatert. Du kan gå tilbake til forrige versjon."),
                    Change::Remove => l.text("Removed. Missing palettes fall back to Graphite.", "Fjernet. Graphite erstatter manglende paletter."),
                    Change::Revert => l.text("Previous version restored.", "Forrige versjon er gjenopprettet."),
                    Change::Restore => l.text("Original restored. Any edits are in a .backup file.", "Originalen er gjenopprettet. Eventuelle endringer ligger i en .backup-fil."),
                })
            }
            Err(failure) => Err(match failure {
                Failure::Collision => l.text("Name or file already in use. Keep the original and rename the new palette.", "Navnet eller filen er i bruk. Behold originalen og gi den nye paletten et annet navn."),
                Failure::Changed => l.text("Files changed. Review the refreshed gallery.", "Filene er endret. Se gjennom det oppdaterte galleriet."),
                Failure::Write => l.text("Could not save. Check the gallery folder and file permissions.", "Kunne ikke lagre. Sjekk gallerimappen og filrettighetene."),
            }),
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
            .max_w_full()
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
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.side = i;
                                view.confirm_remove = false;
                                view.follow(cx);
                                cx.notify();
                            })),
                        i == self.side,
                        cx,
                    ),
                )
            }))
            .keyboard_stop()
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
            .keyboard_stop()
    }

    fn actions(&self, item: &Item, hint: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let l = self.lang;
        // A hint about what is shown is there to read. News is said as well.
        let status = match self.status {
            None => div()
                .id("gallery-hint")
                .role(Role::Label)
                .aria_value(hint)
                .child(hint)
                .into_any_element(),
            Some(Ok(text)) => LiveRegion::new("gallery-status", text).into_any_element(),
            Some(Err(text)) => LiveRegion::new("gallery-status", text)
                .assertive()
                .into_any_element(),
        };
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
        let previewing = self.previewing(cx);
        let row = row
            .child(
                Button::new("preview-gallery")
                    .small()
                    .label(if previewing {
                        l.text("Stop preview", "Stopp forhåndsvisning")
                    } else if has_note {
                        l.text("Preview on note", "Vis i notatet")
                    } else {
                        l.text("Preview in workspace", "Vis i arbeidsområdet")
                    })
                    .on_click(cx.listener(|view, _, _, cx| {
                        if view.previewing(cx) {
                            view.cancel(cx);
                            cx.notify();
                        } else {
                            view.try_on(cx);
                        }
                    })),
            )
            .child(
                div()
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
                    .on_click(cx.listener(|view, _, _, cx| view.apply(cx))),
            )
        }
    }
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.lang;
        let base = v_flex().w_full().gap_2().text_size(Metrics::get(cx).label);
        // The page shares the settings window with the categories and a header.
        let viewport = crate::workspace_design::content_bounds(window).size;
        let compact = viewport.width < px(880.);
        // The filters share the search row unless the window is narrow.
        let chrome = if compact { 270. } else { 240. };
        let height = (viewport.height - Metrics::get(cx).title_height() - px(chrome))
            .clamp(px(230.), px(424.));
        let search = Input::new(&self.search).aria_label(l.text("Search themes", "Søk etter tema"));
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
                        .capture_key_down(cx.listener(|view, e: &KeyDownEvent, window, cx| {
                            let next = match e.keystroke.key.as_str() {
                                "up" => view.selected.saturating_sub(1),
                                "down" => {
                                    (view.selected + 1).min(view.matches.len().saturating_sub(1))
                                }
                                _ => return,
                            };
                            view.select(next, cx);
                            if view.current().is_some() {
                                let card = ["gallery-list".into(), ("gallery-card", next).into()];
                                let around = ElementId::View(cx.entity_id());
                                arrows_came_to(around, card, window, cx);
                            }
                            cx.stop_propagation();
                        }))
                        .child(search),
                )
                .child(self.filters(cx))
                .keyboard_stop(),
        );
        if self.gallery.skipped > 0 {
            let warning = format!(
                "{} · {}",
                self.gallery.skipped,
                l.text(
                    "Skipped invalid, incompatible or duplicate files",
                    "Ugyldige, inkompatible eller dupliserte filer er hoppet over"
                )
            );
            panel = panel.child(
                div()
                    .id("gallery-warning")
                    .role(Role::Label)
                    .aria_value(warning.clone())
                    .text_color(cx.theme().warning)
                    .child(warning),
            );
        }
        let Some(item) = self.current() else {
            let (none, problem) = match self.status {
                Some(status) => (status.unwrap_or_else(|text| text), status.is_err()),
                None => (
                    l.text(
                        "No matches. Clear the search or try another filter.",
                        "Ingen treff. Tøm søket eller prøv et annet filter.",
                    ),
                    false,
                ),
            };
            return panel.child(
                div()
                    .py_4()
                    .child(none)
                    .child(Settled::new("gallery-empty", none).problem(problem)),
            );
        };
        let variant = item.entry.variant(MODES[self.side]).unwrap();
        let entry = &item.entry;
        let hint = if item.modified() {
            l.text(
                "Local changes protected. Back them up before updating or removing.",
                "Lokale endringer er beskyttet. Ta sikkerhetskopi før oppdatering eller fjerning.",
            )
        } else {
            l.text(
                "Local files only · ↑ ↓ to browse · Enter to preview",
                "Kun lokale filer · ↑ ↓ for å bla · Enter for å forhåndsvise",
            )
        };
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
            .vertical_scrollbar(&*self.scroll)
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
                    .child(list.follows_keyboard(&self.scroll))
                    .child(sample),
            )
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(self.actions(item, hint, cx).keyboard_stop()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{page, Browser};
    use crate::headless::{open_note, start};
    use crate::settings::Settings;
    use gpui_kit::component::ActiveTheme;
    use gpui_kit::{AppContext, TestAppContext};

    #[gpui_kit::test]
    fn a_palette_is_tried_on_from_its_page(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
        start(&Settings::default(), cx);
        let record = open_note(&root, "Note.md", cx);
        let ws = record.workspace.upgrade().unwrap();
        let open = |cx: &mut TestAppContext| {
            cx.update_window(record.window, |_, window, cx| {
                ws.update(cx, |ws, cx| page(ws, window, cx))
                    .downcast::<Browser>()
                    .unwrap()
            })
            .unwrap()
        };
        let colors = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            cx.read(|cx| (cx.theme().background, ws.read(cx).window_theme.previewing()))
        };
        let saved = |cx: &mut TestAppContext| {
            ws.read_with(cx, |ws, _| serde_json::to_value(ws.settings()).unwrap())
        };
        let before = saved(cx);
        let browser = open(cx);
        let (own, _) = colors(cx);

        browser.update(cx, |view, cx| view.try_on(cx));
        let (first, previewing) = colors(cx);
        assert!(previewing);
        assert_ne!(first, own);
        // The next card is shown at once, and the search that finds none ends it.
        browser.update(cx, |view, cx| {
            let next = usize::from(view.selected == 0);
            view.select(next, cx);
        });
        let (second, previewing) = colors(cx);
        assert!(previewing);
        assert_ne!(second, first);
        browser.update(cx, |view, cx| {
            view.matches.clear();
            view.select(0, cx);
        });
        assert_eq!(colors(cx), (own, false));

        // New colours from elsewhere end it too. The next card stays a card.
        browser.update(cx, |view, cx| {
            view.filter(Some("tidepool"), cx);
            view.try_on(cx);
        });
        assert!(colors(cx).1);
        assert!(ws.update(cx, |ws, cx| ws.end_try_on(cx)));
        browser.update(cx, |view, cx| view.select(1, cx));
        assert_eq!(colors(cx), (own, false));

        // Leaving the page takes the palette off.
        browser.update(cx, |view, cx| view.try_on(cx));
        assert!(colors(cx).1);
        cx.update(|_| drop(browser));
        assert_eq!(colors(cx), (own, false));
        assert_eq!(saved(cx), before);
    }
}
