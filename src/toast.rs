//! The message card above the status bar: what just happened, and at most
//! one thing to do about it.
//!
//! A note leaves by itself. A problem stays until it is put away, because
//! the thing the person asked for did not happen and they may not have been
//! looking.

use std::rc::Rc;
use std::time::Duration;

use super::Workspace;
use crate::accessibility::IconButtonExt;
use crate::workspace_design::{Metrics, TypeScale as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, ActiveTheme, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Note,
    Problem,
}

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

#[derive(Clone)]
pub(crate) struct Toast {
    message: SharedString,
    tone: Tone,
    /// The one thing to do about it: undo it, open it, show it.
    action: Option<(SharedString, Run)>,
}

/// An action needs longer than its message takes to read: the hand has to
/// get there too.
const ACTION_TIME: Duration = Duration::from_secs(8);

impl Toast {
    fn new(message: impl Into<SharedString>, tone: Tone) -> Self {
        Self {
            message: message.into(),
            tone,
            action: None,
        }
    }

    /// Whether the card waits to be put away instead of leaving by itself.
    pub(super) fn stays(&self) -> bool {
        self.shown_for().is_none()
    }

    /// How long the card stays. `None` keeps it until it is put away.
    fn shown_for(&self) -> Option<Duration> {
        match self.tone {
            Tone::Problem => None,
            Tone::Note => {
                let read = super::reading_time(&self.message);
                Some(if self.action.is_some() {
                    read.max(ACTION_TIME)
                } else {
                    read
                })
            }
        }
    }
}

impl Workspace {
    /// Say what just happened. Long messages stay longer.
    pub(crate) fn note_status(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show_toast(Toast::new(message, Tone::Note), cx);
    }

    /// Say what did not happen. The card stays until it is put away.
    pub(crate) fn note_problem(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.show_toast(Toast::new(message, Tone::Problem), cx);
    }

    /// Say what just happened and offer one thing to do about it.
    pub(crate) fn note_action(
        &mut self,
        message: impl Into<SharedString>,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Note);
        toast.action = Some((label.into(), Rc::new(run)));
        self.show_toast(toast, cx);
    }

    /// A bumped epoch keeps an older timer from clearing a newer card.
    fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.status_epoch += 1;
        let epoch = self.status_epoch;
        let shown = toast.shown_for();
        self.status_note = Some(toast);
        if let Some(shown) = shown {
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                smol::Timer::after(shown).await;
                let _ = this.update(&mut *cx, |this, cx| {
                    if this.status_epoch == epoch {
                        this.status_note = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The card. It never takes the keyboard; a click puts it away.
    pub(super) fn render_message(&self, toast: Toast, cx: &Context<Self>) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let language = self.settings.language;
        let problem = toast.tone == Tone::Problem;
        let dismiss = || {
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.status_note = None;
                cx.notify();
            })
        };
        h_flex()
            .absolute()
            .bottom(ui.row + ui.inset)
            .left_0()
            .right_0()
            .justify_center()
            .child(
                h_flex()
                    .id("status-message")
                    .role(if problem { Role::Alert } else { Role::Status })
                    .aria_label(toast.message.clone())
                    .occlude()
                    .max_w(px(520.))
                    .pl(ui.inset)
                    .pr(if problem || toast.action.is_some() {
                        px(6.)
                    } else {
                        ui.inset
                    })
                    .py(px(6.))
                    .gap(ui.gap)
                    .items_center()
                    .rounded(theme.radius_lg)
                    .bg(theme.popover)
                    .border_1()
                    .border_color(if problem {
                        theme.danger.opacity(0.55)
                    } else {
                        theme.border
                    })
                    .shadow_md()
                    .text_label()
                    .text_color(theme.popover_foreground)
                    .cursor_pointer()
                    .child(
                        Icon::new(if problem {
                            IconName::TriangleAlert
                        } else {
                            IconName::Info
                        })
                        .size(ui.icon)
                        .flex_shrink_0()
                        .text_color(if problem {
                            theme.danger
                        } else {
                            theme.muted_foreground
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(2.))
                            .child(toast.message.clone()),
                    )
                    .when_some(toast.action.clone(), |card, (label, run)| {
                        card.child(
                            Button::new("status-action")
                                .ghost()
                                .small()
                                .label(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.status_note = None;
                                    run(this, window, cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .when(problem, |card| {
                        card.child(
                            Button::new("status-dismiss")
                                .ghost()
                                .small()
                                .icon(IconName::X)
                                .named_icon(language.text("Dismiss", "Lukk"))
                                .on_click(dismiss()),
                        )
                    })
                    .on_click(dismiss()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Toast, Tone, ACTION_TIME};
    use std::rc::Rc;

    #[test]
    fn a_problem_stays_and_a_note_leaves() {
        assert_eq!(
            Toast::new("Could not save", Tone::Problem).shown_for(),
            None
        );
        let note = Toast::new("Saved", Tone::Note);
        assert_eq!(note.shown_for().map(|shown| shown.as_secs()), Some(4));
    }

    #[test]
    fn an_action_gets_time_to_be_reached() {
        let mut toast = Toast::new("Moved to trash", Tone::Note);
        toast.action = Some(("Undo".into(), Rc::new(|_, _, _| {})));
        assert_eq!(toast.shown_for(), Some(ACTION_TIME));
        // A long message already stays longer than that.
        let mut long = Toast::new("a".repeat(900), Tone::Note);
        long.action = toast.action.clone();
        assert_eq!(long.shown_for().map(|shown| shown.as_secs()), Some(12));
    }
}
