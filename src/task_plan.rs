//! A plan belongs to one open Markdown checkbox. Recurrence advances its
//! date in place, so a file move or a second index pass cannot create a copy.
//!
//! A plan is written as `@due(...)`, or read from the fields the Tasks plugin
//! for Obsidian keeps at the end of a line, in its emoji notation or as
//! Dataview fields. An edit answers in the notation the line already uses.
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
    if let Some((title, plan)) = native(head) {
        return (title, Some(plan));
    }
    if let Some(fields) = Fields::read(head) {
        if let Some(plan) = fields.plan() {
            return (&head[..fields.title], Some(plan));
        }
    }
    (head, None)
}

fn native(head: &str) -> Option<(&str, Plan)> {
    let (before, rest) = head.trim_end().rsplit_once("@due(")?;
    if !before.is_empty() && !before.ends_with(' ') {
        return None;
    }
    let plan = rest.strip_suffix(')').and_then(Plan::parse)?;
    Some((before.trim_end(), plan))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notation {
    /// `📅 2026-12-31 ⏫ 🔁 every week`
    Emoji,
    /// `[due:: 2026-12-31]  [priority:: high]`
    Dataview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Due(NaiveDate),
    Scheduled(NaiveDate),
    Start(NaiveDate),
    Priority(Priority),
    /// `None` is a rule this app cannot move to its next day.
    Repeat(Option<Repeat>),
    /// The Reminder plugin writes the day as well. A Dataview field has
    /// only the time.
    Reminder(Option<NaiveDate>, Option<NaiveTime>),
    Done,
    /// Read and kept: the day a task was made, its id, a tag.
    Other,
}

struct Field<'a> {
    key: Key,
    /// Where the space before the field starts in the line.
    start: usize,
    lead: &'a str,
    text: &'a str,
    /// The value inside `text`.
    value: Range<usize>,
}

impl Field<'_> {
    fn with(&self, value: &str) -> String {
        let (before, after) = (&self.text[..self.value.start], &self.text[self.value.end..]);
        format!("{before}{value}{after}")
    }
}

/// The run of fields that ends a task line. The Tasks plugin reads from the
/// end of the line and stops at the first word it does not know, so nothing
/// before such a word is a field.
struct Fields<'a> {
    notation: Notation,
    /// The length of the text before the fields.
    title: usize,
    items: Vec<Field<'a>>,
}

/// What a sign of the Tasks plugin is followed by.
#[derive(Clone, Copy)]
enum Sign {
    Due,
    Scheduled,
    Start,
    Done,
    Day,
    Reminder,
    Repeat,
    Priority(Priority),
    Word,
}

fn sign(c: char) -> Option<Sign> {
    Some(match c {
        '📅' | '📆' | '🗓' => Sign::Due,
        '⏳' | '⌛' => Sign::Scheduled,
        '🛫' => Sign::Start,
        '✅' => Sign::Done,
        '➕' | '❌' => Sign::Day,
        '⏰' => Sign::Reminder,
        '🔁' => Sign::Repeat,
        // Three levels here: all that is above normal is high.
        '🔺' | '⏫' | '🔼' => Sign::Priority(Priority::High),
        '🔽' | '⏬' => Sign::Priority(Priority::Low),
        '🆔' | '⛔' | '🏁' => Sign::Word,
        _ => return None,
    })
}

/// `every day`, `every week` and `every month` move in place. Any other
/// rule is kept as written.
fn rule(value: &str) -> Option<Option<Repeat>> {
    let rule = value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    Some(match rule.as_str() {
        "every day" => Some(Repeat::Daily),
        "every week" => Some(Repeat::Weekly),
        "every month" => Some(Repeat::Monthly),
        _ if rule.starts_with("every ") => None,
        _ => return None,
    })
}

type Found = (Key, usize, Range<usize>);

/// The field `rest` starts with: what it says, its length and its value.
fn emoji_field(rest: &str) -> Option<Found> {
    let first = rest.chars().next()?;
    let kind = sign(first)?;
    let mut used = first.len_utf8();
    if rest[used..].starts_with('\u{fe0f}') {
        used += '\u{fe0f}'.len_utf8();
    }
    let body = &rest[used..];
    let stop = body
        .char_indices()
        .find(|&(at, c)| {
            sign(c).is_some() || (c == '#' && body[..at].ends_with(char::is_whitespace))
        })
        .map_or(body.len(), |(at, _)| at);
    let raw = &body[..stop];
    let value = raw.trim();
    let at = used + raw.len() - raw.trim_start().len();
    let key = match kind {
        Sign::Due => Key::Due(parse_date(value)?),
        Sign::Scheduled => Key::Scheduled(parse_date(value)?),
        Sign::Start => Key::Start(parse_date(value)?),
        Sign::Done => parse_date(value).map(|_| Key::Done)?,
        Sign::Day => parse_date(value).map(|_| Key::Other)?,
        Sign::Reminder => match value.split_once(' ') {
            Some((day, time)) => {
                Key::Reminder(Some(parse_date(day)?), Some(parse_time(time.trim())?))
            }
            None => Key::Reminder(Some(parse_date(value)?), None),
        },
        Sign::Repeat => Key::Repeat(rule(value)?),
        Sign::Priority(priority) if value.is_empty() => Key::Priority(priority),
        // An id, the ids a task waits for, or what to do when it is done.
        Sign::Word
            if !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ',')) =>
        {
            Key::Other
        }
        _ => return None,
    };
    if value.is_empty() {
        return Some((key, used, used..used));
    }
    Some((key, at + value.len(), at..at + value.len()))
}

fn dataview_field(rest: &str) -> Option<Found> {
    let close = match rest.chars().next()? {
        '[' => ']',
        '(' => ')',
        _ => return None,
    };
    let end = rest.find(close)?;
    let (name, raw) = rest[1..end].split_once("::")?;
    let value = raw.trim();
    let at = 1 + name.len() + 2 + raw.len() - raw.trim_start().len();
    let key = match name.trim() {
        "due" => Key::Due(parse_date(value)?),
        "scheduled" => Key::Scheduled(parse_date(value)?),
        "start" => Key::Start(parse_date(value)?),
        "completion" => parse_date(value).map(|_| Key::Done)?,
        "created" | "cancelled" => parse_date(value).map(|_| Key::Other)?,
        "priority" => Key::Priority(match value {
            "highest" | "high" | "medium" => Priority::High,
            "low" | "lowest" => Priority::Low,
            _ => return None,
        }),
        "repeat" => Key::Repeat(rule(value)?),
        "reminder" => Key::Reminder(None, Some(parse_time(value)?)),
        "id" | "dependsOn" | "onCompletion" if !value.is_empty() => Key::Other,
        _ => return None,
    };
    Some((key, end + 1, at..at + value.len()))
}

impl<'a> Fields<'a> {
    fn read(head: &'a str) -> Option<Self> {
        let head = head.trim_end();
        for notation in [Notation::Emoji, Notation::Dataview] {
            for (at, c) in head.char_indices() {
                let opens = match notation {
                    Notation::Emoji => sign(c).is_some(),
                    Notation::Dataview => {
                        matches!(c, '[' | '(')
                            && (at == 0 || head[..at].ends_with(char::is_whitespace))
                    }
                };
                if !opens {
                    continue;
                }
                let title = head[..at].trim_end().len();
                if let Some(items) = Self::run(head, title, notation) {
                    return Some(Self {
                        notation,
                        title,
                        items,
                    });
                }
            }
        }
        None
    }

    /// Every word from `from` to the end of the line, when all are fields.
    fn run(head: &'a str, from: usize, notation: Notation) -> Option<Vec<Field<'a>>> {
        let mut items = Vec::new();
        let mut at = from;
        loop {
            let rest = &head[at..];
            let commas = notation == Notation::Dataview && !items.is_empty();
            let body = rest.trim_start_matches(|c: char| c.is_whitespace() || (commas && c == ','));
            if body.is_empty() {
                break;
            }
            let lead = &rest[..rest.len() - body.len()];
            let (key, len, value) = if body.starts_with('#') && !items.is_empty() {
                let len = body.find(char::is_whitespace).unwrap_or(body.len());
                (Key::Other, len, len..len)
            } else if notation == Notation::Emoji {
                emoji_field(body)?
            } else {
                dataview_field(body)?
            };
            items.push(Field {
                key,
                start: at,
                lead,
                text: &body[..len],
                value,
            });
            at += lead.len() + len;
        }
        Some(items)
    }

    /// The date the plan follows: due, else scheduled, else start.
    fn anchor(&self) -> Option<usize> {
        let first = |wanted: fn(&Key) -> bool| self.items.iter().position(|f| wanted(&f.key));
        first(|key| matches!(key, Key::Due(_)))
            .or_else(|| first(|key| matches!(key, Key::Scheduled(_))))
            .or_else(|| first(|key| matches!(key, Key::Start(_))))
    }

    fn plan(&self) -> Option<Plan> {
        let due = match self.items[self.anchor()?].key {
            Key::Due(day) | Key::Scheduled(day) | Key::Start(day) => day,
            _ => return None,
        };
        let mut plan = Plan {
            due,
            priority: Priority::Normal,
            repeat: Repeat::Once,
            reminder: None,
        };
        let (mut priority, mut repeat) = (false, false);
        for field in &self.items {
            match field.key {
                Key::Priority(written) => {
                    if !std::mem::replace(&mut priority, true) {
                        plan.priority = written;
                    }
                }
                Key::Repeat(written) => {
                    if !std::mem::replace(&mut repeat, true) {
                        plan.repeat = written.unwrap_or_default();
                    }
                }
                // A reminder for another day is the Reminder plugin's own.
                Key::Reminder(day, Some(time))
                    if plan.reminder.is_none() && day.is_none_or(|day| day == due) =>
                {
                    plan.reminder = Some(time)
                }
                _ => {}
            }
        }
        Some(plan)
    }

    /// The rule of a planned task that repeats in a way this app cannot move.
    fn stuck_rule(&self) -> Option<&'a str> {
        self.plan()?;
        let field = self
            .items
            .iter()
            .find(|field| matches!(field.key, Key::Repeat(_)))?;
        let text: &'a str = field.text;
        (field.key == Key::Repeat(None)).then(|| &text[field.value.clone()])
    }

    fn field(&self, sign: char, name: &str, value: &str) -> String {
        match self.notation {
            Notation::Emoji => format!("{sign} {value}"),
            Notation::Dataview => format!("[{name}:: {value}]"),
        }
    }

    fn priority(&self, priority: Priority) -> Option<String> {
        let (sign, word) = match priority {
            Priority::High => ('⏫', "high"),
            Priority::Low => ('🔽', "low"),
            Priority::Normal => return None,
        };
        Some(match self.notation {
            Notation::Emoji => sign.to_string(),
            Notation::Dataview => format!("[priority:: {word}]"),
        })
    }

    fn repeat(&self, repeat: Repeat) -> Option<String> {
        let rule = match repeat {
            Repeat::Daily => "every day",
            Repeat::Weekly => "every week",
            Repeat::Monthly => "every month",
            Repeat::Once => return None,
        };
        Some(self.field('🔁', "repeat", rule))
    }

    fn reminder(&self, due: NaiveDate, time: NaiveTime) -> String {
        let time = time.format("%H:%M");
        match self.notation {
            Notation::Emoji => format!("{due} {time}"),
            Notation::Dataview => time.to_string(),
        }
    }

    /// The space a new field is set off with. Tasks writes two before a
    /// Dataview field.
    fn gap(&self) -> &'static str {
        match self.notation {
            Notation::Emoji => " ",
            Notation::Dataview => "  ",
        }
    }

    /// The fields again for `plan`. What a plan does not cover stays as
    /// written and in its place. The other dates of a repeating task move
    /// `moved` days with it.
    fn write(&self, plan: Option<Plan>, moved: u64) -> String {
        let old = self.plan();
        let anchor = self.anchor();
        let mut out = String::new();
        let (mut priority, mut repeat, mut reminder) = (false, false, false);
        // A reminder for another day is the Reminder plugin's own.
        let own_reminder = |day: Option<NaiveDate>, time: Option<NaiveTime>| {
            time.is_some() && day.is_none_or(|day| old.is_some_and(|old| old.due == day))
        };
        for (index, field) in self.items.iter().enumerate() {
            let kept = || Some(field.text.to_string());
            let text = match (field.key, plan) {
                (Key::Done | Key::Other, _) => kept(),
                // Without a plan the date it followed goes, and its priority,
                // rule and reminder with it. Another date, a rule this app
                // cannot move and a reminder for another day were never the
                // plan's, and stay.
                (Key::Due(_) | Key::Scheduled(_) | Key::Start(_), None)
                    if Some(index) != anchor =>
                {
                    kept()
                }
                (Key::Repeat(None), None) => kept(),
                (Key::Reminder(day, time), None) if !own_reminder(day, time) => kept(),
                (_, None) => None,
                (Key::Due(day) | Key::Scheduled(day) | Key::Start(day), Some(plan)) => {
                    let day = if Some(index) == anchor {
                        plan.due
                    } else {
                        day.checked_add_days(Days::new(moved)).unwrap_or(day)
                    };
                    Some(field.with(&day.to_string()))
                }
                (Key::Priority(written), Some(plan)) => {
                    if std::mem::replace(&mut priority, true) {
                        None
                    } else if written == plan.priority
                        || (old.is_none() && plan.priority == Priority::Normal)
                    {
                        kept()
                    } else {
                        self.priority(plan.priority)
                    }
                }
                (Key::Repeat(written), Some(plan)) => {
                    if std::mem::replace(&mut repeat, true) {
                        None
                    } else if written.unwrap_or_default() == plan.repeat
                        || (old.is_none() && plan.repeat == Repeat::Once)
                    {
                        kept()
                    } else {
                        self.repeat(plan.repeat)
                    }
                }
                (Key::Reminder(day, time), Some(plan)) => {
                    let ours = own_reminder(day, time);
                    match plan.reminder {
                        _ if std::mem::replace(&mut reminder, true) => None,
                        Some(time) => Some(field.with(&self.reminder(plan.due, time))),
                        None if ours => None,
                        None => kept(),
                    }
                }
            };
            if let Some(text) = text {
                out.push_str(if field.lead.is_empty() && index > 0 {
                    " "
                } else {
                    field.lead
                });
                out.push_str(&text);
            }
        }
        let Some(plan) = plan else {
            return out;
        };
        let gap = self.gap();
        if !priority {
            if let Some(text) = self.priority(plan.priority) {
                out.push_str(&format!("{gap}{text}"));
            }
        }
        if !repeat {
            if let Some(text) = self.repeat(plan.repeat) {
                out.push_str(&format!("{gap}{text}"));
            }
        }
        if anchor.is_none() {
            out.push_str(&format!(
                "{gap}{}",
                self.field('📅', "due", &plan.due.to_string())
            ));
        }
        // Tasks stops reading at a reminder, so it goes before its fields.
        if let (false, Some(time)) = (reminder, plan.reminder) {
            let value = self.reminder(plan.due, time);
            out.insert_str(0, &format!("{gap}{}", self.field('⏰', "reminder", &value)));
        }
        out
    }
}

/// The notation the planned tasks of a note use, when it is not `@due(...)`.
fn note_notation(note: &str) -> Option<Notation> {
    open_task_lines(note)
        .iter()
        .find_map(|(_, text)| {
            let (head, _) = split_block_anchor(text);
            if native(head).is_some() {
                return Some(None);
            }
            let fields = Fields::read(head)?;
            fields.plan().map(|_| Some(fields.notation))
        })
        .flatten()
}

/// Whether the line keeps Tasks or Dataview fields, which a tick has to
/// read: a repeating task moves on, and the day it was done is written.
pub fn tasks_format(text: &str) -> bool {
    let (head, _) = split_block_anchor(text.trim_end());
    native(head).is_none() && Fields::read(head).is_some()
}

/// The rule of a task that repeats in a way this app cannot move to its
/// next day, such as `every 2 weeks`. Such a task stays open.
pub fn unsupported_rule(text: &str) -> Option<&str> {
    let (head, _) = split_block_anchor(text.trim_end());
    if native(head).is_some() {
        return None;
    }
    Fields::read(head)?.stuck_rule()
}

pub fn reminder_count(tasks: &[crate::properties::VaultTask], now: NaiveDateTime) -> usize {
    tasks
        .iter()
        .filter(|task| task.plan.is_some_and(|plan| plan.reminding(now)))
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
    if native(head).is_none() {
        let fields = Fields::read(head)
            .filter(|fields| plan.is_some() || fields.plan().is_some())
            // A line without fields takes the notation of the note's tasks.
            .or_else(|| {
                let notation = plan.and(note_notation(note))?;
                Some(Fields {
                    notation,
                    title: head.trim_end().len(),
                    items: Vec::new(),
                })
            });
        if let Some(fields) = fields {
            let range = offset + fields.title..offset + head.len();
            return Some((range, fields.write(plan, 0)));
        }
    }
    let (title, _) = split(row);
    let replacement = plan.map_or_else(String::new, |p| format!(" {}", p.suffix()));
    Some((offset + title.len()..offset + head.len(), replacement))
}

type DateEdit = (Range<usize>, String);

/// A rule that overflows, or one this app does not know, cannot be
/// advanced. Leave the task open until the user changes the rule instead of
/// silently completing the entire series.
pub fn recurrence_edit(note: &str, line: usize, today: NaiveDate) -> Result<Option<DateEdit>, ()> {
    let mut offset = 0;
    for (index, row) in note.split_inclusive('\n').enumerate() {
        if index + 1 == line {
            let (head, _) = split_block_anchor(row.trim_end());
            let written = native(head).map(|(_, plan)| plan);
            let fields = Fields::read(head).filter(|_| written.is_none());
            let stuck = fields.as_ref().is_some_and(|f| f.stuck_rule().is_some());
            let plan = written.or_else(|| fields.as_ref().and_then(|fields| fields.plan()));
            let Some(plan) = plan.filter(|plan| stuck || plan.repeat != Repeat::Once) else {
                return Ok(None);
            };
            if !open_task_lines(note).iter().any(|(n, _)| *n == line) {
                return Ok(None);
            }
            if stuck {
                return Err(());
            }
            let next = plan.next(today).ok_or(())?;
            let Some(fields) = fields else {
                let fields = row.rsplit_once("@due(").ok_or(())?.1;
                let start = offset + row.len() - fields.trim_start().len();
                return Ok(Some((start..start + 10, next.to_string())));
            };
            let moved = (next - plan.due).num_days().max(0) as u64;
            let plan = Plan { due: next, ..plan };
            let range = offset + fields.title..offset + head.len();
            return Ok(Some((range, fields.write(Some(plan), moved))));
        }
        offset += row.len();
    }
    Ok(None)
}

/// Tasks and Dataview lines record the day a task was done. Adds that day
/// to `row`, or takes it away again when the box is unticked.
fn done_edit(row: &str, done: Option<NaiveDate>) -> Option<DateEdit> {
    let (head, _) = split_block_anchor(row.trim_end());
    if native(head).is_some() {
        return None;
    }
    let fields = Fields::read(head)?;
    let stamp = fields.items.iter().find(|field| field.key == Key::Done);
    match (done, stamp) {
        (Some(day), None) => {
            let field = fields.field('✅', "completion", &day.to_string());
            let at = head.trim_end().len();
            Some((at..at, format!("{}{field}", fields.gap())))
        }
        (Some(day), Some(field)) => {
            let at = field.start + field.lead.len();
            Some((at..at + field.text.len(), field.with(&day.to_string())))
        }
        (None, Some(field)) => {
            let end = field.start + field.lead.len() + field.text.len();
            Some((field.start..end, String::new()))
        }
        (None, None) => None,
    }
}

/// One edit that ticks or unticks the box whose mark is at byte `mark` of
/// `row`. A line in Tasks or Dataview notation also gains or loses the day
/// it was done.
pub fn tick_edit(row: &str, mark: usize, done: Option<NaiveDate>) -> DateEdit {
    let next = if done.is_some() { "x" } else { " " };
    match done_edit(row, done) {
        Some((stamp, text)) if stamp.start > mark => (
            mark..stamp.end,
            format!("{next}{}{text}", &row[mark + 1..stamp.start]),
        ),
        _ => (mark..mark + 1, next.to_string()),
    }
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
                plan: split(&text).1,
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
    fn tasks_and_dataview_fields_are_read_from_the_end_of_the_line() {
        for (text, title, fields) in [
            (
                "Call Ada 🔼 🔁 every week ➕ 2026-12-01 🛫 2026-12-10 ⏳ 2026-12-20 📅 2026-12-31",
                "Call Ada",
                "2026-12-31 high weekly",
            ),
            ("Pay rent ⏳ 2026-12-20 #home", "Pay rent", "2026-12-20"),
            ("Write 🛫 2026-12-10 ^w", "Write", "2026-12-10"),
            ("Sail📆2026-12-31⏬", "Sail", "2026-12-31 low"),
            (
                "Ring ⏰ 2026-12-31 09:00 📅 2026-12-31 🆔 a1 ⛔ b2,c3 🏁 delete",
                "Ring",
                "2026-12-31 09:00",
            ),
            // A reminder for another day belongs to the Reminder plugin.
            (
                "Ring ⏰ 2026-12-30 09:00 📅 2026-12-31",
                "Ring",
                "2026-12-31",
            ),
            (
                "Water 🔁 every 2 weeks 📅 2026-12-31",
                "Water",
                "2026-12-31",
            ),
            // Only a run of fields that ends the line is read.
            (
                "Watch 🔁 the loop 📅 2026-12-31",
                "Watch 🔁 the loop",
                "2026-12-31",
            ),
            (
                "Finish 🏁 the race 📅 2026-12-31",
                "Finish 🏁 the race",
                "2026-12-31",
            ),
            (
                "Call  [priority:: medium]  [repeat:: every month]  [due:: 2026-12-31]",
                "Call",
                "2026-12-31 high monthly",
            ),
            (
                "Call (scheduled:: 2026-12-20), [reminder:: 07:05] [id:: a1] ^c",
                "Call",
                "2026-12-20 07:05",
            ),
            (
                "Read [pages:: 300] [due:: 2026-12-31]",
                "Read [pages:: 300]",
                "2026-12-31",
            ),
        ] {
            assert_eq!(split(text), (title, Plan::parse(fields)), "{text}");
        }
        for plain in [
            "Buy ✅ stickers",
            "Celebrate 🔺",
            "Meet 📅 soon",
            "Meet 📅 2026-02-30",
            "Done ✅ 2026-12-01",
            "See [due:: tomorrow]",
            "See [[due:: 2026-12-31]]",
            "Call [due:: 2026-12-31] later",
            "Sum f(due:: 2026-12-31)",
        ] {
            assert_eq!(split(plain), (plain, None));
        }
        assert_eq!(
            unsupported_rule("- [ ] Water 🔁 every 2 weeks 📅 2026-12-31 ^w"),
            Some("every 2 weeks")
        );
        assert_eq!(
            unsupported_rule("Water [repeat:: every day when done] [due:: 2026-12-31]"),
            Some("every day when done")
        );
        assert_eq!(unsupported_rule("Water 🔁 every week 📅 2026-12-31"), None);
        assert_eq!(unsupported_rule("Water 🔁 every 2 weeks"), None);
        assert!(tasks_format("- [ ] Celebrate 🔺"));
        assert!(!tasks_format("- [ ] Call 📅 2026-12-31 @due(2026-12-31)"));
        assert!(!tasks_format("- [ ] Call [Ada](ada.md)"));
    }

    fn edited(note: &str, line: usize, fields: Option<&str>) -> String {
        let (_, task) = open_task_lines(note)
            .into_iter()
            .find(|(n, _)| *n == line)
            .unwrap();
        let plan = fields.map(|fields| Plan::parse(fields).unwrap());
        let (range, text) = plan_edit(note, line, &task, plan).unwrap();
        let mut note = note.to_owned();
        note.replace_range(range, &text);
        note
    }

    #[test]
    fn a_plan_is_written_back_in_the_notation_the_line_uses() {
        let emoji = "- [ ] Call Ada ➕ 2026-12-01 🔺 📆 2026-12-31 ^a\r\n";
        let planned = edited(emoji, 1, Some("2027-01-05 high weekly 08:00"));
        assert_eq!(
            planned,
            "- [ ] Call Ada ⏰ 2027-01-05 08:00 ➕ 2026-12-01 🔺 📆 2027-01-05 🔁 every week ^a\r\n"
        );
        assert_eq!(
            split(&open_task_lines(&planned)[0].1),
            ("Call Ada", Plan::parse("2027-01-05 high weekly 08:00"))
        );
        // The same plan again changes nothing, and a lower priority is written.
        assert_eq!(
            edited(&planned, 1, Some("2027-01-05 high weekly 08:00")),
            planned
        );
        assert_eq!(
            edited(&planned, 1, Some("2027-01-06 low")),
            "- [ ] Call Ada ➕ 2026-12-01 🔽 📆 2027-01-06 ^a\r\n"
        );
        // Without a plan the line keeps what it records about itself.
        assert_eq!(
            edited(&planned, 1, None),
            "- [ ] Call Ada ➕ 2026-12-01 ^a\r\n"
        );

        let dataview = "- [ ] Call  (due:: 2026-12-31)  [priority:: lowest]\n";
        let planned = edited(dataview, 1, Some("2027-01-05 low daily 07:30"));
        assert_eq!(
            planned,
            "- [ ] Call  [reminder:: 07:30]  (due:: 2027-01-05)  [priority:: lowest]  [repeat:: every day]\n"
        );
        assert_eq!(edited(&planned, 1, None), "- [ ] Call\n");

        // A rule this app cannot move stays, until another one is chosen.
        let rule = "- [ ] Water 🔁 every 2 weeks 📅 2026-12-31\n";
        assert_eq!(
            edited(rule, 1, Some("2027-01-01")),
            "- [ ] Water 🔁 every 2 weeks 📅 2027-01-01\n"
        );
        assert_eq!(
            edited(rule, 1, Some("2027-01-01 monthly")),
            "- [ ] Water 🔁 every month 📅 2027-01-01\n"
        );
        // Taking the plan away takes the date it followed, with its priority.
        // Another date, such a rule and a reminder for another day stay, and
        // the next date is the one the task then follows.
        let full =
            "- [ ] Water 🔁 every 2 weeks 📅 2026-12-31 ⏳ 2026-12-30 ⏫ ⏰ 2027-01-05 09:00\n";
        let once = edited(full, 1, None);
        assert_eq!(
            once,
            "- [ ] Water 🔁 every 2 weeks ⏳ 2026-12-30 ⏰ 2027-01-05 09:00\n"
        );
        assert_eq!(
            edited(&once, 1, None),
            "- [ ] Water 🔁 every 2 weeks ⏰ 2027-01-05 09:00\n"
        );

        // A line without a plan takes the notation of the note's other tasks.
        let note = "- [ ] Old ⏳ 2026-12-01\n- [ ] New ^n\n- [ ] Fast 🔺\n";
        assert_eq!(
            edited(note, 2, Some("2026-12-31 low")),
            "- [ ] Old ⏳ 2026-12-01\n- [ ] New 🔽 📅 2026-12-31 ^n\n- [ ] Fast 🔺\n"
        );
        assert_eq!(
            edited(note, 3, Some("2026-12-31")),
            "- [ ] Old ⏳ 2026-12-01\n- [ ] New ^n\n- [ ] Fast 🔺 📅 2026-12-31\n"
        );
        assert_eq!(edited(note, 3, None), note);
        let note = "- [ ] Old [due:: 2026-12-01]\n- [ ] New\n";
        assert_eq!(
            edited(note, 2, Some("2026-12-31 08:00")),
            "- [ ] Old [due:: 2026-12-01]\n- [ ] New  [reminder:: 08:00]  [due:: 2026-12-31]\n"
        );
        let note = "- [ ] Old @due(2026-12-01)\n- [ ] Other 📅 2026-12-02\n- [ ] New\n";
        assert_eq!(
            edited(note, 3, Some("2026-12-31")),
            note.replace("New", "New @due(2026-12-31)")
        );
    }

    #[test]
    fn a_repeating_line_moves_all_its_days_and_an_unknown_rule_stays_open() {
        let mut note =
            "- [ ] Water ⏰ 2026-12-31 09:00 🔁 every week 🛫 2026-12-29 📅 2026-12-31 ^w\n"
                .to_owned();
        let (range, text) = recurrence_edit(&note, 1, date("2026-12-31"))
            .unwrap()
            .unwrap();
        note.replace_range(range, &text);
        assert_eq!(
            note,
            "- [ ] Water ⏰ 2027-01-07 09:00 🔁 every week 🛫 2027-01-05 📅 2027-01-07 ^w\n"
        );
        let mut note = "- [ ] Water  [repeat:: every day]  [due:: 2026-12-31]".to_owned();
        let (range, text) = recurrence_edit(&note, 1, date("2027-01-03"))
            .unwrap()
            .unwrap();
        note.replace_range(range, &text);
        assert_eq!(
            note,
            "- [ ] Water  [repeat:: every day]  [due:: 2027-01-04]"
        );
        let stuck = "- [ ] Water 🔁 every 2 weeks 📅 2026-12-31\n";
        assert!(recurrence_edit(stuck, 1, date("2026-12-31")).is_err());
        assert_eq!(
            recurrence_edit(&stuck.replace("[ ]", "[x]"), 1, date("2026-12-31")),
            Ok(None)
        );
        assert_eq!(
            recurrence_edit("- [ ] Water 📅 2026-12-31", 1, date("2026-12-31")),
            Ok(None)
        );
        assert!(
            recurrence_edit("- [ ] x 🔁 every day 📅 9999-12-31", 1, date("9999-12-31")).is_err()
        );
    }

    #[test]
    fn ticking_a_tasks_line_records_the_day_and_unticking_takes_it_back() {
        let today = Some(date("2026-12-19"));
        for (open, done) in [
            (
                "  - [ ] Call 📅 2026-12-31 ^a",
                "  - [x] Call 📅 2026-12-31 ✅ 2026-12-19 ^a",
            ),
            (
                "- [ ] Call [due:: 2026-12-31]",
                "- [x] Call [due:: 2026-12-31]  [completion:: 2026-12-19]",
            ),
            ("- [ ] Fast 🔺", "- [x] Fast 🔺 ✅ 2026-12-19"),
            ("- [ ] Call @due(2026-12-31)", "- [x] Call @due(2026-12-31)"),
            ("- [ ] Call [Ada](ada.md)", "- [x] Call [Ada](ada.md)"),
        ] {
            let mark = open.find("[ ]").unwrap() + 1;
            let mut row = open.to_owned();
            let (range, text) = tick_edit(&row, mark, today);
            row.replace_range(range, &text);
            assert_eq!(row, done);
            let (range, text) = tick_edit(&row, mark, None);
            row.replace_range(range, &text);
            assert_eq!(row, open);
        }
        // A day already written is brought up to date, not written twice.
        let mut row = "- [ ] Call ✅ 2026-12-01 📅 2026-12-31".to_owned();
        let (range, text) = tick_edit(&row, 3, today);
        row.replace_range(range, &text);
        assert_eq!(row, "- [x] Call ✅ 2026-12-19 📅 2026-12-31");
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
