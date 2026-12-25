//! Choosing a date, the same way in every dialog: type it, in words or as
//! digits, or click a day in the month below.
use crate::accessibility::Settled;
use crate::date_phrase;
use crate::schedule_tasks::Choice;
use crate::settings::Language;
use crate::workspace_design::Metrics;
use chrono::{Datelike, Duration, Months, NaiveDate};
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// A day was clicked. Typing does not send this; read `resolve` instead.
pub(crate) struct DayPicked(pub(crate) NaiveDate);

pub(crate) struct DateField {
    input: Entity<InputState>,
    /// The first day of the month on show.
    month: NaiveDate,
    today: NaiveDate,
    language: Language,
    /// What a screen reader calls the field. A dialog has said what it is for.
    name: SharedString,
    weekly_notes: bool,
    /// Someone has typed here, so the day it is read as is said.
    typed: bool,
    /// It was confirmed without a day.
    refused: bool,
    _change: Subscription,
}

impl EventEmitter<DayPicked> for DateField {}

fn month_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.day0()))
}

/// The weeks that cover `month`, Monday first.
fn weeks(month: NaiveDate) -> Vec<[NaiveDate; 7]> {
    let start = month - Duration::days(i64::from(month.weekday().num_days_from_monday()));
    let next = month.checked_add_months(Months::new(1)).unwrap_or(month);
    (0..6)
        .map(|week| std::array::from_fn(|day| start + Duration::days(week * 7 + day as i64)))
        .take_while(|week: &[NaiveDate; 7]| week[0] < next)
        .collect()
}

impl DateField {
    pub(crate) fn new(
        today: NaiveDate,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let example = today.format("%Y-%m-%d");
        let placeholder = match language {
            Language::Norwegian => format!("{example}, neste fredag, om 3 dager…"),
            Language::English => format!("{example}, next friday, in 3 days…"),
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let change = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                (this.typed, this.refused) = (true, false);
                if let Some(date) = this.resolve(cx) {
                    this.month = month_of(date);
                }
                cx.notify();
            }
        });
        Self {
            input,
            month: month_of(today),
            today,
            language,
            name: language.text("Date", "Dato").into(),
            weekly_notes: false,
            typed: false,
            refused: false,
            _change: change,
        }
    }

    /// Week phrases name the weekly note, so the line under the field says
    /// so instead of showing a day.
    pub(crate) fn with_weekly_notes(mut self) -> Self {
        self.weekly_notes = true;
        self
    }

    /// For a field that no dialog stands around.
    pub(crate) fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    pub(crate) fn set_date(
        &mut self,
        date: NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.month = month_of(date);
        self.refused = false;
        self.input.update(cx, |input, cx| {
            input.set_value(date.to_string(), window, cx);
        });
        cx.notify();
    }

    pub(crate) fn focus(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let input = this.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// The handle of the field the date is typed in.
    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The date the field names right now.
    pub(crate) fn resolve(&self, cx: &App) -> Option<NaiveDate> {
        date_phrase::parse(&self.text(cx), self.today)
    }

    pub(crate) fn wanted(language: Language) -> &'static str {
        language.text(
            "Click a day, or write a date such as next friday.",
            "Klikk på en dag, eller skriv en dato, for eksempel neste fredag.",
        )
    }

    /// It was confirmed, and names no day. The line under the field says so.
    pub(crate) fn refuse(&mut self, cx: &mut Context<Self>) {
        crate::dialogs::count_refusal(cx);
        self.refused = true;
        cx.notify();
    }

    /// What the typed text means, in words.
    fn reading(&self, cx: &App) -> Option<(String, bool)> {
        let text = self.text(cx);
        let norwegian = self.language == Language::Norwegian;
        let week = self
            .weekly_notes
            .then(|| date_phrase::week_offset(&text))
            .flatten();
        if let Some(offset) = week {
            let choice = if offset == 0 {
                Choice::ThisWeek
            } else {
                Choice::NextWeek
            };
            return Some((
                format!(
                    "{} · {}",
                    choice.label(norwegian),
                    self.language.text("weekly note", "ukenotat")
                ),
                true,
            ));
        }
        if let Some(date) = self.resolve(cx) {
            return Some((date_phrase::label(date, norwegian), true));
        }
        let problem = match text.trim().is_empty() {
            true if !self.refused => return None,
            true => Self::wanted(self.language),
            false => {
                (self.language).text("Not a date I can read", "Kan ikke lese dette som en dato")
            }
        };
        Some((problem.to_owned(), false))
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let moved = if forward {
            self.month.checked_add_months(Months::new(1))
        } else {
            self.month.checked_sub_months(Months::new(1))
        };
        self.month = moved.unwrap_or(self.month);
        cx.notify();
    }
}

impl Render for DateField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui = Metrics::get(cx);
        let theme = cx.theme().colors;
        let radius = cx.theme().radius;
        let language = self.language;
        let norwegian = language == Language::Norwegian;
        let (today, month) = (self.today, self.month);
        let selected = self.resolve(cx);
        let (reading, readable) = self.reading(cx).unwrap_or_default();
        let step = |id: &'static str, icon, label, forward| {
            ui.tool(id, icon, label)
                .ghost()
                .xsmall()
                .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
        };
        let cell = || {
            div()
                .flex_1()
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ui.label)
        };
        let day = |date: NaiveDate| {
            let picked = selected == Some(date);
            cell()
                .id(("date-field-day", date.num_days_from_ce() as usize))
                .role(Role::Button)
                .aria_label(date_phrase::label(date, norwegian))
                .aria_selected(picked)
                .rounded(radius)
                .cursor_pointer()
                .map(|cell| {
                    if picked {
                        cell.bg(theme.primary)
                            .text_color(theme.primary_foreground)
                            .font_semibold()
                    } else {
                        cell.hover(|cell| cell.bg(theme.muted))
                            .text_color(if date == today {
                                theme.primary
                            } else if date.month() == month.month() {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .when(date == today, |cell| cell.font_semibold())
                    }
                })
                .child(date.day().to_string())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_date(date, window, cx);
                    cx.emit(DayPicked(date));
                }))
        };
        v_flex()
            .w_full()
            .gap_2()
            .child(Input::new(&self.input).aria_label(self.name.clone()))
            .child(div().min_h(px(16.)).map(|line| {
                match self.refused {
                    true => line.child(crate::dialogs::refusal("date-field-refused", reading, cx)),
                    false => line
                        .text_size(ui.label)
                        .text_color(if readable {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .when(self.typed, |line| {
                            line.child(Settled::new("date-field-reading", reading.clone()))
                        })
                        .child(reading),
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(
                        div()
                            .text_size(ui.label + px(1.))
                            .font_medium()
                            .child(date_phrase::calendar_month(month, language)),
                    )
                    .child(
                        h_flex()
                            .gap_0p5()
                            .child(step(
                                "date-field-previous",
                                IconName::ChevronLeft,
                                language.text("Previous month", "Forrige måned"),
                                false,
                            ))
                            .child(step(
                                "date-field-next",
                                IconName::ChevronRight,
                                language.text("Next month", "Neste måned"),
                                true,
                            )),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .child(
                        h_flex().w_full().children(
                            date_phrase::calendar_weekdays(language)
                                .into_iter()
                                .map(|name| {
                                    cell()
                                        .text_size(ui.caption)
                                        .text_color(theme.muted_foreground)
                                        .child(name)
                                }),
                        ),
                    )
                    .children(
                        weeks(month)
                            .into_iter()
                            .map(|week| h_flex().w_full().children(week.map(day))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the GPUI glob import there shadows `#[test]`.
    use super::{month_of, weeks};
    use chrono::{Datelike, NaiveDate, Weekday};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn a_month_shows_whole_weeks_from_monday_and_nothing_more() {
        // December 2026 starts on a Tuesday and needs five weeks.
        let december = weeks(month_of(d(2026, 12, 17)));
        assert_eq!(december.len(), 5);
        assert_eq!(december[0][0], d(2026, 11, 30));
        assert_eq!(december[4][6], d(2027, 1, 3));
        // February 2027 fits four weeks exactly, August 2026 needs six.
        assert_eq!(weeks(d(2027, 2, 1)).len(), 4);
        assert_eq!(weeks(d(2026, 8, 1)).len(), 6);
        assert!(december
            .iter()
            .all(|week| week[0].weekday() == Weekday::Mon));
    }
}
