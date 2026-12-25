//! The message card above the status bar: what just happened, and at most
//! one thing to do about it.
//!
//! A note leaves by itself. A problem stays until it is put away, because
//! the thing the person asked for did not happen and they may not have been
//! looking. An offer is something the app found and nobody asked for: it
//! waits without a clock, also while the person writes, and leaves when it is
//! answered or closed.

use std::mem::take;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use super::Workspace;
use crate::accessibility::{unseen, IconButtonExt};
use crate::workspace_design::{Metrics, TypeScale as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::live_region::LiveRegion;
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

/// How much is lost with a problem that is pushed away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    /// Only that something is no longer on the screen.
    Aside,
    Plain,
    /// Something that is not saved. The card can hold the only copy.
    Unsaved,
}

/// The window a screen reader hears a message in. The other one that shows it
/// keeps quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaidIn {
    Workspace,
    Settings,
}

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

#[derive(Clone)]
pub(crate) struct Toast {
    message: SharedString,
    tone: Tone,
    weight: Weight,
    /// The one thing to do about it: undo it, open it, show it.
    action: Option<(SharedString, Run)>,
    /// The notes that wait to be saved. The card leaves once they all are.
    paused: Vec<EntityId>,
    /// The note an offer is about. One without is about the vault. For a
    /// problem, the file that did not get the name typed for it.
    about: Option<PathBuf>,
    /// Shown in the workspace with its window in front.
    seen: bool,
    said: Option<SaidIn>,
}

/// An action needs longer than its message takes to read: the hand has to
/// get there too.
const ACTION_TIME: Duration = Duration::from_secs(8);

impl Toast {
    fn new(message: impl Into<SharedString>, tone: Tone) -> Self {
        Self {
            message: message.into(),
            tone,
            weight: Weight::Plain,
            action: None,
            paused: Vec::new(),
            about: None,
            seen: false,
            said: None,
        }
    }

    #[cfg(test)]
    pub(super) fn message(&self) -> &str {
        &self.message
    }

    fn offers(&self, about: Option<&Path>) -> bool {
        self.tone == Tone::Offer && self.about.as_deref() == about
    }

    /// Whether the card waits to be put away instead of leaving by itself.
    pub(super) fn stays(&self) -> bool {
        self.shown_for().is_none()
    }

    /// Whether this problem is kept when the problem `new` comes: it says
    /// more, or it is about something else that is not saved.
    fn outlasts(&self, new: &Toast) -> bool {
        let same = match &self.paused[..] {
            [] => self.message == new.message && new.paused.is_empty(),
            // Their text is in the notes still, so the newest card will do.
            notes => notes.iter().all(|doc| new.paused.contains(doc)),
        };
        self.tone == Tone::Problem
            && !same
            && (self.weight > new.weight || self.weight == Weight::Unsaved)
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

/// The cards to bring back when the `new` one leaves, the latest last. A note
/// or an offer that covers an open problem keeps it. A new problem takes the
/// place of the older ones, except those that say more. An offer is made once,
/// so it waits under a problem too.
fn held(before: Option<Toast>, mut held: Vec<Toast>, new: &Toast) -> Vec<Toast> {
    held.extend(before.filter(Toast::stays));
    if new.tone == Tone::Problem {
        held.retain(|toast| toast.tone == Tone::Offer || toast.outlasts(new));
    }
    held
}

/// The card shown and the cards held once what one of them says is over.
/// A card it covered comes back, as when it is closed.
fn without(
    shown: Option<Toast>,
    mut held: Vec<Toast>,
    over: impl Fn(&Toast) -> bool,
) -> (Option<Toast>, Vec<Toast>) {
    held.retain(|toast| !over(toast));
    let shown = match shown {
        Some(toast) if over(&toast) => held.pop(),
        shown => shown,
    };
    (shown, held)
}

/// The text of a message, which a screen reader says when it turns up. Each
/// card has its own number, so the same words are said again on a new one.
fn spoken(toast: &Toast, epoch: u64) -> LiveRegion {
    let text = LiveRegion::new(("status-text", epoch as usize), toast.message.clone());
    match toast.tone {
        Tone::Problem => text.assertive(),
        Tone::Note | Tone::Offer => text,
    }
}

fn without_offer(
    shown: Option<Toast>,
    held: Vec<Toast>,
    about: Option<&Path>,
) -> (Option<Toast>, Vec<Toast>) {
    without(shown, held, |toast| toast.offers(about))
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

    /// Say why `path` did not get the name that was typed. The card leaves when
    /// the name is taken or given up.
    pub(crate) fn note_refused_name(
        &mut self,
        path: PathBuf,
        problem: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(problem, Tone::Problem);
        toast.about = Some(path);
        self.show_toast(toast, cx);
    }

    /// The name of `path` is no longer asked for, so a card that said why one
    /// was refused leaves, also from under a note that covers it.
    pub(crate) fn name_settled(&mut self, path: &Path, cx: &mut Context<Self>) {
        (self.status_note, self.status_held) =
            without(self.status_note.take(), take(&mut self.status_held), |t| {
                t.tone == Tone::Problem && t.about.as_deref() == Some(path)
            });
        cx.notify();
    }

    /// Say what else did not happen, on the card of the problem that is shown.
    /// A card of its own could be gone before it was seen.
    pub(super) fn note_problem_too(&mut self, message: &'static str, cx: &mut Context<Self>) {
        match &mut self.status_note {
            Some(card) if card.tone == Tone::Problem => {
                card.message = format!("{} {message}", card.message).into();
                cx.notify();
            }
            _ => self.note_problem(message, cx),
        }
    }

    /// Say that something is no longer on the screen, and nothing is lost.
    pub(crate) fn note_gone(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let mut toast = Toast::new(message, Tone::Problem);
        toast.weight = Weight::Aside;
        self.show_toast(toast, cx);
    }

    /// Say which words could not be saved. No other problem closes the card.
    pub(crate) fn note_lost_words(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Problem);
        toast.weight = Weight::Unsaved;
        self.show_toast(toast, cx);
    }

    /// Say that `docs` are not saved for now. The card stays until they are.
    pub(super) fn note_paused(
        &mut self,
        docs: impl IntoIterator<Item = EntityId>,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Problem);
        toast.weight = Weight::Unsaved;
        toast.paused = docs.into_iter().collect();
        self.show_toast(toast, cx);
    }

    /// `doc` has nothing left to save or is closed, so the card that said
    /// otherwise leaves, also from under a note that covers it.
    pub(super) fn saving_resumed(&mut self, doc: EntityId) {
        (self.status_note, self.status_held) =
            without(self.status_note.take(), take(&mut self.status_held), |t| {
                t.paused == [doc]
            });
        for toast in self.status_note.iter_mut().chain(&mut self.status_held) {
            toast.paused.retain(|waits| *waits != doc);
        }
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

    /// Offer something the app found by itself, in the note `about` or in the
    /// vault. The card waits to be answered or closed, also while the person
    /// writes.
    pub(crate) fn note_offer(
        &mut self,
        about: Option<PathBuf>,
        message: impl Into<SharedString>,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let mut toast = Toast::new(message, Tone::Offer);
        toast.about = about;
        toast.action = Some((label.into(), Rc::new(run)));
        self.show_toast(toast, cx);
    }

    /// A bumped epoch keeps an older timer from clearing a newer card.
    fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.status_epoch += 1;
        let epoch = self.status_epoch;
        let shown = toast.shown_for();
        self.status_held = held(self.status_note.take(), take(&mut self.status_held), &toast);
        // A card that comes back is said again.
        for toast in &mut self.status_held {
            toast.said = None;
        }
        self.status_note = Some(toast);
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

    /// Take the card down. A problem it had covered comes back: it was never
    /// closed. The card's own timer is done with: left running, it
    /// would take down the problem that has just come back.
    pub(super) fn put_note_away(&mut self) {
        self.status_epoch += 1;
        self.status_note = self.status_held.pop();
    }

    /// Escape that nothing else had a use for puts a problem away. The words
    /// that are only on the card stay: a key pressed once too often must not
    /// be the end of them.
    pub(super) fn escape_problem(&mut self) -> bool {
        let closes = self.status_note.as_ref().is_some_and(|toast| {
            let only_copy = toast.weight == Weight::Unsaved && toast.paused.is_empty();
            toast.tone == Tone::Problem && !only_copy
        });
        if closes {
            self.put_note_away();
        }
        closes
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
    pub(super) fn offer_answered(&mut self, about: Option<&Path>) {
        // The card that returns must not meet an older timer. A note that
        // covers the offer keeps its own.
        if self
            .status_note
            .as_ref()
            .is_some_and(|toast| toast.offers(about))
        {
            self.status_epoch += 1;
        }
        (self.status_note, self.status_held) =
            without_offer(self.status_note.take(), take(&mut self.status_held), about);
    }

    /// Nothing said so far concerns what is open now.
    pub(super) fn clear_notes(&mut self) {
        self.status_note = None;
        self.status_held.clear();
    }

    /// The card is on the screen, in the window in front.
    pub(super) fn note_seen(&mut self) {
        if let Some(toast) = &mut self.status_note {
            toast.seen = true;
            toast.said.get_or_insert(SaidIn::Workspace);
        }
    }

    /// The message for a Settings window in front of this one, unless it was
    /// already shown here, such as about a link in a note. A problem is a card
    /// there too: what failed may have been asked for there. Any other message
    /// is only said, because the card is in sight behind it.
    pub(crate) fn settings_message(&mut self, cx: &Context<Self>) -> Option<AnyElement> {
        let toast = self.status_note.as_mut().filter(|toast| !toast.seen)?;
        toast.said.get_or_insert(SaidIn::Settings);
        let toast = toast.clone();
        Some(if toast.tone == Tone::Problem {
            self.render_message(toast, SaidIn::Settings, cx)
                .into_any_element()
        } else {
            unseen(spoken(&toast, self.status_epoch)).into_any_element()
        })
    }

    /// The card in the workspace.
    pub(super) fn message_card(&self, toast: Toast, cx: &Context<Self>) -> impl IntoElement {
        self.render_message(toast, SaidIn::Workspace, cx)
    }

    /// The card. It never takes the keyboard; a click puts it away, and Escape
    /// does the same for a problem.
    fn render_message(&self, toast: Toast, window: SaidIn, cx: &Context<Self>) -> impl IntoElement {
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
                    .child(div().flex_1().min_w_0().py(px(2.)).child(
                        if toast.said == Some(window) {
                            spoken(&toast, self.status_epoch).into_any_element()
                        } else {
                            div()
                                .id("status-text")
                                .role(Role::Label)
                                .aria_value(toast.message.clone())
                                .child(toast.message.clone())
                                .into_any_element()
                        },
                    ))
                    .when_some(toast.action.clone(), |card, (label, run)| {
                        card.child(
                            Button::new("status-action")
                                .ghost()
                                .small()
                                .debug_selector(|| "status-action".into())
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
    use super::{held, spoken, without_offer, Toast, Tone, Weight, ACTION_TIME};
    use gpui_kit::accesskit::{Live, Node};
    use gpui_kit::{Element as _, Role};
    use std::path::Path;
    use std::rc::Rc;

    fn texts(held: &[Toast]) -> Vec<&str> {
        held.iter().map(|toast| &*toast.message).collect()
    }

    #[test]
    fn a_note_covers_a_problem_without_closing_it() {
        let problem = || Toast::new("Could not save", Tone::Problem);
        let note = || Toast::new("Copied", Tone::Note);
        // A note over an open problem: the problem waits behind it.
        let kept = held(Some(problem()), vec![], &note());
        assert_eq!(texts(&kept), ["Could not save"]);
        // A second note leaves the same problem waiting.
        let kept = held(Some(note()), kept, &note());
        assert_eq!(texts(&kept), ["Could not save"]);
        // A note over a note holds nothing, and a new problem replaces the old.
        assert!(held(Some(note()), vec![], &note()).is_empty());
        let other = Toast::new("Could not open", Tone::Problem);
        assert!(held(Some(problem()), vec![], &other).is_empty());
        assert!(held(Some(note()), kept, &other).is_empty());
    }

    #[test]
    fn a_problem_that_says_less_covers_one_that_says_more() {
        let problem = |message: &'static str, weight| {
            let mut toast = Toast::new(message, Tone::Problem);
            toast.weight = weight;
            toast
        };
        let gone = || problem("No longer shown", Weight::Aside);
        let failed = || problem("Could not open", Weight::Plain);
        let lost = || problem("“one” was not saved", Weight::Unsaved);
        let more = || problem("“two” was not saved", Weight::Unsaved);
        // What says as much or more takes the place of the older one.
        assert!(held(Some(gone()), vec![], &gone()).is_empty());
        assert!(held(Some(gone()), vec![], &failed()).is_empty());
        assert!(held(Some(gone()), vec![failed()], &lost()).is_empty());
        let kept = held(Some(failed()), vec![], &gone());
        assert_eq!(texts(&kept), ["Could not open"]);
        // Words that were not saved wait to be read, each of them once.
        let kept = held(Some(lost()), vec![], &failed());
        assert_eq!(texts(&kept), ["“one” was not saved"]);
        let kept = held(Some(lost()), vec![], &more());
        assert_eq!(texts(&kept), ["“one” was not saved"]);
        assert!(held(Some(gone()), kept, &lost()).is_empty());
    }

    #[test]
    fn an_offer_waits_without_closing_the_problem_under_it() {
        let offer = Toast::new("Settings found", Tone::Offer);
        assert_eq!(offer.shown_for(), None);
        // Writing on puts a note away, and neither an offer nor a problem.
        assert!(Tone::Note.settles());
        assert!(!Tone::Offer.settles() && !Tone::Problem.settles());
        let problem = Toast::new("Could not save", Tone::Problem);
        // The offer is not a problem, so the problem it covers is kept, also
        // when a note covers them both.
        let kept = held(Some(problem), vec![], &offer);
        assert_eq!(texts(&kept), ["Could not save"]);
        let kept = held(Some(offer), kept, &Toast::new("Copied", Tone::Note));
        assert_eq!(texts(&kept), ["Could not save", "Settings found"]);
        // A new problem takes the place of the old one, and not of the offer.
        let kept = held(None, kept, &Toast::new("Could not open", Tone::Problem));
        assert_eq!(texts(&kept), ["Settings found"]);
    }

    #[test]
    fn an_answered_offer_leaves_from_on_top_and_from_under_a_note() {
        let offer = || Some(Toast::new("Settings found", Tone::Offer));
        let note = || Some(Toast::new("Saved", Tone::Note));
        let problem = || Some(Toast::new("Could not save", Tone::Problem));
        let said = |toast: &Option<Toast>| toast.as_ref().map(|toast| toast.message.to_string());
        // On top of a problem: the problem comes back.
        let (shown, held) = without_offer(offer(), problem().into_iter().collect(), None);
        assert_eq!(said(&shown).as_deref(), Some("Could not save"));
        assert!(held.is_empty());
        // Under a note: the note stays, and nothing returns after it.
        let (shown, held) = without_offer(note(), offer().into_iter().collect(), None);
        assert_eq!(said(&shown).as_deref(), Some("Saved"));
        assert!(held.is_empty());
        // With no offer, both cards are as they were.
        let (shown, held) = without_offer(note(), problem().into_iter().collect(), None);
        assert_eq!(said(&shown).as_deref(), Some("Saved"));
        assert_eq!(texts(&held), ["Could not save"]);
        // One about a note waits when the one about the vault is answered.
        let mut draft = Toast::new("Draft kept", Tone::Offer);
        draft.about = Some("Note.md".into());
        let (shown, held) = without_offer(offer(), vec![draft], None);
        assert_eq!(said(&shown).as_deref(), Some("Draft kept"));
        assert!(without_offer(shown, held, Some(Path::new("Note.md")))
            .0
            .is_none());
    }

    #[test]
    fn a_problem_is_said_at_once_and_a_note_waits_its_turn() {
        for (tone, live) in [
            (Tone::Problem, Live::Assertive),
            (Tone::Note, Live::Polite),
            (Tone::Offer, Live::Polite),
        ] {
            let mut node = Node::new(Role::Status);
            spoken(&Toast::new("Text", tone), 1).write_a11y_info(&mut node);
            assert_eq!(node.live(), Some(live), "{tone:?}");
        }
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
