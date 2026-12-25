use super::{Choices, Session};
use crate::accessibility::{select_name, KeyboardStopExt as _};
use crate::workspace_design::TypeScale as _;
use crate::{app::Workspace, preview, settings::Settings};
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, IndexPath, Sizable};
use gpui_kit::*;

/// Fonts, levels, page and fallbacks with a live sample, as a page of the
/// settings window.
pub(crate) fn panel(
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyView> {
    workspace.upgrade()?;
    Some(
        cx.new(|cx| {
            let mut panel = Panel {
                workspace,
                session: Session::default(),
                section: 0,
                rows: Vec::new(),
                shown: None,
                notice: None,
            };
            panel.controls(window, cx);
            panel
        })
        .into(),
    )
}

// A select also confirms its existing value. Preserve implicit defaults so
// choosing Auto twice does not create a vault override or enable Undo.
fn set_level<T: Copy + PartialEq + std::str::FromStr>(
    levels: &mut Option<Vec<Option<T>>>,
    index: usize,
    value: Option<String>,
) {
    let value = value.and_then(|v| v.parse().ok());
    if levels.as_ref().and_then(|levels| levels[index]) == value {
        return;
    }
    let values = levels.get_or_insert_with(|| vec![None; 6]);
    values[index] = value;
    if values.iter().all(Option::is_none) {
        *levels = None;
    }
}

fn set_choice<T: Copy + PartialEq>(choice: &mut Option<T>, value: T, implicit: T) {
    if choice.unwrap_or(implicit) != value {
        *choice = (value != implicit).then_some(value);
    }
}

type Change = Box<dyn Fn(&mut Settings, Option<String>)>;
type Picker = Entity<SelectState<SearchableVec<String>>>;
struct Field {
    state: Picker,
    label: String,
    _subscription: Subscription,
}
struct Panel {
    workspace: WeakEntity<Workspace>,
    session: Session,
    section: usize,
    rows: Vec<(&'static str, Vec<Field>)>,
    /// The choices the selectors were made from. Other controls on the
    /// same settings page change some of them too.
    shown: Option<Choices>,
    /// How saving a snippet went.
    notice: Option<Result<String, String>>,
}

impl Panel {
    fn controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.workspace.upgrade() else {
            return;
        };
        let s = ws.read(cx).preference_settings(cx).clone();
        self.shown = Some(Choices::from(&s));
        let t = &s.typography;
        let l = s.language;
        let auto = l.text("Auto", "Auto");
        let families = cx.global::<super::Fonts>().installed.clone();
        let mut pick = |label: String,
                        mut items: Vec<String>,
                        current: Option<String>,
                        optional: bool,
                        apply: Change| {
            if optional {
                items.insert(0, auto.to_owned());
            }
            let value = current.unwrap_or_else(|| auto.to_owned());
            let index = items.iter().position(|v| v == &value).unwrap_or_else(|| {
                items.push(value);
                items.len() - 1
            });
            let state = cx.new(|cx| {
                SelectState::new(
                    SearchableVec::new(items),
                    Some(IndexPath::new(index)),
                    window,
                    cx,
                )
                .searchable(true)
            });
            let subscription = cx.subscribe_in(
                &state,
                window,
                move |this, _, event: &SelectEvent<SearchableVec<String>>, _, cx| {
                    if let SelectEvent::Confirm(Some(v)) = event {
                        this.change(|s| apply(s, (v != auto).then(|| v.clone())), cx);
                    }
                },
            );
            Field {
                state,
                label,
                _subscription: subscription,
            }
        };
        let numbers = |low: u16, high: u16, step: usize, scale: f32| {
            (low..=high)
                .step_by(step)
                .map(|n| (n as f32 / scale).to_string())
                .collect::<Vec<_>>()
        };
        let sizes = numbers(10, 28, 1, 1.);
        let font = if self.section == 3 {
            l.text("fallback font", "reserveskrift")
        } else {
            l.text("font", "skrift")
        };
        let size = l.text("size (px)", "størrelse (px)");
        let body = l.text("Prose", "Brødtekst");
        let heading = l.text("Headings", "Overskrifter");
        let code = l.text("Code", "Kode");
        let source = l.text("Source", "Kilde");
        let ui = l.text("Interface", "Grensesnitt");

        macro_rules! family {
            ($role:expr, $key:ident) => {
                pick(
                    format!("{} {font}", $role),
                    families.clone(),
                    t.$key.clone(),
                    true,
                    Box::new(|s, value| s.typography.$key = value),
                )
            };
        }
        macro_rules! number {
            ($label:expr, $items:expr, $key:ident) => {
                pick(
                    $label.to_owned(),
                    $items,
                    t.$key.map(|v| v.to_string()),
                    true,
                    Box::new(|s, value| s.typography.$key = value.and_then(|v| v.parse().ok())),
                )
            };
        }
        let mut rows = vec![];
        match self.section {
            0 => {
                rows.push((
                    body,
                    vec![
                        family!(body, body_font),
                        pick(
                            format!("{body} {size}"),
                            sizes.clone(),
                            Some(s.editor_font_size.to_string()),
                            false,
                            Box::new(|s, v| {
                                if let Some(n) = v.and_then(|v| v.parse().ok()) {
                                    s.editor_font_size = n
                                }
                            }),
                        ),
                    ],
                ));
                rows.push((heading, vec![family!(heading, heading_font)]));
                rows.push((
                    code,
                    vec![
                        family!(code, code_font),
                        number!(format!("{code} {size}"), sizes.clone(), code_size),
                    ],
                ));
                rows.push((
                    source,
                    vec![
                        pick(
                            format!("{source} {font}"),
                            families.clone(),
                            Some(s.editor_font_family.clone()),
                            false,
                            Box::new(|s, v| {
                                if let Some(f) = v {
                                    s.editor_font_family = f
                                }
                            }),
                        ),
                        number!(format!("{source} {size}"), sizes, editor_size),
                    ],
                ));
                rows.push((
                    ui,
                    vec![
                        family!(ui, ui_font),
                        pick(
                            format!("{ui} {size}"),
                            numbers(11, 16, 1, 1.),
                            Some(s.ui_font_size.to_string()),
                            false,
                            Box::new(|s, v| {
                                if let Some(n) = v.and_then(|v| v.parse().ok()) {
                                    s.ui_font_size = n
                                }
                            }),
                        ),
                    ],
                ));
            }
            1 => {
                for (i, level) in ["H1", "H2", "H3", "H4", "H5", "H6"].into_iter().enumerate() {
                    let weight = l.text("weight", "vekt");
                    rows.push((
                        level,
                        vec![
                            pick(
                                format!("{level} {size}"),
                                numbers(8, 120, 1, 1.),
                                t.heading_sizes
                                    .as_ref()
                                    .and_then(|a| a[i])
                                    .map(|v| v.to_string()),
                                true,
                                Box::new(move |s, v| {
                                    set_level(&mut s.typography.heading_sizes, i, v)
                                }),
                            ),
                            pick(
                                format!("{level} {weight}"),
                                numbers(100, 900, 50, 1.),
                                t.heading_weights
                                    .as_ref()
                                    .and_then(|a| a[i])
                                    .map(|v| v.to_string()),
                                true,
                                Box::new(move |s, v| {
                                    set_level(&mut s.typography.heading_weights, i, v)
                                }),
                            ),
                        ],
                    ));
                }
            }
            2 => {
                let leading = l.text("Line height", "Linjehøyde");
                let tracking = l.text("Letter spacing", "Bokstavavstand");
                let paragraphs = l.text("Paragraph gap", "Avsnittsavstand");
                let lists = l.text("List gap", "Listeavstand");
                let margins = l.text("Page margins", "Sidemarger");
                let width = l.text("Column width", "Spaltebredde");
                let align = l.text("Alignment", "Justering");
                let wide = l.text("Full width", "Full bredde");
                let center = l.text("Centred", "Midtstilt");
                let left = l.text("Left", "Venstre");
                let mut widths = numbers(240, 2000, 10, 1.);
                widths.insert(0, wide.to_owned());
                let chosen = if s.readable_width {
                    s.column_width.unwrap_or(720.).to_string()
                } else {
                    wide.to_owned()
                };
                rows.push((
                    leading,
                    vec![number!(leading, numbers(10, 30, 1, 10.), line_height)],
                ));
                rows.push((
                    tracking,
                    vec![number!(tracking, numbers(0, 30, 1, 10.), letter_spacing)],
                ));
                rows.push((
                    paragraphs,
                    vec![number!(
                        paragraphs,
                        numbers(0, 64, 1, 1.),
                        paragraph_spacing
                    )],
                ));
                rows.push((
                    lists,
                    vec![number!(lists, numbers(0, 40, 1, 1.), list_spacing)],
                ));
                rows.push((
                    margins,
                    vec![number!(margins, numbers(0, 96, 2, 1.), page_margin)],
                ));
                rows.push((
                    width,
                    vec![pick(
                        width.to_owned(),
                        widths,
                        Some(chosen),
                        false,
                        Box::new(|s, v| {
                            let cap = v.and_then(|v| v.parse().ok());
                            s.readable_width = cap.is_some();
                            if let Some(width) = cap {
                                set_choice(&mut s.column_width, width, 720.);
                            }
                        }),
                    )],
                ));
                rows.push((
                    align,
                    vec![pick(
                        align.to_owned(),
                        vec![center.to_owned(), left.to_owned()],
                        Some(
                            if t.align_left.unwrap_or(false) {
                                left
                            } else {
                                center
                            }
                            .to_owned(),
                        ),
                        false,
                        Box::new(move |s, v| {
                            set_choice(
                                &mut s.typography.align_left,
                                v.as_deref() == Some(left),
                                false,
                            )
                        }),
                    )],
                ));
            }
            _ => {
                rows.push((body, vec![family!(body, body_fallback)]));
                rows.push((heading, vec![family!(heading, heading_fallback)]));
                rows.push((code, vec![family!(code, code_fallback)]));
                rows.push((source, vec![family!(source, editor_fallback)]));
                rows.push((ui, vec![family!(ui, ui_fallback)]));
            }
        }
        self.rows = rows;
    }

    fn change(&mut self, patch: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        crate::windows::in_workspace(&workspace, cx, |ws, window, cx| {
            let mut settings = ws.preference_settings(cx).clone();
            let before = Choices::from(&settings);
            patch(&mut settings);
            let next = Choices::from(&settings);
            if next != before {
                // The selector that was used already shows the new value.
                self.shown = Some(next.clone());
                self.session.record(before, next);
                ws.apply_preference_settings(settings, window, cx);
            }
        });
        self.notice = None;
        cx.notify();
    }

    fn sample(&self, ws: &Workspace, cx: &App) -> impl IntoElement {
        let s = ws.preference_settings(cx);
        let ctx = preview::PreviewCtx {
            properties_visibility: s.properties_visibility,
            language: s.language,
            vault: ws.vault_entity().clone(),
            workspace: self.workspace.clone(),
            views: Default::default(),
            query_views: Default::default(),
            pdf_views: Default::default(),
            images: None,
            doc_path: None,
            depth: 0,
            line_offset: 0,
            live_mode: true,
            style: s.for_render(
                &crate::style_snippets::ResolvedStyle {
                    typography: cx
                        .global::<super::Fonts>()
                        .resolve_families(s.typography.clone()),
                    ..Default::default()
                }
                .into(),
            ),
            catalog: None,
            enabled_style_snippets: Vec::new(),
        };
        let sample = s.language.text(
            "# The northern coast\n\nAt first light the tide turns.\n\nWe follow the [coastal path](#coast) north.\n\n## Field notes\n\n- A sheltered bay\n- A pair of terns\n\n```\nwind = 4\n```\n\n| Time | Tide |\n| --- | --- |\n| 08:30 | Low |",
            "# Nordkysten\n\nVed daggry snur tidevannet.\n\nVi følger [kyststien](#kyst) nordover.\n\n## Feltnotater\n\n- En lun vik\n- Et ternepar\n\n```\nvind = 4\n```\n\n| Tid | Vannstand |\n| --- | --- |\n| 08:30 | Fjære |"
        );
        div()
            .w_full()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(6.))
            .bg(cx.theme().background)
            .child(
                s.page(&ctx.style, &[]).column(
                    preview::styled_text_view("writing-sample", sample, Some(&ctx), cx)
                        .markdown_extensions(preview::extensions(
                            &Default::default(),
                            Some(&ctx),
                            false,
                        ))
                        .accessible(true)
                        .w_full()
                        .py_4(),
                ),
            )
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Beside each other when the settings window has the room.
        let wide = window.viewport_size().width >= px(900.);
        let Some(ws) = self.workspace.upgrade() else {
            return div();
        };
        // A size or a font chosen elsewhere on the page must show here too.
        let current = Choices::from(ws.read(cx).preference_settings(cx));
        if self.shown.as_ref() != Some(&current) {
            self.controls(window, cx);
        }
        let ws = ws.read(cx);
        let s = ws.preference_settings(cx);
        let l = s.language;
        let muted = cx.theme().muted_foreground;
        let sections = [
            l.text("Fonts", "Skrift"),
            l.text("Levels", "Nivåer"),
            l.text("Page", "Side"),
            l.text("Fallbacks", "Reserver"),
        ];
        let hint = match self.section {
            0 => l.text(
                "Sizes in px. Auto follows the prose size.",
                "Størrelser i px. Auto følger brødteksten.",
            ),
            1 => l.text(
                "Heading size in px and weight from 100 to 900.",
                "Størrelse i px og skriftvekt fra 100 til 900.",
            ),
            2 => l.text(
                "Line height is a multiple. Other distances are in px.",
                "Linjehøyden er en faktor. Andre avstander er i px.",
            ),
            _ => l.text(
                "Used when a chosen font is unavailable on this device.",
                "Brukes når valgt skrift mangler på denne enheten.",
            ),
        };
        let app = ws.editing_app_defaults(cx);
        let scope = if app {
            l.text("App defaults", "Standardvalg")
        } else {
            l.text("This vault", "Dette hvelvet")
        };
        let defaults = if app {
            Choices::from(&Settings::default())
        } else {
            Choices::from(&cx.global::<crate::windows::WindowManager>().settings)
        };
        let current = Choices::from(s);
        let actions = [
            (
                l.text("Undo session changes", "Angre endringer i økten"),
                self.session.undo(&current),
            ),
            (
                l.text("Reset all typography", "Tilbakestill all typografi"),
                (defaults != current).then_some(defaults),
            ),
        ];
        let mut controls = v_flex().gap_2();
        for (label, fields) in &self.rows {
            let mut row = h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .justify_between()
                .child(div().text_label().min_w(px(94.)).child(*label));
            for (i, field) in fields.iter().enumerate() {
                let select = Select::new(&field.state)
                    .accessibility_label(select_name(&field.label, &field.state, cx))
                    .menu_width(px(215.))
                    .menu_max_h(px(260.))
                    .search_placeholder(l.text("Search…", "Søk…"));
                // Select's outer focus target fills its parent. Constrain the
                // parent so a size menu cannot squeeze the family to zero.
                let slot = if (self.section == 0 && i == 1) || self.section == 2 {
                    div()
                        .flex_none()
                        .w(px(if self.section == 2 { 145. } else { 88. }))
                } else {
                    div().flex_1().min_w_0()
                };
                row = row.child(slot.child(select.w_full()));
            }
            if self.section == 0 && fields.len() == 1 {
                // Heading sizes live on Levels. Keep all family selectors aligned.
                row = row.child(div().flex_none().w(px(88.)));
            }
            controls = controls.child(row.keyboard_stop());
        }
        let choices = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .children(sections.into_iter().enumerate().map(|(i, name)| {
                        let button = Button::new(("typography-section", i))
                            .small()
                            .flex_1()
                            .min_h(px(28.))
                            .ghost()
                            .label(name);
                        crate::workspace_design::Metrics::get(cx)
                            .choice(button, i == self.section, cx)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.section = i;
                                this.controls(window, cx);
                                cx.notify();
                            }))
                    }))
                    .keyboard_stop(),
            )
            .child(
                div()
                    .text_caption()
                    .text_color(muted)
                    .child(format!("{scope} · {hint}")),
            )
            .child(controls)
            .child(h_flex().flex_wrap().gap_1().justify_between().children(
                actions.into_iter().enumerate().map(|(i, (label, target))| {
                    Button::new(("restore-type", i))
                        .small()
                        .min_h(px(26.))
                        .ghost()
                        .label(label)
                        .accessibility_label(format!("{label} · {scope}"))
                        .disabled(target.is_none())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(source) = &target {
                                this.change(|s| source.apply(s), cx);
                                this.controls(window, cx);
                                this.rows[0].1[0]
                                    .state
                                    .read(cx)
                                    .focus_handle(cx)
                                    .focus(window, cx);
                            }
                        }))
                        .keyboard_stop()
                }),
            ));
        let mut sample = v_flex().gap_2().child(
            h_flex()
                .flex_wrap()
                .gap_1()
                .justify_between()
                .child(
                    div()
                        .text_label()
                        .font_semibold()
                        .child(l.text("Preview", "Forhåndsvisning")),
                )
                .child(
                    Button::new("save-type")
                        .small()
                        .label(l.text("Save as snippet", "Lagre som utdrag"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ws) = this.workspace.upgrade() {
                                this.notice = Some(
                                    match super::save_snippet(
                                        ws.read(cx).preference_settings(cx),
                                        &crate::style_snippets::snippets_dir(),
                                    ) {
                                        Ok(name) => {
                                            ws.update(cx, |ws, cx| ws.reload_style_snippets(cx));
                                            Ok(format!("{} {name}", l.text("Saved", "Lagret")))
                                        }
                                        Err(_) => Err(l
                                            .text(
                                                "Could not save snippet.",
                                                "Kunne ikke lagre utdraget.",
                                            )
                                            .to_string()),
                                    },
                                );
                                cx.notify();
                            }
                        })),
                )
                .keyboard_stop(),
        );
        if let Some(notice) = self.notice.clone() {
            let problem = notice.is_err();
            let text = LiveRegion::new("type-notice", notice.unwrap_or_else(|text| text))
                .text_label()
                .text_color(cx.theme().link);
            sample = sample.child(if problem { text.assertive() } else { text });
        }
        let sample = sample
            .child(div().text_caption().text_color(muted).child(l.text(
                "Style snippets can override these choices.",
                "Stilutdrag kan overstyre disse valgene.",
            )))
            // Tab goes to the link in it.
            .child(self.sample(ws, cx).keyboard_stop());
        if wide {
            h_flex()
                .w_full()
                .flex_none()
                .items_start()
                .gap_5()
                .child(choices.w(px(330.)).flex_none())
                .child(sample.flex_1().min_w_0())
        } else {
            v_flex()
                .w_full()
                .flex_none()
                .gap_3()
                .child(choices)
                .child(sample.border_t_1().border_color(cx.theme().border).pt_3())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{panel, set_choice, set_level, Choices, Panel, Settings};
    use crate::headless::{open_note, open_settings, start};
    use gpui_kit::{AppContext, TestAppContext};

    #[gpui_kit::test]
    fn a_choice_in_settings_reaches_the_workspace(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join("Note.md"), "One line.\n").unwrap();
        start(&Settings::default(), cx);
        let record = open_note(&root, "Note.md", cx);
        let settings = open_settings(record.id, cx);
        cx.update_window(settings, |_, window, cx| {
            let page = panel(record.workspace.clone(), window, cx).unwrap();
            page.downcast::<Panel>().unwrap().update(cx, |page, cx| {
                page.change(|s| s.column_width = Some(680.), cx)
            });
        })
        .unwrap();
        cx.run_until_parked();
        let ws = record.workspace.upgrade().unwrap();
        assert_eq!(
            ws.read_with(cx, |ws, _| ws.settings().column_width),
            Some(680.)
        );
        assert_eq!(
            Settings::load().vault_preferences[&root].values["column_width"],
            680.
        );
    }

    #[test]
    fn confirming_or_returning_to_auto_preserves_implicit_defaults() {
        let mut s = Settings::default();
        let initial = Choices::from(&s);
        set_choice(&mut s.column_width, 720., 720.);
        set_choice(&mut s.typography.align_left, false, false);
        set_level(&mut s.typography.heading_sizes, 1, None);
        assert!(Choices::from(&s) == initial);
        set_level(&mut s.typography.heading_sizes, 1, Some("22".into()));
        set_level(&mut s.typography.heading_sizes, 3, None);
        assert_eq!(s.typography.heading_sizes.as_ref().unwrap()[1], Some(22.));
        set_level(&mut s.typography.heading_sizes, 1, None);
        set_choice(&mut s.column_width, 680., 720.);
        set_choice(&mut s.column_width, 720., 720.);
        assert!(Choices::from(&s) == initial);
    }
}
