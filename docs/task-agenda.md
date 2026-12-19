# Task agenda

To keep a task in its project note, put the caret on the checkbox and choose
**Edit task due date…** in the command palette (⌘K). Click a day, or write a
date such as `2027-01-04` or `next friday`. You can add a priority, a repeat
rule and a reminder time. **Save** writes a suffix directly in the note. Other Markdown readers can display it as text.

```markdown
- [ ] Prepare the invoice @due(2027-01-04)
- [ ] Review drawings @due(2027-01-08 high weekly 09:00) ^review
- [ ] Order paper
```

**Schedule task…** (⌘⇧M) moves tasks into a daily or weekly note. It keeps
their due dates, even if the destination date differs. **Carry over unfinished
tasks** keeps dates too. Both leave a checked line at the source and one open
task with a backlink at the destination.

## Find and change tasks

Open **Tasks** in the sidebar, **Task agenda** from the palette or **All
tasks** in the Tasks inspector. The inspector itself lists the open tasks of
the note in front, in the order they are written. The agenda is a page
beside your notes, so it stays open while you work through it. **Today**, **Overdue** and **Upcoming**
compare the due date to the local calendar day, and each shows its count.
**All** includes undated checkboxes. Tasks are grouped by day and sorted by
date, then priority. Type part of a title, note path or priority to narrow
the list. Long lists show 50 tasks at a time.

- Select the task text to jump to its note and line.
- Tick the checkbox to complete a one-time task. On a repeating task the
  checkbox advances the date on the same open line. The note's checkbox and
  ⌘Enter do the same. Manually typing `[x]` ends a series.
- Select the date, or **Set date** on an undated task, to edit a plan.
  **Remove due date** clears the date, priority, repeat rule and reminder
  together.
- A change is written in the task's note, which opens in a tab behind the
  page. Go to that tab and use ⌘Z to undo the last edit. If the task changed
  in its note meanwhile, the status bar says so and nothing is written. The
  list follows saved files in the open folder, including external edits.

## Dates and reminders

The final `@due(…)` goes before any trailing `^block-id`. Start with a real
`YYYY-MM-DD` date. The remaining space-separated fields are optional, each
at most once.

| Field | Values | If omitted |
| --- | --- | --- |
| Priority | `high`, `low` | Normal |
| Repeat | `daily`, `weekly`, `monthly` | Once |
| Local reminder | `HH:MM` in 24-hour time | Off |

The index reads open `- [ ]`, `* [ ]` and `+ [ ]` lines outside YAML
frontmatter, fenced blocks and `%%` comment regions. Unknown options and
invalid dates or times leave the suffix as ordinary text.

A repeating task advances to the first occurrence after both today and its
current due date. Missed occurrences are skipped. A monthly date uses the
current due day, clamped to the last day of a shorter month. Completing
January 31 in 2027 advances to February 28, then March 28.

## Tasks written for Obsidian

Rísta reads the fields the Tasks plugin keeps at the end of a task line, in
its emoji notation and as Dataview fields, and needs no conversion.

```markdown
- [ ] Prepare the invoice 📅 2027-01-04
- [ ] Review drawings 🔁 every week ⏫ 🛫 2027-01-04 📅 2027-01-08
- [ ] Order paper  [priority:: low]  [due:: 2027-01-11]
```

| Read as | Emoji | Dataview field |
| --- | --- | --- |
| Date of the plan | `📅` due, else `⏳` scheduled, else `🛫` start | `due`, else `scheduled`, else `start` |
| High priority | `🔺`, `⏫`, `🔼` | `priority:: highest`, `high`, `medium` |
| Low priority | `🔽`, `⏬` | `priority:: low`, `lowest` |
| Repeat | `🔁 every day`, `every week`, `every month` | `repeat::` with the same words |
| Reminder | `⏰ 2027-01-08 09:00` on the plan's day | `reminder:: 09:00` |
| Kept as written | `➕`, `✅`, `❌`, `🆔`, `⛔`, `🏁`, tags | `created`, `completion`, `cancelled`, `id`, `dependsOn`, `onCompletion` |

Fields are read from the end of the line, as the plugin reads them. A word
that is not a field ends the run, so an emoji in the middle of a title stays
part of the title. Dataview fields may stand in `[…]` or `(…)`. A line that
also has `@due(…)` follows `@due(…)`.

Rísta has three priorities, so everything above normal is high and
everything below is low. A priority it did not change is left as written.

A change is written in the notation the line has:

- A new date replaces the date the plan follows and leaves the others.
- A priority, a repeat rule or a reminder is changed in place, or added
  after the fields: `⏫`, `🔁 every week`, `[priority:: high]`,
  `[repeat:: every week]`. A reminder is written before the other fields,
  where the Reminder plugin expects it.
- **Remove due date** takes away the date the task follows, with its
  priority, repeat rule and reminder. Ids, tags, the created date and the
  done date stay. So does what was never the plan's: a `⏳` or `🛫` date
  beside a `📅`, a rule Rísta cannot move, and a reminder for another day.
  When another date is left, the task follows that one.
- A task with no plan takes the notation of the first planned task in its
  note, and `@due(…)` when there is none.

Ticking a line in either notation writes the day, `✅ 2027-01-04` or
`[completion:: 2027-01-04]`. Unticking takes the day away. A repeating line
moves to its next occurrence and stays open: every date on it moves by the
same number of days, and a reminder follows. Unlike the Tasks plugin, Rísta
keeps one line and adds no completed copy above it.

`every day`, `every week` and `every month` are the rules Rísta can move.
Any other rule, such as `every 2 weeks` or `every month on the 1st`, is kept
as written and shown on the task. Ticking such a task leaves it open and a
message names the rule. Change the rule, or write `[x]` in the source to end
the series.

## Reminders

Choose **Reminders** in the status bar or agenda to see open tasks whose
reminder time has arrived, including ones missed before reopening the vault.
The count follows the computer's local clock, checked each minute and on
vault updates. Reschedule the task, clear the time or complete it to remove
a reminder. Delivery happens only inside Rísta, with no operating-system
notifications, permission requests, background service or separate queue.
