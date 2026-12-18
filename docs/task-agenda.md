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

Open **Task agenda** from the palette or **Agenda** in the Tasks inspector.
**Today**, **Overdue** and **Upcoming** compare the due date to the local
calendar day. **All** includes undated checkboxes. Tasks sort by date, then
priority. Type part of a title, note path or priority to narrow the list.

- **Open** jumps to the displayed note and line.
- Click the date or **Set date** to edit a plan. **Remove due date** clears the
  date, priority, repeat rule and reminder together.
- **Complete** checks off a one-time task. **Complete & repeat** advances the
  date on the same open line. The note's checkbox and ⌘Enter do the same.
  Manually typing `[x]` ends a series.
- Changes open the original note. Use ⌘Z there to undo the last edit. If the
  task changed while a dialog was open, check the note and reopen the agenda.
  The list follows saved files in the open folder, including external edits.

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

Choose **Reminders** in the status bar or agenda to see open tasks whose
reminder time has arrived, including ones missed before reopening the vault.
The count follows the computer's local clock, checked each minute and on
vault updates. Reschedule the task, clear the time or complete it to remove
a reminder. Delivery happens only inside Rísta, with no operating-system
notifications, permission requests, background service or separate queue.
