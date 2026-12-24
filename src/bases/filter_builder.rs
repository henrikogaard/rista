//! A filter built in one place: the property, how to compare it, and the
//! value, side by side under the Filter button.

use super::menus::{column_groups, prop_label, FILTER_OPS};
use super::*;
use crate::workspace_design::Metrics;
use gpui_kit::component::Disableable as _;

/// The tallest either list gets before it scrolls.
const LIST_HEIGHT: f32 = 224.;

/// The properties a filter can be on, with those the view shows first: they
/// are the ones a filter is most often about.
pub(super) fn filter_columns(all: &[String], shown: &[String]) -> Vec<String> {
    let bare = |column: &str| column.strip_prefix("note.").unwrap_or(column).to_string();
    let shown: Vec<String> = shown.iter().map(|column| bare(column)).collect();
    let mut first: Vec<String> = Vec::new();
    for column in shown.iter().filter(|column| all.contains(column)) {
        if !first.contains(column) {
            first.push(column.clone());
        }
    }
    let rest = all.iter().filter(|column| !first.contains(column)).cloned();
    first.clone().into_iter().chain(rest).collect()
}

/// The property the builder stands on: the one picked, or the first.
fn chosen(picked: Option<&String>, columns: &[String], lang: Language) -> Option<String> {
    picked
        .filter(|prop| columns.contains(prop))
        .cloned()
        .or_else(|| {
            column_groups(columns, lang)
                .iter()
                .find_map(|(_, columns)| columns.first().map(|column| (*column).clone()))
        })
}

/// Whether a comparison is complete without a value.
fn needs_no_value(op: &str) -> bool {
    op.ends_with("empty")
}

/// The filter the builder would add: the property, the comparison as the
/// file's writer knows it, and the value. `None` while something is missing.
fn draft<'a>(
    prop: Option<&'a str>,
    op: usize,
    value: &'a str,
) -> Option<(&'a str, &'static str, &'a str)> {
    let prop = prop?;
    let (op, ..) = *FILTER_OPS.get(op)?;
    let value = value.trim();
    if needs_no_value(op) {
        return Some((prop, op, ""));
    }
    (!value.is_empty()).then_some((prop, op, value))
}

impl BaseView {
    /// The field the value is typed in. Enter adds the filter.
    pub(super) fn filter_parts(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let value = cx.new(|cx| InputState::new(window, cx));
        let sub =
            cx.subscribe_in(
                &value,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_filter(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
        (value, sub)
    }

    /// Opens or closes the builder. It opens on the first property with an
    /// empty value.
    pub(super) fn set_filter_open(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if open && !self.filter_open {
            self.filter_prop = None;
            self.filter_op = 0;
            self.filter_value
                .update(cx, |value, cx| value.set_value("", window, cx));
        }
        self.filter_open = open;
        cx.notify();
    }

    /// Writes the filter to the view on show and closes the builder.
    fn add_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.filter_value.read(cx).value().to_string();
        let computed = self.computed(cx);
        let columns = filter_columns(&computed.groupable, &computed.columns);
        let prop = chosen(self.filter_prop.as_ref(), &columns, Language::English);
        let Some((prop, op, value)) = draft(prop.as_deref(), self.filter_op, &value) else {
            return;
        };
        let (prop, value, view_ix) = (prop.to_string(), value.to_string(), self.view_ix);
        self.menu_revision = None;
        self.edit_spec(cx, |doc, cx| {
            doc.add_base_view_filter(view_ix, &prop, op, &value, window, cx)
        });
        self.set_filter_open(false, window, cx);
    }

    /// The Filter button and, under it, the builder.
    pub(super) fn filter_button(
        &self,
        this: &Entity<Self>,
        columns: &[String],
        icons: bool,
        lang: Language,
        cx: &App,
    ) -> impl IntoElement {
        let columns = columns.to_vec();
        let word = view_tabs::Words::new(lang).filter;
        gpui_kit::component::popover::Popover::new("base-filter-builder")
            .anchor(gpui_kit::Anchor::TopRight)
            .open(self.filter_open)
            .track_focus(&self.filter_value.read(cx).focus_handle(cx))
            .on_open_change({
                let this = this.clone();
                move |open, window, cx| {
                    this.update(cx, |view, cx| view.set_filter_open(*open, window, cx))
                }
            })
            .trigger(
                Button::new("filter-chip-add")
                    .ghost()
                    .small()
                    .icon(assets::IconName::Funnel)
                    .accessibility_label(word)
                    .map(|button| match icons {
                        true => button.tooltip(word),
                        false => button.label(word),
                    })
                    .debug_selector(|| "base-filter".into()),
            )
            .content({
                let this = this.clone();
                move |_, _, cx| this.read(cx).filter_builder(&this, &columns, lang, cx)
            })
    }

    fn filter_builder(
        &self,
        this: &Entity<Self>,
        columns: &[String],
        lang: Language,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let ui = Metrics::get(cx);
        // The first property stands chosen until another is.
        let groups = column_groups(columns, lang);
        let chosen = chosen(self.filter_prop.as_ref(), columns, lang);
        let op = self.filter_op.min(FILTER_OPS.len() - 1);
        let no_value = needs_no_value(FILTER_OPS[op].0);
        let value = self.filter_value.read(cx).value().to_string();
        let ready = draft(chosen.as_deref(), op, &value).is_some();

        let heading = |text: &'static str| {
            div()
                .px_2()
                .pt_1()
                .pb_0p5()
                .text_caption()
                .font_medium()
                .text_color(theme.muted_foreground)
                .child(text)
        };
        // A choice is a flat fill and a heavier name.
        let row = |id: ElementId, label: String, selected: bool| {
            div()
                .id(id)
                .named_action(label.clone(), theme.ring)
                .aria_selected(selected)
                .h(ui.row)
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(4.))
                .border_2()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .text_label()
                .when(selected, |row| {
                    row.bg(theme.accent)
                        .text_color(theme.accent_foreground)
                        .font_medium()
                })
                .when(!selected, |row| {
                    row.hover(|row| row.bg(theme.accent.opacity(0.5)))
                })
                .child(div().truncate().child(label))
        };
        // The pointer goes on to the value; the keyboard stays in the list.
        let to_value =
            |this: &Entity<Self>, click: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                if !matches!(click, gpui::ClickEvent::Keyboard(_)) {
                    let value = this.read(cx).filter_value.clone();
                    value.update(cx, |value, cx| value.focus(window, cx));
                }
            };

        let mut props = v_flex()
            .id("base-filter-props")
            .w(px(220.))
            .max_h(px(LIST_HEIGHT))
            .overflow_y_scroll();
        let mut ix = 0usize;
        for (name, columns) in groups {
            if columns.is_empty() {
                continue;
            }
            props = props.child(heading(name));
            for column in columns {
                let selected = chosen.as_ref() == Some(column);
                let (this, column) = (this.clone(), column.clone());
                props = props.child(
                    row(
                        ("base-filter-prop", ix).into(),
                        prop_label(&column, lang),
                        selected,
                    )
                    .on_click(move |click, window, cx| {
                        this.update(cx, |view, cx| {
                            view.filter_prop = Some(column.clone());
                            cx.notify();
                        });
                        to_value(&this, click, window, cx);
                    }),
                );
                ix += 1;
            }
        }
        let ops = v_flex()
            .id("base-filter-ops")
            .w(px(168.))
            .max_h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .child(heading(lang.text("Condition", "Betingelse")))
            .children(FILTER_OPS.iter().enumerate().map(|(ix, &(_, en, nb))| {
                let this = this.clone();
                row(
                    ("base-filter-op", ix).into(),
                    lang.text(en, nb).to_string(),
                    ix == op,
                )
                .on_click(move |click, window, cx| {
                    this.update(cx, |view, cx| {
                        view.filter_op = ix;
                        cx.notify();
                    });
                    to_value(&this, click, window, cx);
                })
            }));

        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(props)
                    .child(div().w(px(1.)).h(px(LIST_HEIGHT)).bg(theme.border))
                    .child(ops),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.filter_value)
                                .aria_label(lang.text("Value", "Verdi"))
                                .small()
                                .disabled(no_value),
                        ),
                    )
                    .child(
                        Button::new("base-filter-add")
                            .primary()
                            .small()
                            .label(lang.text("Add filter", "Legg til filter"))
                            .disabled(!ready)
                            .on_click({
                                let this = this.clone();
                                move |_, window, cx| {
                                    this.update(cx, |view, cx| view.add_filter(window, cx))
                                }
                            }),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the GPUI glob import there shadows `#[test]`.
    use super::{chosen, draft, filter_columns, needs_no_value, Language, FILTER_OPS};

    fn op(word: &str) -> usize {
        FILTER_OPS
            .iter()
            .position(|(op, ..)| *op == word)
            .expect("a comparison the builder offers")
    }

    #[test]
    fn a_filter_needs_a_property_and_a_value() {
        assert_eq!(draft(None, op("is"), "Draft"), None);
        assert_eq!(draft(Some("status"), op("is"), "  "), None);
        assert_eq!(
            draft(Some("status"), op("is"), " Draft "),
            Some(("status", "is", "Draft"))
        );
        assert_eq!(draft(Some("status"), FILTER_OPS.len(), "Draft"), None);
    }

    #[test]
    fn the_columns_on_show_come_first_and_the_first_is_chosen() {
        let all: Vec<String> = ["aliases", "due", "file.name", "status"]
            .map(String::from)
            .into();
        let shown: Vec<String> = ["file.name", "note.status", "due", "formula.age"]
            .map(String::from)
            .into();
        let columns = filter_columns(&all, &shown);
        assert_eq!(columns, ["file.name", "status", "due", "aliases"]);
        // A file field is listed under its own heading, after the properties.
        assert_eq!(
            chosen(None, &columns, Language::English).as_deref(),
            Some("status")
        );
        let due = "due".to_string();
        assert_eq!(
            chosen(Some(&due), &columns, Language::English).as_deref(),
            Some("due")
        );
        // A property the database no longer has is not stood on.
        let gone = "gone".to_string();
        assert_eq!(
            chosen(Some(&gone), &columns, Language::English).as_deref(),
            Some("status")
        );
    }

    #[test]
    fn an_empty_test_is_complete_without_a_value() {
        assert!(needs_no_value("is empty") && needs_no_value("is not empty"));
        assert!(!needs_no_value("is") && !needs_no_value("contains"));
        // Whatever stands in the field is left out of it.
        assert_eq!(
            draft(Some("due"), op("is empty"), "x"),
            Some(("due", "is empty", ""))
        );
    }
}
