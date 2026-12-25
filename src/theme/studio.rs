//! Visual editing of a portable pair of palettes. The installed themes are immutable.
pub(super) mod pair;
pub(super) mod sample;

use crate::accessibility::{choice, select_name, KeyboardScroll, KeyboardStopExt as _};
use crate::settings::{Appearance, Language, Settings};
use crate::settings_panel::SettingsView;
use crate::theme::{self, ThemeCatalog};
use crate::workspace_design::{content_bounds, TypeScale as _};
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, IndexPath, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use pair::{Pair, ROLES};
use serde_json::Value;

pub fn entry(owner: WeakEntity<SettingsView>, lang: Language) -> Button {
    Button::new("edit-theme")
        .small()
        .label(lang.text("Edit colours…", "Rediger farger…"))
        .on_click(move |_, window, cx| {
            let Some(settings) = owner.upgrade().and_then(|v| v.read(cx).studio_settings(cx))
            else {
                return;
            };
            let editor = cx.new(|cx| Studio::new(owner.clone(), settings, window, cx));
            window.open_dialog(cx, move |dialog, window, _| {
                let bounds = window.viewport_size();
                dialog
                    .title(lang.text("Theme editor", "Temaredigering"))
                    .width((bounds.width - px(32.)).min(px(838.)))
                    .margin_top(((bounds.height - px(618.)) / 2.).max(px(12.)))
                    .close_button(false)
                    .overlay_closable(false)
                    // Not a child, which would scroll the buttons away.
                    .content({
                        let editor = editor.clone();
                        move |content, _, _| content.min_h_0().child(editor.clone())
                    })
            });
        })
}

struct Studio {
    owner: WeakEntity<SettingsView>,
    name: Entity<InputState>,
    lang: Language,
    appearance: Appearance,
    side: usize,
    original: Pair,
    draft: Pair,
    fallback: Pair,
    compare: bool,
    sources: [Entity<SelectState<SearchableVec<String>>>; 2],
    fields: Vec<Entity<ColorPickerState>>,
    scroll: KeyboardScroll,
    /// What an import or export did, or why something could not be done.
    status: Option<Result<String, String>>,
}

fn unique_name(base: &str, catalog: &ThemeCatalog) -> String {
    let mut candidate = base.to_owned();
    for i in 2.. {
        if !["Night", "Day"].iter().any(|suffix| {
            catalog
                .sources
                .contains_key(&format!("{candidate} {suffix}"))
        }) && candidate != "Rísta"
        {
            break;
        }
        candidate = format!("{base} {i}");
    }
    candidate
}

impl Studio {
    fn new(
        owner: WeakEntity<SettingsView>,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lang = settings.language;
        let catalog = cx.global::<ThemeCatalog>();
        let fallback = Pair(
            [theme::NIGHT_THEME_NAME, theme::DAY_THEME_NAME]
                .map(|name| catalog.sources[name].clone()),
        );
        let originals = [settings.dark_theme, settings.light_theme];
        let modes = [ThemeMode::Dark, ThemeMode::Light];
        let original = Pair(std::array::from_fn(|i| {
            let selected = theme::selected_theme(catalog, &originals[i], modes[i]);
            catalog.sources[selected.name.as_ref()].clone()
        }));
        let new_name = unique_name(lang.text("My palette", "Min palett"), catalog);
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(new_name, window, cx);
            state
        });
        let side = usize::from(!cx.theme().is_dark());
        let sources = std::array::from_fn(|i| {
            let names = theme::theme_names(modes[i], cx);
            let index = names
                .iter()
                .position(|n| original.0[i]["name"] == *n)
                .unwrap_or_default();
            let state = cx.new(|cx| {
                SelectState::new(
                    SearchableVec::new(names),
                    Some(IndexPath::new(index)),
                    window,
                    cx,
                )
            });
            cx.subscribe_in(
                &state,
                window,
                move |this, _, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                    if let SelectEvent::Confirm(Some(name)) = event {
                        if let Some(variant) = cx.global::<ThemeCatalog>().sources.get(name) {
                            if this.original.0[i] == *variant {
                                return;
                            }
                            this.original.0[i] = variant.clone();
                            this.draft.0[i] = variant.clone();
                            this.show(i, window, cx);
                        }
                    }
                },
            )
            .detach();
            state
        });
        let fields = ROLES
            .iter()
            .map(|&(key, _, _)| {
                let color = pair::color(&original.0[side], key, &fallback.0[side]);
                let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(color));
                cx.subscribe_in(
                    &state,
                    window,
                    move |this, _, event: &ColorPickerEvent, _, cx| {
                        if let ColorPickerEvent::Change(Some(value)) = event {
                            pair::set(&mut this.draft.0[this.side], key, *value);
                            this.compare = false;
                            this.status = None;
                            cx.notify();
                        }
                    },
                )
                .detach();
                state
            })
            .collect();
        Self {
            owner,
            name,
            side,
            lang,
            appearance: settings.appearance,
            original: original.clone(),
            draft: original,
            fallback,
            compare: false,
            sources,
            fields,
            scroll: Default::default(),
            status: None,
        }
    }

    fn show(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.side = side;
        self.compare = false;
        self.status = None;
        for (&(key, _, _), field) in ROLES.iter().zip(&self.fields) {
            let color = pair::color(&self.draft.0[side], key, &self.fallback.0[side]);
            field.update(cx, |s, cx| s.set_value(color, window, cx));
        }
        cx.notify();
    }

    fn rename_copy(&mut self, base: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = unique_name(base, cx.global::<ThemeCatalog>());
        self.name.update(cx, |state, cx| {
            state.set_value(name, window, cx);
            state.focus(window, cx);
        });
        self.status = None;
        cx.notify();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.lang.text("Import palette", "Importer palett").into()),
        });
        cx.spawn_in(window, async move |view, window| {
            let Some(paths) = crate::file_dialog::chosen(receiver, window).await else { return };
            let Some(path) = paths.first() else { return };
            let raw = std::fs::read_to_string(path);
            let _ = window.update(|window, cx| {
                view.update(cx, |this, cx| {
                    let result = raw.map_err(anyhow::Error::from)
                        .and_then(|raw| this.draft.with_import(&raw));
                    match result {
                        Ok((pair, name)) => {
                            let side = if this.draft.0[this.side] == pair.0[this.side] {
                                1 - this.side
                            } else { this.side };
                            this.draft = pair;
                            this.show(side, window, cx);
                            this.rename_copy(&name, window, cx);
                            this.status = Some(Ok(this.lang.text(
                                "Imported into preview. Reset returns to the starting palette.",
                                "Importert til forhåndsvisning. Tilbakestill går tilbake til startpaletten.",
                            ).into()));
                        }
                        Err(err) => {
                            let message = this.lang.text("Import failed.", "Import mislyktes.");
                            this.status = Some(Err(format!("{message} {err}")));
                        }
                    }
                    cx.notify();
                })
            });
        }).detach();
    }

    fn export(&mut self, pack: Value, window: &mut Window, cx: &mut Context<Self>) {
        let dir = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_owned())
            .unwrap_or_default();
        let receiver = cx.prompt_for_new_path(&dir, Some("palette.json"));
        cx.spawn_in(window, async move |view, window| {
            if let Some(path) = crate::file_dialog::chosen(receiver, window).await {
                let result = pair::write_new(&path, &pack);
                let _ = window.update(|_, cx| {
                    view.update(cx, |this, cx| {
                        this.status = Some(match result {
                            Ok(()) => Ok(this
                                .lang
                                .text("Pair exported.", "Palettparet er eksportert.")
                                .to_owned()),
                            Err(err) => Err(format!(
                                "{} {err}",
                                this.lang.text("Export failed.", "Eksport mislyktes.")
                            )),
                        });
                        cx.notify();
                    })
                });
            }
        })
        .detach();
    }

    fn finish(&mut self, export: bool, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value();
        let result = (|| -> anyhow::Result<()> {
            let pack = self.draft.pack(&name)?;
            if export {
                self.export(pack, window, cx);
                return Ok(());
            }
            let [dark, light] =
                [0, 1].map(|i| pack["themes"][i]["name"].as_str().unwrap().to_owned());
            let Some(owner) = self.owner.upgrade() else {
                return Ok(());
            };
            let exists = |cx: &App, n: &str| cx.global::<ThemeCatalog>().sources.contains_key(n);
            anyhow::ensure!(
                !exists(cx, &dark) && !exists(cx, &light),
                "{}",
                self.lang.text(
                    "A palette already uses that name. Choose a new name.",
                    "Navnet er i bruk. Velg et nytt navn."
                )
            );
            pair::install(&theme::themes_dir(), &pack)?;
            theme::install_themes(cx);
            anyhow::ensure!(
                exists(cx, &dark) && exists(cx, &light),
                "Could not load both palettes."
            );
            owner.update(cx, |view, cx| {
                view.use_pair(dark, light, self.appearance, window, cx)
            });
            window.close_dialog(cx);
            Ok(())
        })();
        if let Err(error) = result {
            self.status = Some(Err(error.to_string()));
            cx.notify();
        }
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang;
        let t = |en, no| lang.text(en, no);
        let compact = content_bounds(window).size.width < px(780.);
        let side = self.side;
        let variant = if self.compare {
            &self.original.0[side]
        } else {
            &self.draft.0[side]
        };
        let appearance = match self.appearance {
            Appearance::Dark => 0,
            Appearance::Light => 1,
            Appearance::System => 2,
        };
        // In a narrow window the hint has a line of its own.
        let hint = px(if compact { 14. } else { 0. });
        let height = (window.viewport_size().height - px(270.)).clamp(px(205.), px(416.)) - hint;
        let palette = t("Palette", "Palett");
        let sample = t("Sample", "Eksempel");
        let after = t("After saving", "Etter lagring");
        let hint_text = t(
            "Save creates a new pair. Your originals stay available.",
            "Lagring oppretter et nytt par. Originalene beholdes.",
        );
        let status = match self.status.clone() {
            None => div()
                .id("theme-hint")
                .role(Role::Label)
                .aria_value(hint_text)
                .child(hint_text)
                .into_any_element(),
            Some(Ok(text)) => LiveRegion::new("theme-status", text).into_any_element(),
            Some(Err(text)) => LiveRegion::new("theme-status", text)
                .assertive()
                .into_any_element(),
        };
        // The kit's own twelve take a second line. A row holds eleven.
        let colors = cx.theme().colors;
        let featured = vec![
            colors.red,
            colors.red_light,
            colors.blue,
            colors.blue_light,
            colors.green,
            colors.green_light,
            colors.yellow,
            colors.yellow_light,
            colors.cyan,
            colors.cyan_light,
            colors.magenta,
        ];
        let panel = v_flex()
            .w(rems(if compact { 16.4 } else { 18.85 }))
            .id("theme-fields")
            .gap_1()
            .pr_3()
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .vertical_scrollbar(&*self.scroll)
            .children(ROLES.iter().zip(&self.fields).enumerate().map(
                |(ix, (&(_, en, no), state))| {
                    let label = t(en, no);
                    v_flex()
                        .flex_none()
                        .gap_1()
                        .when(matches!(ix, 0 | 9 | 14), |v| {
                            v.child(
                                div()
                                    .when(ix > 0, |v| v.mt_2())
                                    .text_caption()
                                    .font_semibold()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(match ix {
                                        0 => t("Workspace", "Arbeidsområde"),
                                        9 => t("Note", "Notat"),
                                        _ => t("Syntax", "Syntaks"),
                                    }),
                            )
                        })
                        .child(
                            h_flex()
                                .justify_between()
                                .gap_1()
                                .text_caption()
                                .child(label)
                                .child(
                                    div().w(rems(8.7)).child(
                                        ColorSelect::new(state)
                                            .featured_colors(featured.clone())
                                            .accessibility_label(label)
                                            .small(),
                                    ),
                                ),
                        )
                        .keyboard_stop()
                },
            ))
            .follows_keyboard(&self.scroll);
        v_flex()
            .w_full()
            .min_h_0()
            .gap_3()
            .pt_2()
            .child(
                h_flex()
                    .gap_2()
                    .flex_none()
                    .child(
                        div().min_w(px(110.)).flex_1().child(
                            Input::new(&self.name)
                                .small()
                                .aria_label(t("Pair name", "Navn på palettpar")),
                        ),
                    )
                    .child(
                        Button::new("duplicate")
                            .small()
                            .ghost()
                            .label(t("Duplicate", "Dupliser"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                let base = format!(
                                    "{} {}",
                                    this.name.read(cx).value().trim(),
                                    this.lang.text("copy", "kopi")
                                );
                                this.rename_copy(&base, w, cx);
                            })),
                    )
                    .child(
                        Button::new("import")
                            .small()
                            .ghost()
                            .label(t("Import…", "Importer…"))
                            .on_click(cx.listener(|this, _, w, cx| this.import(w, cx))),
                    )
                    .child(
                        Button::new("export")
                            .small()
                            .ghost()
                            .label(t("Export…", "Eksporter…"))
                            .on_click(cx.listener(|this, _, w, cx| this.finish(true, w, cx))),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_none()
                    .child(
                        TabBar::new("draft-side")
                            .flex_none()
                            .segmented()
                            .small()
                            .selected_index(side)
                            .child(choice(palette, t("Night", "Natt")))
                            .child(choice(palette, t("Day", "Dag")))
                            .on_click(cx.listener(|this, &i, w, cx| this.show(i, w, cx))),
                    )
                    .when(!compact, |row| {
                        row.child(
                            div()
                                .text_caption()
                                .text_color(cx.theme().muted_foreground)
                                .child(t("Starts from", "Starter fra")),
                        )
                    })
                    .child(
                        Select::new(&self.sources[side])
                            .small()
                            .w(px(if compact { 130. } else { 174. }))
                            .accessibility_label(select_name(
                                t("Starting palette", "Startpalett"),
                                &self.sources[side],
                                cx,
                            )),
                    )
                    .child(
                        Button::new("reset")
                            .small()
                            .ghost()
                            .label(t("Reset", "Tilbakestill"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.draft.0[this.side] = this.original.0[this.side].clone();
                                this.show(this.side, w, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        TabBar::new("compare")
                            .flex_none()
                            .segmented()
                            .small()
                            .selected_index(usize::from(!self.compare))
                            .child(choice(sample, t("Original", "Original")))
                            .child(choice(sample, t("Preview", "Vis endringer")))
                            .on_click(cx.listener(|this, &i, _, cx| {
                                this.compare = i == 0;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap_3()
                    .h(height)
                    // The colours give way, so the buttons are whole.
                    .min_h_0()
                    .child(panel)
                    .child(sample::note(
                        variant,
                        &self.fallback.0[side],
                        lang,
                        compact,
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .pt_2()
                    .flex_none()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .when(compact, |row| row.flex_wrap().justify_end())
                    // What saving does, or why it did not, sits beside the buttons.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .debug_selector(|| "theme-hint".into())
                            .when(compact, |hint| hint.flex_basis(relative(1.)))
                            .max_h(px(42.))
                            .overflow_hidden()
                            .child(status),
                    )
                    .child(
                        div()
                            .text_caption()
                            .text_color(cx.theme().muted_foreground)
                            .child(after),
                    )
                    .child(
                        TabBar::new("use-mode")
                            .flex_none()
                            .segmented()
                            .small()
                            .selected_index(appearance)
                            .children([
                                choice(after, t("Dark", "Mørk")),
                                choice(after, t("Light", "Lys")),
                                choice(after, "System"),
                            ])
                            .on_click(cx.listener(|this, &ix, _, cx| {
                                this.appearance =
                                    [Appearance::Dark, Appearance::Light, Appearance::System][ix];
                                cx.notify();
                            })),
                    )
                    .child(div().w_2())
                    .child(
                        Button::new("cancel-pair")
                            .small()
                            .ghost()
                            .label(t("Cancel", "Avbryt"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-pair")
                            .small()
                            .primary()
                            .label(t("Save and use", "Lagre og bruk"))
                            .on_click(cx.listener(|this, _, w, cx| this.finish(false, w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
