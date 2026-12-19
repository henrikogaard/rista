# Structured reports

Open a vault and add a fenced block to a note. In Preview (⌘4 on macOS),
Tab to a result and press Return to open its source. Task results open at
the checkbox. Edit the original definition in Source (⌘2). Reports use
saved files and refresh when the vault detects edits, moves or new notes.
Viewing a report leaves Markdown, Base definitions and unknown keys intact.

## Change a view without editing the file

In a `.base` file, right-click a view's tab to rename or duplicate it, group
or sort its rows, choose its columns, add or remove filters and set a row
limit. A calendar and a timeline also offer **Date from**, and cards and a
board **Picture from**, **Picture fit** and **Picture shape…**. Right-click a
column heading to sort, rename, insert a column beside it, summarise, edit a
formula, set a width or hide it. **+ View** and the **+** at the end of the
headings open the same lists. **Filter** opens one small window with the
property, the condition and the value, and Return adds the filter. Each choice
writes the matching key to the file, and Source shows the result. When the
views no longer fit beside each other, the rest are under **N more**. A report
inside a note is read-only: edit its fence in Source.

## Change a value in the table

Click a cell of a property column to write in it. Return writes the value to
the note and moves down, Tab moves to the next cell, Shift with either goes
back, and Escape leaves the value as it was. A column with a few values offers
them under the cell. A list takes its values with commas between them, a date
opens the day picker, and a tick box changes with one click. An emptied cell
removes the property from the note. Names, file fields and formulas are worked
out from the notes and cannot be written. A value with several lines, a
mapping, and a list whose values hold a comma or a list are changed in the
note: a click says so and offers to open it.

A file field is named in words, such as Modified for `file.mtime`, unless the
file gives it a name under `properties`. A filter the app wrote reads as a
sentence above the rows, such as "status is Done". Any other filter shows as
its expression.

## Compatibility

| Feature | Native `.base` files and `base` fences | `dataview` fences |
| --- | --- | --- |
| Views | Table, list, cards/gallery, kanban/board, calendar and timeline. A missing type defaults to table. | `LIST` of notes, `TABLE` with a note column or `TABLE WITHOUT ID`, and open tasks. No custom views, list projections or inline DQL. |
| Filters | Root and view `filters` both apply. Use `and`, `or`, `not`, comparisons, `file.inFolder("Daily")`, `file.hasTag("work")` and `file.hasLink("Nord")`. | Optional `FROM` with one quoted folder (including subfolders) or one exact tag. `WHERE` accepts comparisons, `AND`, `OR`, `!`, `contains` and parentheses. No compound sources. |
| Fields | Frontmatter, `note.status`, `formula.cost` and file metadata. A missing property gives null and displays as an empty cell. | Name fields directly, optionally with `AS "Label"`. Bare names read frontmatter. `file.name` omits the extension, `file.link` displays the relative path. No inline properties, nested properties or computed table columns. |
| Sorting | `sort: -rank` or a sequence of property/direction mappings. | `SORT rank DESC, file.name ASC`. Both engines can sort by hidden fields and apply the limit afterwards. |
| Grouping | `groupBy: {property: project, direction: DESC}` for table bands. Boards use a property for columns. | No `GROUP BY` or `FLATTEN`. Use a Base. |
| Calculations | Named formulas, arithmetic, date and list functions. Table summaries include Sum, Average, Min, Max, Count, Median, Empty and custom expressions over `values`, before the limit. | Use comparisons and functions such as `date` in filters. Use a Base for calculated columns or summaries. |
| Relations | Quoted wiki links in properties, lists of links, `link("Nord")`, `file.links` and `file.backlinks`. | Compare a single relation with `[[Nord]]` or `this.file.link`. Use `contains(file.outlinks, [[Nord]])` or `file.inlinks` for the reverse direction. No chained property lookup through links. |
| Rollups | `rollup(project, "hours", "sum")` reads linked notes. Also supports avg, min, max, count, first and list. | Use a Base for rollups. |
| Tasks | Use a task report for individual checkboxes. | Requires `WHERE !completed`. Uses the vault's open-task index. Sort by note fields. Limits count tasks. No custom states, completed tasks or task-specific expressions. |
| Scripts | No plug-in execution. Unsupported types, keys, fields or expressions stop the affected view. | No JavaScript, `dataviewjs`, external calls or plug-in execution. Unsupported clauses stop the entire block. |

Write clauses in the order shown below. Property identifiers use ASCII
letters, digits, underscores and hyphens and cannot start with a digit.
Quoted values and labels can contain Unicode. The expression parser allows
8 KiB, 256 tokens and 24 levels of nesting per expression or DQL block.
Expanding a formula is limited to 32 references in a chain and 512 expression nodes. A shared definition error affects all Base views. A bad view leaves sibling
views available. A type error in even one matching row stops the report.
Check the indicated field or expression in Source. Syntax checks in a
migration scan cannot predict errors that depend on actual property values.

## Examples

Show the latest open daily notes. `file.day` uses a dated filename such as
`Daily/2026-12-05.md`. Undated notes fail the date comparison.

```dataview
TABLE file.day AS "Day", project
FROM "Daily"
WHERE status = "open" AND file.day >= date(2026-12-05)
SORT file.day DESC
LIMIT 10
```

Find notes related to Nord. In frontmatter write `project: '[[Nord]]'`.
For missing assignments, replace the condition with `project = null`.

```dataview
LIST FROM #field
WHERE project = [[Nord]]
SORT file.name ASC
```

List the next two unchecked boxes in file and line order.

```dataview
TASK FROM "Team" WHERE !completed SORT file.name LIMIT 2
```

Group work notes by project and total the hours on linked projects. If two
notes link to the same project, its hours count once per matching note.

```base
filters: 'file.hasTag("work")'
formulas:
  hours: 'rollup(project, "hours", "sum")'
views:
  - type: table
    order: [file.name, project, formula.hours]
    groupBy: {property: project, direction: DESC}
    sort: -formula.hours
    summaries: {formula.hours: Sum}
```

For full-text search use a `query` fence with [advanced search](advanced-search.md)
syntax such as `task-todo:review path:Team`. It returns matching files and
counts. It does not interpret Dataview clauses.
