# Advanced search

Choose **Search vault contents** from the sidebar, the Edit menu or either
picker to search across notes. Use **Find in note** for the active document
and **Quick switcher** to open a file or folder by name.

In a note, ⌘F puts Find in the note's header, where the note tools were,
so the text stays where it is. The field shows where you are, such as
**3 of 12** or **No results**. Use Return and Shift-Return, or the two
arrows, to move between matches. In an editable mode, press Tab in the
field or choose the **Replace** button to add a row for the new text, with
**Replace** and **All**. In Preview the same button switches to Source
first. Escape returns to the note. A narrow pane wraps Find under the path.

A PDF has the same Find in its toolbar. It searches as you type, and
Return, Shift-Return and the arrows move between the matches.

Under the field of **Search vault contents** are its options: **Filters**,
**Match case** and **Replace** on the left, each filled while it is on, and
the order of the results and **Bookmark** on the right. The order is a
menu: Relevance, File name, Last changed or Created.

Use **Filters** to insert a search operator. Click a result once to preview
the matching passage. Long excerpts start near the match. Table rows show
readable cell text unless the matching text needs the original Markdown.
Opening **Replace** shows the source lines. Double-click, press
Return or choose **Open at line** to navigate to that match. The file
filter above the note tree only changes which files appear there.

Vault search accepts independent terms joined with implicit `AND`. Uppercase
`OR` has lower precedence. Parentheses group terms, and prefix `-` excludes a
term or group. Double quotes search a phrase (`"planning meeting"`); backslash
escapes a quote. A safe regular expression is written between slashes, for
example `/plan.*/`; `\/` matches a slash. Expressions are limited to 4 KiB,
512 tokens, and 32 nested groups. Regular expressions use Rust's bounded-time
engine; look-around and backreferences are not supported.

`match-case:` and `ignore-case:` apply a case mode only to the following term
or parenthesized group, including regular expressions. For example,
`match-case:(Meeting OR /Plan.*/)` keeps the explicit mode local to that group.
Use the “Explain query” disclosure to see a localized summary of the query.

Supported filters include `tag:`, `path:`, `file:`, `task:`, `task-todo`,
`task-done`, `content:`, `line:`, `block:`, and `section:`. Add `:text` to
either task-state filter to match task text, for example `task-todo:review`.
Bracket expressions match frontmatter properties: `[status]`, `[status:ready]`,
`[score>=3]` or `[score:>=3]`, `[status:/ready|waiting/]`, and
`[status:ready OR waiting]`. A null property is distinct
from an empty string (`[status:""]`), an empty list (`[status:[]]`), or a
missing property. `path:` and `file:` also match indexed non-note files;
content, task, and tag searches read supported Markdown and `.base` files.
`line:`, `block:`, `section:`, and `task:` groups require all terms to match
within one corresponding region.

Choose **Bookmark** to save the query, case setting and sort order
for the current vault.

In a note, use a `query` fence for a read-only preview of the first six
matching files and their match counts. For example, `task-todo:review`
lists files with outstanding reviews. For individual checkboxes, columns
or sorted lists, see [structured reports](structured-reports.md).
