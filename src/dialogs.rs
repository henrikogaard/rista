//! One frame for every dialog, so they share a surface, a padding, three
//! widths, a heading, a way out and a pair of buttons.
use crate::accessibility::{ActionExt, IconButtonExt, SwitchExt as _};
use crate::settings::Language;
use crate::workspace_design::Metrics;
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt;
use gpui_kit::component::{
    button::{Button, ButtonVariant, ButtonVariants as _},
    dialog::{AlertDialog, Dialog, DialogClose, DialogFooter},
    h_flex,
    input::{Input, InputState},
    live_region::LiveRegion,
    scroll::{ScrollableElement as _, Scrollbar, ScrollbarMode},
    switch::Switch,
    v_flex, ActiveTheme, Disableable, Icon, Sizable, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Small asks one thing, Medium holds a form or a list, Large a table or a
/// long text. The frame shrinks by itself in a narrow window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DialogSize {
    Small,
    Medium,
    Large,
}

impl DialogSize {
    fn width(self) -> Pixels {
        px(match self {
            Self::Small => 420.,
            Self::Medium => 560.,
            Self::Large => 760.,
        })
    }
}

fn headed(dialog: Dialog, heading: DialogHeading, size: DialogSize, cx: &App) -> Dialog {
    frame(dialog, cx)
        .width(size.width())
        .close_button(false)
        .title(heading)
}

fn frame<T: Styled>(dialog: T, cx: &App) -> T {
    dialog
        .bg(cx.theme().popover)
        .px(px(20.))
        .pt(px(16.))
        .pb(px(20.))
}

pub(crate) trait DialogExt {
    /// The shared frame with a heading and a named close button.
    fn named_dialog(
        self,
        title: impl Into<SharedString>,
        size: DialogSize,
        language: Language,
        cx: &App,
    ) -> Self;

    /// The same, with the keyboard on the first control under the heading, for
    /// a dialog that is filled in or picked from. Without one it stays on the
    /// heading. A dialog can also place the keyboard itself.
    fn named_form(
        self,
        title: impl Into<SharedString>,
        size: DialogSize,
        language: Language,
        cx: &App,
    ) -> Self;

    /// The same frame without a way out, while it writes files.
    fn locked_dialog(self, title: impl Into<SharedString>, size: DialogSize, cx: &App) -> Self;
}

impl DialogExt for Dialog {
    fn named_dialog(
        self,
        title: impl Into<SharedString>,
        size: DialogSize,
        language: Language,
        cx: &App,
    ) -> Self {
        let heading = DialogHeading {
            title: title.into(),
            text: None,
            language: Some(language),
            form: false,
        };
        headed(self, heading, size, cx)
    }

    fn named_form(
        self,
        title: impl Into<SharedString>,
        size: DialogSize,
        language: Language,
        cx: &App,
    ) -> Self {
        let heading = DialogHeading {
            title: title.into(),
            text: None,
            language: Some(language),
            form: true,
        };
        headed(self, heading, size, cx)
    }

    fn locked_dialog(self, title: impl Into<SharedString>, size: DialogSize, cx: &App) -> Self {
        let heading = DialogHeading {
            title: title.into(),
            text: None,
            language: None,
            form: false,
        };
        headed(self, heading, size, cx)
    }
}

pub(crate) trait AlertExt {
    /// A question with Cancel and one action, and `text` for what the action
    /// means. Name the action after what it does, and pass `destructive_action`
    /// when it can't be taken back.
    fn question(
        self,
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        action: impl Into<SharedString>,
        variant: ButtonVariant,
        language: Language,
        cx: &App,
    ) -> Self;
}

impl AlertExt for AlertDialog {
    fn question(
        self,
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        action: impl Into<SharedString>,
        variant: ButtonVariant,
        language: Language,
        cx: &App,
    ) -> Self {
        let text = text.into();
        frame(self, cx)
            .width(DialogSize::Small.width())
            .title(DialogHeading {
                title: title.into(),
                text: Some(text.clone()),
                language: None,
                form: false,
            })
            // The heading says the text with the title. This is the same
            // text for someone who looks around in the dialog. Orca reads out
            // the labels of a dialog when it opens, and would say it as well.
            .description(
                div()
                    .id("question-text")
                    .role(Role::Paragraph)
                    .aria_label(text.clone())
                    .child(text),
            )
            .show_cancel(true)
            .cancel_text(language.text("Cancel", "Avbryt"))
            .ok_text(action)
            .ok_variant(variant)
    }
}

/// The heading of a dialog, and the dialog's name for a screen reader. The kit
/// names its own frame only from plain text, which it draws in another size and
/// without room for a close button.
///
/// A question is answered with its buttons, so only dialogs with a
/// language carry a close button.
#[derive(IntoElement)]
struct DialogHeading {
    title: SharedString,
    /// What a question asks about. A form has none.
    text: Option<SharedString>,
    language: Option<Language>,
    /// Whether the keyboard goes on to what is under the heading.
    form: bool,
}

struct HeadingFocus {
    handle: FocusHandle,
    /// Whether the dialog opened with the keyboard here. Unknown until the kit
    /// and the dialog itself have moved it.
    first: Option<bool>,
}

impl RenderOnce for DialogHeading {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The kit puts the keyboard on the first control, where Return would
        // cancel a question and close a form. From the heading it answers the
        // dialog, and Tab goes on to that control. A dialog without a control
        // would keep it on the frame, which has no name.
        let form = self.form;
        let state = window.use_keyed_state("dialog-heading-focus", cx, |window, cx| {
            let opened = window.focused(cx);
            cx.defer_in(window, move |this: &mut HeadingFocus, window, cx| {
                let moved = window.focused(cx) != opened || this.handle.within_focused(window, cx);
                let first = moved && !(form && goes_on(opened.as_ref(), window, cx));
                if first {
                    this.handle.focus(window, cx);
                }
                this.first = Some(first);
                cx.notify();
            });
            HeadingFocus {
                handle: cx.focus_handle(),
                first: None,
            }
        });
        let (focus, first) = {
            let state = state.read(cx);
            (state.handle.clone(), state.first)
        };
        let question = self.text.is_some();
        // Narrator does not say the description of a dialog, only its name.
        let name = match self.text {
            Some(text) => format!("{} {text}", self.title).into(),
            None => self.title.clone(),
        };
        let ui = Metrics::get(cx);
        h_flex()
            .w_full()
            .min_h(ui.row)
            .gap(ui.gap)
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("dialog-heading")
                    .track_focus(&focus)
                    // A screen reader names what gets the keyboard. Where that
                    // is a field, the title is said when it turns up instead,
                    // so it is not in the tree before that is known.
                    .when_some(first, |heading, first| {
                        heading.role(heading_role(question, first, cfg!(windows)))
                    })
                    .aria_label(name.clone())
                    .when(first == Some(false), |heading| {
                        heading
                            .aria_value(name)
                            .a11y_synthetic_children(|node| say(node.parent_node()))
                    })
                    .flex_1()
                    .min_w_0()
                    .text_size(ui.label + px(2.))
                    .font_semibold()
                    .child(self.title),
            )
            .when_some(self.language, |row, language| {
                row.child(
                    div()
                        .size(ui.target)
                        .flex_shrink_0()
                        // Line the mark up with the right edge of the fields.
                        .mr(-(ui.target - px(14.)) / 2.)
                        .child(DialogClose::new().trigger(|button| {
                            button
                                .ghost()
                                .small()
                                .icon(IconName::Close)
                                .named_icon(language.text("Close", "Lukk"))
                                .size(ui.target)
                        })),
                )
            })
    }
}

/// From the close button to the next control in the `dialog`, if it has one.
fn goes_on(dialog: Option<&FocusHandle>, window: &mut Window, cx: &mut App) -> bool {
    let close = window.focused(cx);
    window.focus_next(cx);
    window.focused(cx) != close && dialog.is_some_and(|dialog| dialog.contains_focused(window, cx))
}

/// What the heading is to a screen reader, and whether it has the `keyboard`.
/// Narrator says a title that turns up twice when it is that of a dialog, and
/// any other live text once.
fn heading_role(question: bool, keyboard: bool, windows: bool) -> Role {
    match question {
        _ if windows && !keyboard => Role::Status,
        true => Role::AlertDialog,
        false => Role::Dialog,
    }
}

/// What a dialog's main button and its Enter key both run; false keeps the
/// dialog open.
pub(crate) type DialogConfirm = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) -> bool>;

/// Keep both actions reachable by Tab. Enter in the body uses the same
/// confirmation callback as the primary button.
pub(crate) fn dialog_footer(
    cancel: &'static str,
    action: (&'static str, &'static str),
    confirm: DialogConfirm,
) -> DialogFooter {
    dialog_footer_enabled(cancel, action, confirm, true)
}

pub(crate) fn dialog_footer_enabled(
    cancel: &'static str,
    action: (&'static str, &'static str),
    confirm: DialogConfirm,
    enabled: bool,
) -> DialogFooter {
    footer_then(cancel, action, confirm, enabled, Rc::new(|_, _| {}))
}

/// Enter closes the dialog as its main button does. When the kit closes it, it
/// hands the keyboard back a moment later, and takes it from the note that got
/// it from `confirm`.
pub(crate) fn enter_confirms(
    confirm: DialogConfirm,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) -> bool {
    move |event, window, cx| {
        if confirm(event, window, cx) {
            window.close_dialog(cx);
        }
        false
    }
}

/// What a dialog still has to do once it is gone, such as putting the
/// keyboard back where it was.
type DialogClosed = Rc<dyn Fn(&mut Window, &mut App)>;

/// The buttons close the dialog themselves, which skips its `on_close`, so
/// they run `closed` as well.
fn footer_then(
    cancel: &'static str,
    (confirm_id, confirm_label): (&'static str, &'static str),
    confirm: DialogConfirm,
    enabled: bool,
    closed: DialogClosed,
) -> DialogFooter {
    DialogFooter::new()
        .child(Button::new("dialog-cancel").label(cancel).on_click({
            let closed = closed.clone();
            move |_, window, cx| {
                window.close_dialog(cx);
                closed(window, cx);
            }
        }))
        .child(
            Button::new(confirm_id)
                .label(confirm_label)
                .primary()
                .disabled(!enabled)
                .on_click(move |event, window, cx| {
                    if confirm(event, window, cx) {
                        window.close_dialog(cx);
                        closed(window, cx);
                    }
                }),
        )
}

/// A few text fields with Cancel and one action: rename, new tag, new group.
/// A refused value stays in the dialog, with the reason under the fields.
pub(crate) struct Prompt {
    pub(crate) title: SharedString,
    /// Each field with its name. A single field shows no label, because the
    /// title already says what to type.
    pub(crate) fields: Vec<(&'static str, Entity<InputState>)>,
    pub(crate) hint: Option<&'static str>,
    pub(crate) action: &'static str,
    pub(crate) language: Language,
}

impl Prompt {
    pub(crate) fn open(
        self,
        window: &mut Window,
        cx: &mut App,
        confirm: impl Fn(&mut Window, &mut App) -> Result<(), SharedString> + 'static,
    ) {
        self.open_then(window, cx, confirm, |_, _| {})
    }

    /// `closed` runs however the prompt ends, to put the keyboard back.
    pub(crate) fn open_then(
        self,
        window: &mut Window,
        cx: &mut App,
        confirm: impl Fn(&mut Window, &mut App) -> Result<(), SharedString> + 'static,
        closed: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        let closed: DialogClosed = Rc::new(closed);
        let Self {
            title,
            fields,
            hint,
            action,
            language,
        } = self;
        let refusal: Rc<RefCell<Option<SharedString>>> = Rc::default();
        let focus = fields.first().map(|(_, input)| input.clone());
        let confirm: DialogConfirm = Rc::new({
            let refusal = refusal.clone();
            move |_, window, cx| {
                let why = confirm(window, cx).err();
                let why = why.and_then(|why| refused(why, cx));
                let done = why.is_none();
                *refusal.borrow_mut() = why;
                window.refresh();
                done
            }
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let ui = Metrics::get(cx);
            let theme = cx.theme();
            let single = fields.len() == 1;
            let why = refusal.borrow().clone();
            let hint = hint.filter(|_| why.is_none());
            dialog
                .named_dialog(title.clone(), DialogSize::Small, language, cx)
                .child(
                    v_flex()
                        .w_full()
                        .gap(ui.gap)
                        .children(fields.iter().map(|(label, input)| {
                            v_flex()
                                .w_full()
                                .gap_1()
                                .when(!single, |field| {
                                    field.child(
                                        div()
                                            .text_size(ui.label)
                                            .text_color(theme.muted_foreground)
                                            .child(*label),
                                    )
                                })
                                .child(Input::new(input).aria_label(*label).appearance(true))
                        }))
                        .when_some(hint, |body, text| {
                            body.child(
                                self::hint(text, cx)
                                    .id("prompt-hint")
                                    .role(Role::Label)
                                    .aria_value(text),
                            )
                        })
                        .when_some(why, |body, text| {
                            body.child(self::refusal("prompt-problem", text, cx))
                        }),
                )
                .footer(footer_then(
                    language.text("Cancel", "Avbryt"),
                    ("prompt-confirm", action),
                    confirm.clone(),
                    true,
                    closed.clone(),
                ))
                .on_ok({
                    let confirm = confirm.clone();
                    move |event, window, cx| confirm(event, window, cx)
                })
                .on_close({
                    let closed = closed.clone();
                    move |_, window, cx| closed(window, cx)
                })
        });
        if let Some(input) = focus {
            window.defer(cx, move |window, cx| {
                input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            });
        }
    }
}

/// One choice in a dialog's list: a name, and a quieter line under it when
/// the name alone can't tell two rows apart.
pub(crate) fn picker_row(
    id: impl Into<ElementId>,
    icon: Option<IconName>,
    name: impl Into<SharedString>,
    detail: Option<SharedString>,
    selected: bool,
    cx: &App,
) -> Stateful<Div> {
    let ui = Metrics::get(cx);
    let theme = cx.theme();
    let name = name.into();
    let label = match &detail {
        Some(detail) => format!("{name} · {detail}").into(),
        None => name.clone(),
    };
    let hover = theme.muted;
    h_flex()
        .id(id)
        .named_action(label, theme.ring)
        .aria_selected(selected)
        .w_full()
        .min_h(ui.row)
        .flex_none()
        .px(ui.gap)
        .py_1()
        .gap(ui.gap)
        .items_center()
        .rounded(theme.radius)
        .cursor_pointer()
        .when(!selected, |row| row.hover(move |row| row.bg(hover)))
        .when(selected, |row| row.bg(theme.muted_foreground.opacity(0.20)))
        .when_some(icon, |row, icon| {
            row.child(
                Icon::new(icon)
                    .with_size(ui.icon)
                    .flex_none()
                    .text_color(theme.muted_foreground),
            )
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(ui.label + px(1.))
                        .when(selected, |name| name.font_medium())
                        .child(name),
                )
                .when_some(detail, |text, detail| {
                    text.child(
                        div()
                            .truncate()
                            .text_size(ui.caption)
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    )
                }),
        )
}

/// What a list, panel or page shows while it has nothing: a mark, what is
/// missing and what to do about it. Add a button as a child when there is one.
pub(crate) fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let ui = Metrics::get(cx);
    let theme = cx.theme();
    v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap(ui.gap)
        .px(ui.margin)
        .py(ui.margin)
        .child(
            Icon::new(icon)
                .size(px(20.))
                .text_color(theme.muted_foreground),
        )
        .child(
            v_flex()
                .items_center()
                .gap_1()
                .max_w(px(320.))
                .text_center()
                .child(
                    div()
                        .text_size(ui.label + px(1.))
                        .font_medium()
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(ui.label)
                        .text_color(theme.muted_foreground)
                        .child(hint.into()),
                ),
        )
}

/// An empty state that stands in a page where a list will be: the same
/// words, inside a quiet frame so the gap reads as a place, not a mistake.
pub(crate) fn empty_panel(
    icon: IconName,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    cx: &App,
) -> Div {
    empty_state(icon, title, hint, cx)
        .py_3()
        .gap_1()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(cx.theme().border)
}

/// A control with its name above it.
pub(crate) fn field(name: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap_1p5()
        .child(
            div()
                .text_size(Metrics::get(cx).label)
                .text_color(cx.theme().muted_foreground)
                .child(name.into()),
        )
        .child(control)
}

/// One quiet line that says what a control does.
pub(crate) fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(Metrics::get(cx).label)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Has the title of a dialog said as it turns up.
fn say(title: &mut accesskit::Node) {
    title.set_live(accesskit::Live::Polite);
}

/// Has a problem said at once, over what is being read.
fn alarm(id: &'static str, text: impl Into<SharedString>) -> LiveRegion {
    LiveRegion::new(id, text).assertive()
}

/// Why something was refused, read out as well as shown.
pub(crate) fn problem(id: &'static str, text: impl Into<SharedString>, cx: &App) -> Div {
    div().debug_selector(|| id.into()).child(
        alarm(id, text)
            .text_size(Metrics::get(cx).label)
            .text_color(cx.theme().danger),
    )
}

/// How many times something was refused, so that each time has its number.
#[derive(Default)]
struct Refusals(usize);

impl Global for Refusals {}

pub(crate) fn count_refusal(cx: &mut App) {
    cx.default_global::<Refusals>().0 += 1;
}

pub(crate) fn refusals(cx: &App) -> usize {
    cx.try_global::<Refusals>().map_or(0, |all| all.0)
}

/// Why a try was refused, for [`refusal`] to show.
pub(crate) fn refused<T>(why: T, cx: &mut App) -> Option<T> {
    count_refusal(cx);
    Some(why)
}

/// The [`problem`] with what someone tried. A new try is answered again, also
/// in the same words.
pub(crate) fn refusal(id: &'static str, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    div().id((id, refusals(cx))).child(problem(id, text, cx))
}

/// Something that is on or off: what it does on the left, a switch on the
/// right.
pub(crate) fn switch_row(
    id: &'static str,
    name: &'static str,
    detail: Option<&'static str>,
    on: bool,
    enabled: bool,
    cx: &App,
    change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Div {
    let ui = Metrics::get(cx);
    h_flex()
        .w_full()
        .min_h(ui.row)
        .py_1()
        .gap(ui.inset)
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(ui.label + px(1.)).child(name))
                .when_some(detail, |text, detail| text.child(hint(detail, cx))),
        )
        .child(
            Switch::new(id)
                .small()
                .checked(on)
                .disabled(!enabled)
                .accessibility_label(name)
                .on_click(change)
                .ring_outside(),
        )
}

/// The single button of a dialog that only reports something. It ends the
/// dialog the way Escape does, so what the dialog does on closing still runs.
pub(crate) fn closing_footer(language: Language) -> DialogFooter {
    DialogFooter::new().child(
        Button::new("dialog-done")
            .label(language.text("Close", "Lukk"))
            .primary()
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(gpui_kit::base::actions::Cancel), cx)
            }),
    )
}

/// A report read top to bottom. It takes the height it needs and scrolls
/// when the list is long.
pub(crate) fn result_lines(
    id: &'static str,
    lines: &[String],
    scroll: &ScrollHandle,
    cx: &App,
) -> AnyElement {
    let ui = Metrics::get(cx);
    div()
        .relative()
        .w_full()
        .child(
            v_flex()
                .id(id)
                .w_full()
                .max_h(px(420.))
                .gap(ui.gap)
                .text_size(ui.label + px(1.))
                .track_scroll(scroll)
                .overflow_y_scroll()
                .children(
                    lines
                        .iter()
                        .map(|line| div().flex_none().w_full().child(line.clone())),
                ),
        )
        .vertical_scrollbar(scroll)
        .into_any_element()
}

/// Named values someone should read before agreeing, such as the command and
/// the folder it runs in.
pub(crate) fn facts<N: Into<SharedString>>(
    rows: impl IntoIterator<Item = (N, String)>,
    cx: &App,
) -> Div {
    let ui = Metrics::get(cx);
    let theme = cx.theme();
    v_flex()
        .w_full()
        .gap(ui.gap)
        .p(ui.inset)
        .rounded(theme.radius)
        .bg(theme.muted)
        .children(rows.into_iter().enumerate().map(|(ix, (name, value))| {
            let name = name.into();
            v_flex()
                .id(("fact", ix))
                .role(Role::Label)
                .aria_value(format!("{name}: {value}"))
                .w_full()
                .child(
                    div()
                        .text_size(ui.caption)
                        .text_color(theme.muted_foreground)
                        .child(name),
                )
                .child(
                    div()
                        .w_full()
                        .font_family(theme.mono_font_family.clone())
                        .text_size(ui.label)
                        .child(value),
                )
        }))
}

/// `text` with a name for each character that would hide, or turn around what
/// stands beside it.
fn with_hidden_named(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    for c in text.chars() {
        // A sign that chooses the form of the letter before it.
        let form = match c {
            '\u{180b}'..='\u{180f}' => matches!(before, '\u{1820}'..='\u{18aa}'),
            '\u{e0100}'..='\u{e01ef}' => matches!(
                before,
                '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}'
            ),
            _ => false,
        };
        before = c;
        let hidden = c.is_control() && !matches!(c, '\n' | '\t')
            || matches!(
                c,
                '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}'
                    | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
                    | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
                    | '\u{e0000}'..='\u{e0fff}'
            );
        if hidden && !form {
            out.push_str(&format!("[U+{:04X}]", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Text from outside the app before someone agrees to it. All of it is there:
/// a long one says how many lines it has and shows its scrollbar at once.
pub(crate) fn outside_text(
    id: &'static str,
    language: Language,
    text: &str,
    scroll: &ScrollHandle,
    cx: &App,
) -> Div {
    let text = with_hidden_named(&text.replace("\r\n", "\n"));
    let name = language.text("Text to add", "Tekst som legges til");
    let name = match text.lines().count() {
        0 | 1 => name.to_owned(),
        lines => language.pick(
            format!("{name} · {lines} lines"),
            format!("{name} · {lines} linjer"),
        ),
    };
    div()
        .relative()
        .w_full()
        .child(
            div()
                .id(id)
                .debug_selector(|| "outside-text".into())
                .w_full()
                .max_h(px(200.))
                .track_scroll(scroll)
                .overflow_y_scroll()
                .child(facts([(name, text)], cx)),
        )
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(scroll)
                    .mode(ScrollbarMode::Always)
                    .viewport_from_layout(),
            ),
        )
}

/// A program and its arguments as one line someone could type in a terminal.
/// Every argument stays visible, quoted when its edges would be unclear.
pub(crate) fn command_line<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(|part| {
            let plain = !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_-./:=@%+,~".contains(c));
            if plain {
                part.to_string()
            } else {
                format!("'{}'", part.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A path the way people write it, with `~` for their own folder.
pub(crate) fn home_path(path: &std::path::Path) -> String {
    let home = directories::UserDirs::new().map(|dirs| dirs.home_dir().to_owned());
    tilde(crate::native_path::desktop(path), home.as_deref())
}

/// A path to read, not to type: from the vault's own folder when it is
/// inside the vault, else with `~`. A long one keeps both ends, because the
/// start says which disk or account and the end says which file.
///
/// Not for a place where someone agrees to a path: use [`whole_path`] there.
pub(crate) fn shown_path(path: &std::path::Path, vault: Option<&std::path::Path>) -> String {
    shortened(&whole_path(path, vault))
}

/// As [`shown_path`], with every folder kept.
pub(crate) fn whole_path(path: &std::path::Path, vault: Option<&std::path::Path>) -> String {
    use crate::native_path::{desktop, portable};
    // Windows opens a vault as `\\?\C:\…`. A folder someone picks or types is `C:\…`.
    let inside = vault
        .and_then(|root| desktop(path).strip_prefix(desktop(root)).ok())
        .filter(|rest| !rest.as_os_str().is_empty());
    match inside {
        Some(rest) => portable(rest),
        None => home_path(path),
    }
}

/// The longest path shown whole. Longer ones lose folders from the middle.
const PATH_LENGTH: usize = 48;

fn shortened(path: &str) -> String {
    // A network share is known by its whole start.
    if path.chars().count() <= PATH_LENGTH || cfg!(windows) && path.starts_with(r"\\") {
        return path.to_owned();
    }
    // Only a Windows path outside the vault and the home folder has `\`.
    let slash = if cfg!(windows) && !path.contains('/') {
        "\\"
    } else {
        "/"
    };
    let parts: Vec<&str> = path.split(slash).collect();
    // `/Volumes/…` keeps its first folder, `~/…` its tilde.
    let lead = if parts[0].is_empty() { 2 } else { 1 };
    if parts.len() <= lead + 1 {
        return path.to_owned();
    }
    let head = parts[..lead].join(slash);
    let mut used = head.chars().count() + 2;
    let mut kept = 0;
    for part in parts[lead..].iter().rev() {
        let cost = part.chars().count() + 1;
        if kept > 0 && used + cost > PATH_LENGTH {
            break;
        }
        used += cost;
        kept += 1;
    }
    if kept == parts.len() - lead {
        return path.to_owned();
    }
    let end = parts[parts.len() - kept..].join(slash);
    format!("{head}{slash}…{slash}{end}")
}

/// The path someone wrote, with `~` read as their own folder.
pub(crate) fn from_home_path(text: &str) -> std::path::PathBuf {
    let text = text.trim();
    let rest = (text == "~")
        .then_some("")
        .or(text.strip_prefix("~/"))
        .or(text.strip_prefix("~\\").filter(|_| cfg!(windows)));
    match rest.zip(directories::UserDirs::new()) {
        Some(("", dirs)) => dirs.home_dir().to_owned(),
        Some((rest, dirs)) => dirs.home_dir().join(rest),
        None => text.into(),
    }
}

fn tilde(path: &std::path::Path, home: Option<&std::path::Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", crate::native_path::portable(rest)),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        alarm, command_line, heading_role, say, shortened, shown_path, tilde, whole_path,
        with_hidden_named, DialogSize,
    };
    #[cfg(windows)]
    use super::{from_home_path, home_path};
    use gpui_kit::accesskit::{Live, Node};
    use gpui_kit::{Element as _, Role};
    use std::path::Path;

    /// The tree the other tests read does not tell this.
    #[test]
    fn a_title_waits_its_turn_and_a_problem_does_not() {
        let mut title = Node::new(Role::Dialog);
        say(&mut title);
        assert_eq!(title.live(), Some(Live::Polite));
        let mut problem = Node::new(Role::Status);
        alarm("problem", "Text").write_a11y_info(&mut problem);
        assert_eq!(problem.live(), Some(Live::Assertive));
    }

    /// A live text has to stay one, or Narrator says nothing of the dialog.
    #[test]
    fn a_title_that_is_said_is_no_dialog_on_windows() {
        for (question, role) in [(true, Role::AlertDialog), (false, Role::Dialog)] {
            assert_eq!(heading_role(question, false, true), Role::Status);
            assert_eq!(heading_role(question, true, true), role);
            assert_eq!(heading_role(question, false, false), role);
        }
    }

    #[test]
    fn a_command_line_keeps_every_argument_apart() {
        assert_eq!(command_line(["/bin/sh", "-l", "-i"]), "/bin/sh -l -i");
        assert_eq!(
            command_line(["run", "two words", "", "it's; rm"]),
            "run 'two words' '' 'it'\\''s; rm'"
        );
    }

    #[test]
    fn text_from_outside_hides_nothing() {
        let plain = "Blå øy 東京 👩‍👩‍👧 葛\u{e0100}城 ᠪᠠᠢᠨ\u{180e}ᠠ\n\t- [ ] *One*";
        assert_eq!(with_hidden_named(plain), plain);
        assert_eq!(
            with_hidden_named("a\u{202e}b\u{200b}c\rd\u{1b}e\u{e0041}f\u{e0149}"),
            "a[U+202E]b[U+200B]c[U+000D]d[U+001B]e[U+E0041]f[U+E0149]"
        );
    }

    #[test]
    fn paths_below_home_start_with_a_tilde() {
        let home = Some(Path::new("/Users/someone"));
        assert_eq!(tilde(Path::new("/Users/someone/Notes"), home), "~/Notes");
        assert_eq!(tilde(Path::new("/Users/someone"), home), "~");
        assert_eq!(
            tilde(Path::new("/Users/someone-else"), home),
            "/Users/someone-else"
        );
        assert_eq!(tilde(Path::new("/tmp/a"), None), "/tmp/a");
    }

    #[test]
    fn a_path_in_the_vault_is_told_from_the_vault() {
        let vault = Path::new("/Volumes/Data/Coast Journal");
        assert_eq!(
            shown_path(&vault.join("Logbook/Sound map.md"), Some(vault)),
            "Logbook/Sound map.md"
        );
        // The vault itself, and anything outside it, keep their own place.
        assert_eq!(
            shown_path(vault, Some(vault)),
            "/Volumes/Data/Coast Journal"
        );
        assert_eq!(shown_path(Path::new("/tmp/a.md"), Some(vault)), "/tmp/a.md");
        // Where a path is agreed to, no folder is left out.
        let deep = vault.join("Archive/2024/Field recordings/Outer islands/Herføl.md");
        assert_eq!(
            whole_path(&deep, Some(vault)),
            "Archive/2024/Field recordings/Outer islands/Herføl.md"
        );
        assert_ne!(
            shown_path(&deep, Some(vault)),
            whole_path(&deep, Some(vault))
        );
    }

    #[test]
    fn a_long_path_keeps_both_ends() {
        assert_eq!(shortened("~/Notes/Sound map.md"), "~/Notes/Sound map.md");
        assert_eq!(
            shortened("~/Library/Mobile Documents/iCloud~md~obsidian/Documents/Coast Journal"),
            "~/…/iCloud~md~obsidian/Documents/Coast Journal"
        );
        assert_eq!(
            shortened("/Volumes/Data/Archive/2024/Field recordings/Outer islands/Herføl.md"),
            "/Volumes/…/Outer islands/Herføl.md"
        );
        // The last name stays whole however long it is.
        let name = "a".repeat(60);
        assert_eq!(
            shortened(&format!("~/one/two/{name}")),
            format!("~/…/{name}")
        );
        // Nothing to drop between the two ends.
        let flat = format!("~/{name}");
        assert_eq!(shortened(&flat), flat);
    }

    /// A vault opened on Windows has a `\\?\` path, and home has not.
    #[cfg(windows)]
    #[test]
    fn windows_paths_read_like_any_other() {
        let home = directories::UserDirs::new().unwrap().home_dir().to_owned();
        let vault = std::path::PathBuf::from(format!(r"\\?\{}\Notes", home.display()));
        assert_eq!(home_path(&vault), "~/Notes");
        assert_eq!(from_home_path(r"~\Notes"), home.join("Notes"));
        assert_eq!(
            shown_path(
                &vault.join("Inbox").join("Clip.md"),
                Some(&home.join("Notes"))
            ),
            "Inbox/Clip.md"
        );
        assert_eq!(
            shortened(r"D:\Archive\2024\Field recordings\Outer islands\Herføl.md"),
            r"D:\…\Field recordings\Outer islands\Herføl.md"
        );
        assert_eq!(home_path(Path::new(r"\\?\D:\Notes")), r"D:\Notes");
    }

    #[test]
    fn dialogs_come_in_three_widths() {
        let widths =
            [DialogSize::Small, DialogSize::Medium, DialogSize::Large].map(DialogSize::width);
        assert!(widths.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
