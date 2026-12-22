//! The message card above the status bar: what just happened, and at most
//! one thing to do about it.
//!
//! A note leaves by itself. A problem stays until it is put away, because
//! the thing the person asked for did not happen and they may not have been
//! looking. An offer is something the app found and nobody asked for: it
//! waits without a clock, also while the person writes, and leaves when it is
//! answered or closed.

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
    Offer,
}

impl Tone {
    /// Whether the message leaves when the person writes on.
    fn settles(self) -> bool {
        self == Tone::Note
    }
}

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

#[derive(Clone)]
pub(crate) struct Toast {
    message: SharedString,
    tone: Tone,
    /// The one thing to do about it: undo it, open it, show it.
    action: Option<(SharedString, Run)>,
    /// The note that waits to be saved. The card leaves once it can be.
    paused: Option<EntityId>,
    /// Shown in the workspace with its window in front.
    seen: bool,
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
            paused: None,
            seen: false,
        }
    }

    #[cfg(test)]
    pub(super) fn message(&self) -> &str {
        &self.message
    }

    /// Whether the card waits to be put away instead of leaving by itself.
    pub(super) fn stays(&self) -> bool {
        self.shown_for().is_none()
    }

    /// How long the card stays. `None` keeps it until it is put away.
    fn shown_for(&self) -> Option<Duration> {
        match self.tone {
            Tone::Problem | Tone::Offer => None,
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

/// The card to bring back when the new one leaves. A note or an offer that
/// covers an open problem keeps it. A new problem takes the place of an older
/// one.
fn held(before: Option<Toast>, held: Option<Toast>, new_problem: bool) -> Option<Toast> {
    if new_problem {
        return None;
    }
    before.filter(Toast::stays).or(held)
}

/// The card shown and the card held once what one of them says is over.
/// A card it covered comes back, as when it is closed.
fn without(
    shown: Option<Toast>,
    held: Option<Toast>,
    over: impl Fn(&Toast) -> bool,
) -> (Option<Toast>, Option<Toast>) {
    let held = held.filter(|toast| !over(toast));
    match shown {
        Some(toast) if over(&toast) => (held, None),
        shown => (shown, held),
    }
}

fn without_offer(shown: Option<Toast>, held: Option<Toast>) -> (Option<Toast>, Option<Toast>) {
    without(shown, held, |toast| toast.tone == Tone::Offer)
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

    /// Say that `doc` is not saved for now. The card stays until it can be.
    pub(super) fn note_paused(
        &mut self,
        doc: EntityId,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Problem);
        toast.paused = Some(doc);
        self.show_toast(toast, cx);
    }

    /// `doc` can be saved again, so the card that said otherwise leaves, also
    /// from under a note that covers it.
    pub(super) fn saving_resumed(&mut self, doc: EntityId) {
        (self.status_note, self.status_held) =
            without(self.status_note.take(), self.status_held.take(), |toast| {
                toast.paused == Some(doc)
            });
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

    /// Offer something the app found by itself. The card waits to be answered
    /// or closed, also while the person writes.
    pub(crate) fn note_offer(
        &mut self,
        message: impl Into<SharedString>,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Offer);
        toast.action = Some((label.into(), Rc::new(run)));
        self.show_toast(toast, cx);
    }

    /// A bumped epoch keeps an older timer from clearing a newer card.
    fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.status_epoch += 1;
        let epoch = self.status_epoch;
        let shown = toast.shown_for();
        let toast_tone = toast.tone;
        let before = self.status_note.replace(toast);
        self.status_held = held(before, self.status_held.take(), toast_tone == Tone::Problem);
        if let Some(shown) = shown {
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                smol::Timer::after(shown).await;
                let _ = this.update(&mut *cx, |this, cx| {
                    if this.status_epoch == epoch {
                        this.put_note_away();
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Take the card down. A problem a note had covered comes back: it was
    /// never closed. The card's own timer is done with: left running, it
    /// would take down the problem that has just come back.
    pub(super) fn put_note_away(&mut self) {
        self.status_epoch += 1;
        self.status_note = self.status_held.take();
    }

    /// Writing on puts a note away. A problem waits to be read, and an
    /// offer for an answer: it is made once, so it must not be typed past.
    pub(super) fn settle_note(&mut self) {
        if self
            .status_note
            .as_ref()
            .is_some_and(|toast| toast.tone.settles())
        {
            self.put_note_away();
        }
    }

    /// What an offer pointed to has been opened another way, so the offer is
    /// answered: it leaves, also from under a note that covers it.
    pub(super) fn offer_answered(&mut self) {
        // The card that returns must not meet an older timer. A note that
        // covers the offer keeps its own.
        if self
            .status_note
            .as_ref()
            .is_some_and(|toast| toast.tone == Tone::Offer)
        {
            self.status_epoch += 1;
        }
        (self.status_note, self.status_held) =
            without_offer(self.status_note.take(), self.status_held.take());
    }

    /// Nothing said so far concerns what is open now.
    pub(super) fn clear_notes(&mut self) {
        self.status_note = None;
        self.status_held = None;
    }

    /// The card is on the screen, in the window in front.
    pub(super) fn note_seen(&mut self) {
        if let Some(toast) = &mut self.status_note {
            toast.seen = true;
        }
    }

    /// A problem as a card for the Settings window as well. What failed may
    /// have been asked for there, with this window behind it. One that was
    /// already shown here, such as about a link in a note, stays here.
    pub(crate) fn problem_card(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let problem = self
            .status_note
            .clone()
            .filter(|toast| toast.tone == Tone::Problem && !toast.seen)?;
        Some(self.render_message(problem, cx).into_any_element())
    }

    /// The card. It never takes the keyboard; a click puts it away.
    pub(super) fn render_message(&self, toast: Toast, cx: &Context<Self>) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let theme = cx.theme();
        let language = self.settings.language;
        let problem = toast.tone == Tone::Problem;
        let stays = toast.stays();
        let dismiss = || {
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.put_note_away();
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
                    .debug_selector(|| "status-message".into())
                    .role(if problem { Role::Alert } else { Role::Status })
                    .aria_label(toast.message.clone())
                    .occlude()
                    .max_w(px(520.))
                    .pl(ui.inset)
                    .pr(if stays || toast.action.is_some() {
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
                                    this.put_note_away();
                                    run(this, window, cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .when(stays, |card| {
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
    use super::{held, without_offer, Toast, Tone, ACTION_TIME};
    use std::rc::Rc;

    #[test]
    fn a_note_covers_a_problem_without_closing_it() {
        let problem = || Some(Toast::new("Could not save", Tone::Problem));
        let note = || Some(Toast::new("Copied", Tone::Note));
        let text = |toast: Option<Toast>| toast.map(|toast| toast.message.to_string());
        // A note over an open problem: the problem waits behind it.
        assert_eq!(
            text(held(problem(), None, false)).as_deref(),
            Some("Could not save")
        );
        // A second note leaves the same problem waiting.
        assert_eq!(
            text(held(note(), problem(), false)).as_deref(),
            Some("Could not save")
        );
        // A note over a note holds nothing, and a new problem replaces the old.
        assert_eq!(text(held(note(), None, false)), None);
        assert_eq!(text(held(problem(), None, true)), None);
        assert_eq!(text(held(note(), problem(), true)), None);
    }

    #[test]
    fn an_offer_waits_without_closing_the_problem_under_it() {
        let offer = Toast::new("Settings found", Tone::Offer);
        assert_eq!(offer.shown_for(), None);
        // Writing on puts a note away, and neither an offer nor a problem.
        assert!(Tone::Note.settles());
        assert!(!Tone::Offer.settles() && !Tone::Problem.settles());
        let problem = Some(Toast::new("Could not save", Tone::Problem));
        // The offer is not a problem, so the problem it covers is kept.
        let kept = held(problem, None, offer.tone == Tone::Problem);
        assert_eq!(
            kept.map(|toast| toast.message.to_string()).as_deref(),
            Some("Could not save")
        );
    }

    #[test]
    fn an_answered_offer_leaves_from_on_top_and_from_under_a_note() {
        let offer = || Some(Toast::new("Settings found", Tone::Offer));
        let note = || Some(Toast::new("Saved", Tone::Note));
        let problem = || Some(Toast::new("Could not save", Tone::Problem));
        let said = |toast: &Option<Toast>| toast.as_ref().map(|toast| toast.message.to_string());
        // On top of a problem: the problem comes back.
        let (shown, held) = without_offer(offer(), problem());
        assert_eq!(said(&shown).as_deref(), Some("Could not save"));
        assert!(held.is_none());
        // Under a note: the note stays, and nothing returns after it.
        let (shown, held) = without_offer(note(), offer());
        assert_eq!(said(&shown).as_deref(), Some("Saved"));
        assert!(held.is_none());
        // With no offer, both cards are as they were.
        let (shown, held) = without_offer(note(), problem());
        assert_eq!(said(&shown).as_deref(), Some("Saved"));
        assert_eq!(said(&held).as_deref(), Some("Could not save"));
    }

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
