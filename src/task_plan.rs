//! A plan belongs to one open Markdown checkbox. Recurrence advances its
//! date in place, so a file move or a second index pass cannot create a copy.
use crate::{daily_carryover::split_block_anchor, properties::open_task_lines};
use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    High,
    #[default]
    Normal,
    Low,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Once,
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub due: NaiveDate,
    pub priority: Priority,
    pub repeat: Repeat,
    pub reminder: Option<NaiveTime>,
}

impl Plan {
    /// Exact, portable dates and wall times. Unknown or duplicate options
    /// leave the whole suffix as ordinary Markdown.
    pub fn parse(fields: &str) -> Option<Self> {
        let mut parts = fields.split_ascii_whitespace();
        let date = parts.next()?;
        let due = parse_date(date)?;
        let mut priority = Priority::Normal;
        let mut repeat = Repeat::Once;
        let mut reminder = None;
        for field in parts {
            match field {
                "high" if priority == Priority::Normal => priority = Priority::High,
                "low" if priority == Priority::Normal => priority = Priority::Low,
                "daily" if repeat == Repeat::Once => repeat = Repeat::Daily,
                "weekly" if repeat == Repeat::Once => repeat = Repeat::Weekly,
                "monthly" if repeat == Repeat::Once => repeat = Repeat::Monthly,
                _ if reminder.is_none() => reminder = Some(parse_time(field)?),
                _ => return None,
            }
        }
        Some(Self {
            due,
            priority,
            repeat,
            reminder,
        })
    }

    pub fn suffix(self) -> String {
        let mut fields = self.due.to_string();
        fields.push_str(match self.priority {
            Priority::High => " high",
            Priority::Normal => "",
            Priority::Low => " low",
        });
        fields.push_str(match self.repeat {
            Repeat::Daily => " daily",
            Repeat::Weekly => " weekly",
            Repeat::Monthly => " monthly",
            Repeat::Once => "",
        });
        if let Some(time) = self.reminder {
            fields.push_str(&time.format(" %H:%M").to_string());
        }
        format!("@due({fields})")
    }

    pub fn reminding(self, now: NaiveDateTime) -> bool {
        self.reminder
            .is_some_and(|time| self.due.and_time(time) <= now)
    }

    /// Skip missed occurrences, keeping the original weekday. Monthly dates
    /// clamp to the last available day in the destination month.
    fn next(self, today: NaiveDate) -> Option<NaiveDate> {
        let after = today.max(self.due);
        let next = match self.repeat {
            Repeat::Once => return None,
            Repeat::Daily => after.succ_opt()?,
            Repeat::Weekly => {
                let weeks = (after - self.due).num_weeks() as u64 + 1;
                self.due.checked_add_days(Days::new(weeks * 7))?
            }
            Repeat::Monthly => {
                let months = ((after.year() - self.due.year()) * 12 + after.month() as i32
                    - self.due.month() as i32) as u32;
                let candidate = self.due.checked_add_months(Months::new(months))?;
                if candidate > after {
                    candidate
                } else {
                    self.due.checked_add_months(Months::new(months + 1))?
                }
            }
        };
        (next.year() <= 9999).then_some(next)
    }
}

pub fn parse_date(date: &str) -> Option<NaiveDate> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    (date.len() == 10 && parsed.year() > 0 && date == parsed.to_string()).then_some(parsed)
}

pub fn parse_time(time: &str) -> Option<NaiveTime> {
    let parsed = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    (time.len() == 5 && time == parsed.format("%H:%M").to_string()).then_some(parsed)
}

/// Returns the title and a recognized suffix. A final block anchor belongs
/// to the source line and is never part of the editable plan.
pub fn split(text: &str) -> (&str, Option<Plan>) {
    let (head, _) = split_block_anchor(text);
    if let Some((before, rest)) = head.trim_end().rsplit_once("@due(") {
        if before.is_empty() || before.ends_with(' ') {
            if let Some(plan) = rest.strip_suffix(')').and_then(Plan::parse) {
                return (before.trim_end(), Some(plan));
            }
        }
    }
    (head, None)
}

pub fn reminder_count(tasks: &[crate::properties::VaultTask], now: NaiveDateTime) -> usize {
    tasks
        .iter()
        .filter(|task| {
            task.text.contains("@due(")
                && split(&task.text).1.is_some_and(|plan| plan.reminding(now))
        })
        .count()
}

pub fn matches_task(note: &str, line: usize, expected: &str) -> bool {
    open_task_lines(note)
        .iter()
        .any(|(n, text)| *n == line && text == expected)
}

/// A single editor replacement for both adding and removing a plan. Match
/// the current checkbox before using offsets from a previously rendered row.
pub fn plan_edit(
    note: &str,
    line: usize,
    expected: &str,
    plan: Option<Plan>,
) -> Option<(Range<usize>, String)> {
    if !matches_task(note, line, expected) {
        return None;
    }
    let offset = note
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum::<usize>();
    let row = note[offset..].lines().next()?.trim_end();
    let (head, _) = split_block_anchor(row);
    let (title, _) = split(row);
    let replacement = plan.map_or_else(String::new, |p| format!(" {}", p.suffix()));
    Some((offset + title.len()..offset + head.len(), replacement))
}

type DateEdit = (Range<usize>, String);

/// An overflowing rule cannot be advanced. Leave it open until the user
/// changes the rule instead of silently completing the entire series.
pub fn recurrence_edit(note: &str, line: usize, today: NaiveDate) -> Result<Option<DateEdit>, ()> {
    let mut offset = 0;
    for (index, row) in note.split_inclusive('\n').enumerate() {
        if index + 1 == line {
            let Some(plan) = split(row.trim_end()).1.filter(|p| p.repeat != Repeat::Once) else {
                return Ok(None);
            };
            if !open_task_lines(note).iter().any(|(n, _)| *n == line) {
                return Ok(None);
            }
            let fields = row.rsplit_once("@due(").ok_or(())?.1;
            let start = offset + row.len() - fields.trim_start().len();
            let next = plan.next(today).ok_or(())?;
            return Ok(Some((start..start + 10, next.to_string())));
        }
        offset += row.len();
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Today,
    Overdue,
    Upcoming,
    Reminders,
    All,
}

impl Filter {
    pub fn includes(self, plan: Option<Plan>, now: NaiveDateTime) -> bool {
        match self {
            Self::Today => plan.is_some_and(|p| p.due == now.date()),
            Self::Overdue => plan.is_some_and(|p| p.due < now.date()),
            Self::Upcoming => plan.is_some_and(|p| p.due > now.date()),
            Self::Reminders => plan.is_some_and(|p| p.reminding(now)),
            Self::All => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{daily_carryover, properties::VaultTask, schedule_tasks};
    use std::path::Path;

    fn date(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn now(date_str: &str, time: &str) -> NaiveDateTime {
        date(date_str).and_time(parse_time(time).unwrap())
    }

    fn index(note: &str, path: &str) -> Vec<VaultTask> {
        open_task_lines(note)
            .into_iter()
            .map(|(line, text)| VaultTask {
                path: path.into(),
                line,
                text,
            })
            .collect()
    }

    #[test]
    fn only_exact_suffixes_on_open_tasks_have_plans() {
        let note = "---\nitems:\n  - [ ] metadata @due(2026-12-31)\n---\n- [x] done\n~~~\n- [ ] code\n~~~\n%%\n- [ ] comment\n%%\n* [ ] plain\n+ [ ] x @due(2026-12-31 low monthly 07:05) ^id\n";
        let tasks = open_task_lines(note);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0], (12, "plain".into()));
        assert!(Filter::All.includes(None, now("2026-12-31", "12:00")));
        let (title, plan) = split(&tasks[1].1);
        assert_eq!(title, "x");
        assert_eq!(plan.unwrap().suffix(), "@due(2026-12-31 low monthly 07:05)");
        for literal in [
            "@due(2026-02-29)",
            "@due(2026-1-1)",
            "@due(0000-01-01)",
            "@due(2026-01-01 daily weekly)",
            "@due(2026-01-01 24:00)",
            "a@due(2026-01-01)",
            "`@due(2026-01-01)`",
            "@due(2026-01-01 unknown)",
            "@due(2026-01-01) example",
        ] {
            assert_eq!(split(literal), (literal, None));
        }
    }

    #[test]
    fn local_midnight_and_missed_reminder_follow_the_open_occurrence() {
        let p = Plan::parse("2027-01-01 00:03");
        let before = now("2026-12-31", "23:59");
        let midnight = now("2027-01-01", "00:00");
        let later = now("2027-01-02", "10:00");
        assert!(Filter::Upcoming.includes(p, before));
        assert!(!Filter::Today.includes(p, before));
        assert!(Filter::Today.includes(p, midnight));
        assert!(!Filter::Reminders.includes(p, midnight));
        assert!(Filter::Reminders.includes(p, now("2027-01-01", "00:03")));
        assert!(Filter::Reminders.includes(p, later));
        assert!(Filter::Overdue.includes(p, later));
        assert!(!Filter::Today.includes(p, later));
        assert!(!Filter::Reminders.includes(Plan::parse("2027-01-01"), later));
    }

    #[test]
    fn repeated_dates_skip_missed_days_and_handle_month_ends() {
        for (fields, today, next) in [
            ("2024-02-28 daily", "2024-02-28", "2024-02-29"),
            ("2026-12-31 daily", "2026-12-01", "2027-01-01"),
            ("2026-12-31 weekly", "2027-01-15", "2027-01-21"),
            ("2024-01-31 monthly", "2024-01-31", "2024-02-29"),
            ("2024-01-31 monthly", "2024-02-29", "2024-03-31"),
            ("2025-12-31 monthly", "2026-02-01", "2026-02-28"),
        ] {
            assert_eq!(
                Plan::parse(fields).unwrap().next(date(today)),
                Some(date(next))
            );
        }
        assert!(recurrence_edit("- [ ] x @due(9999-12-31 daily)", 1, date("9999-12-31")).is_err());
        assert!(
            recurrence_edit("- [ ] x @due(2026-12-31)", 1, date("2026-12-31"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn edit_and_undo_preserve_bytes_and_refuse_a_stale_target() {
        let original = "# Ø\r\n  * [ ] Æ [[Ada]] ^call  \r\nend";
        let mut source = original.to_owned();
        let task = &open_task_lines(&source)[0].1;
        let plan = Plan::parse("2026-12-31 high weekly 08:00");
        let (range, edit) = plan_edit(&source, 2, task, plan).unwrap();
        source.replace_range(range, &edit);
        assert_eq!(
            source,
            "# Ø\r\n  * [ ] Æ [[Ada]] @due(2026-12-31 high weekly 08:00) ^call  \r\nend"
        );
        assert!(plan_edit(&source, 2, task, plan).is_none());
        let task = &open_task_lines(&source)[0].1;
        assert!(plan_edit(&source.replace("Ada", "Lisa"), 2, task, None).is_none());
        assert!(plan_edit(&format!("\n{source}"), 2, task, None).is_none());
        let before = source.clone();
        let (range, replacement) = recurrence_edit(&source, 2, date("2026-12-31"))
            .unwrap()
            .unwrap();
        source.replace_range(range.clone(), &replacement);
        assert_eq!(source, before.replace("2026-12-31", "2027-01-07"));
        assert_eq!(open_task_lines(&source).len(), 1);
        source.replace_range(range.clone(), &before[range]);
        assert_eq!(source, before);
        let (range, clear) = plan_edit(&source, 2, task, None).unwrap();
        source.replace_range(range, &clear);
        assert_eq!(source, original);
    }

    #[test]
    fn schedule_carry_reopen_rename_and_external_edits_leave_one_reminder() {
        let mut note = "- [ ] [Call](ada.md) @due(2026-12-31 daily 09:00) ^a\n".to_owned();
        let clock = now("2026-12-31", "09:01");
        for scheduled in [true, false] {
            let tasks = daily_carryover::open_tasks(&note);
            let prepared = daily_carryover::prepare_task(
                &note,
                tasks[0].0,
                Path::new("/v/a.md"),
                Path::new("/v/b.md"),
                Path::new("/v"),
            )
            .unwrap();
            let lines = [daily_carryover::carried_line(&prepared.text, "a")];
            let previous = daily_carryover::mark_migrated(&note, &tasks, "b").unwrap();
            assert!(open_task_lines(&previous).is_empty());
            note = if scheduled {
                schedule_tasks::insert_scheduled("", &lines, false)
            } else {
                daily_carryover::insert_carried("", &lines, false)
            };
            for path in ["Daily.md", "Daily.md", "Moved.md"] {
                assert_eq!(reminder_count(&index(&note, path), clock), 1);
            }
        }
        assert_eq!(
            reminder_count(&index(&note.replace("09:00", "10:00"), "Moved.md"), clock),
            0
        );
        assert_eq!(
            reminder_count(&index(&note.replace("[ ]", "[x]"), "Moved.md"), clock),
            0
        );
        let line = open_task_lines(&note)[0].0;
        let (range, next) = recurrence_edit(&note, line, clock.date()).unwrap().unwrap();
        note.replace_range(range, &next);
        assert_eq!(reminder_count(&index(&note, "Moved.md"), clock), 0);
        assert_eq!(
            reminder_count(&index(&note, "Moved.md"), now("2027-01-01", "09:00")),
            1
        );
    }
}
