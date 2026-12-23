//! Rows and columns of a Markdown table, changed as text: the lines of the
//! table go in, the lines after the change come out, aligned.

/// A change to a table. Rows count from the heading row, which is `0`; the
/// row of dashes under it is not a row. Columns count from `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableChange {
    RowAbove(usize),
    RowBelow(usize),
    RowUp(usize),
    RowDown(usize),
    DeleteRow(usize),
    ColumnLeft(usize),
    ColumnRight(usize),
    ColumnToLeft(usize),
    ColumnToRight(usize),
    DeleteColumn(usize),
}

/// Where a key takes the editing from a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Up,
    Down,
    Left,
    Right,
}

/// What stands before a table line that is in a quote or a list item, as `> `
/// or `- `. A row cannot begin with such a mark itself: it would end the table.
pub(crate) fn prefix(line: &str) -> &str {
    const SPACE: [char; 2] = [' ', '\t'];
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches(SPACE);
        let number = rest.trim_start_matches(|ch: char| ch.is_ascii_digit());
        let mark = match number.len() < rest.len() {
            true => number.strip_prefix(['.', ')']),
            false => rest.strip_prefix(['-', '+', '*']),
        };
        let item = mark.filter(|after| after.starts_with(SPACE));
        match rest.strip_prefix('>').or(item) {
            Some(after) => rest = after,
            None => return &line[..line.len() - rest.len()],
        }
    }
}

/// The cells of a table line, without the space around them. `\|` is part
/// of a cell.
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line[prefix(line).len()..].trim();
    let inner = line.strip_prefix('|')?;
    let inner = match inner.strip_suffix('|') {
        Some(rest) if !inner.ends_with("\\|") => rest,
        _ => inner,
    };
    let mut found = vec![String::new()];
    let mut escaped = false;
    for ch in inner.chars() {
        if ch == '|' && !escaped {
            found.push(String::new());
        } else if let Some(cell) = found.last_mut() {
            cell.push(ch);
        }
        escaped = ch == '\\' && !escaped;
    }
    Some(
        found
            .into_iter()
            .map(|cell| cell.trim().to_string())
            .collect(),
    )
}

/// Whether `line` is the row of dashes under the heading of a table.
pub(crate) fn is_rules(line: &str) -> bool {
    line.contains('|') && cells(line).is_some_and(|cells| cells.iter().all(|cell| is_rule(cell)))
}

fn is_rule(cell: &str) -> bool {
    !cell.is_empty() && cell.contains('-') && cell.chars().all(|ch| ch == '-' || ch == ':')
}

/// The table's lines after `change`, aligned. `None` when the lines are not
/// a table that starts each line with a pipe, or the change has nothing to
/// act on: the heading row cannot go, and neither can the last column.
pub(crate) fn changed(lines: &[&str], change: TableChange) -> Option<Vec<String>> {
    use TableChange::*;
    if lines.len() < 2 {
        return None;
    }
    let mut rows = lines
        .iter()
        .map(|line| cells(line))
        .collect::<Option<Vec<_>>>()?;
    if !rows[1].iter().all(|cell| is_rule(cell)) {
        return None;
    }
    let cols = rows.iter().map(Vec::len).max()?;
    for (ix, row) in rows.iter_mut().enumerate() {
        let blank = if ix == 1 { "---" } else { "" };
        row.resize(cols, blank.to_string());
    }
    // The heading is line 0 and the dashes line 1, so row 1 is line 2.
    let line_of = |row: usize| if row == 0 { 0 } else { row + 1 };
    let last = rows.len() - 1;
    match change {
        RowAbove(row) if row >= 1 && line_of(row) <= last => {
            rows.insert(line_of(row), vec![String::new(); cols]);
        }
        RowBelow(row) if line_of(row) <= last => {
            rows.insert(line_of(row).max(1) + 1, vec![String::new(); cols]);
        }
        RowUp(row) if row >= 2 && line_of(row) <= last => rows.swap(line_of(row), line_of(row) - 1),
        RowDown(row) if row >= 1 && line_of(row) < last => {
            rows.swap(line_of(row), line_of(row) + 1)
        }
        DeleteRow(row) if row >= 1 && line_of(row) <= last => {
            rows.remove(line_of(row));
        }
        ColumnLeft(col) | ColumnRight(col) if col < cols => {
            let at = if matches!(change, ColumnLeft(_)) {
                col
            } else {
                col + 1
            };
            for (ix, row) in rows.iter_mut().enumerate() {
                let blank = if ix == 1 { "---" } else { "" };
                row.insert(at, blank.to_string());
            }
        }
        ColumnToLeft(col) if col >= 1 && col < cols => {
            rows.iter_mut().for_each(|row| row.swap(col, col - 1));
        }
        ColumnToRight(col) if col + 1 < cols => {
            rows.iter_mut().for_each(|row| row.swap(col, col + 1));
        }
        DeleteColumn(col) if col < cols && cols > 1 => {
            rows.iter_mut().for_each(|row| {
                row.remove(col);
            });
        }
        _ => return None,
    }
    // A mark belongs to its line, as only the first line of a list item has
    // the item's. A new last line continues the one above it.
    let before = |ix: usize| prefix(lines[ix.min(lines.len() - 1)]);
    let rows = aligned(&rows).into_iter().enumerate();
    Some(rows.map(|(ix, row)| before(ix).to_owned() + &row).collect())
}

/// The rows as lines, each cell as wide as its column's widest.
fn aligned(rows: &[Vec<String>]) -> Vec<String> {
    let cols = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..cols)
        .map(|col| {
            rows.iter()
                .enumerate()
                .filter(|(ix, _)| *ix != 1)
                .map(|(_, row)| row[col].chars().count())
                .max()
                .unwrap_or(0)
                .max(3)
        })
        .collect();
    rows.iter()
        .enumerate()
        .map(|(ix, row)| {
            let mut line = String::from("|");
            for (cell, width) in row.iter().zip(&widths) {
                let text = if ix == 1 {
                    let (left, right) = (cell.starts_with(':'), cell.ends_with(':'));
                    let dashes = width - usize::from(left) - usize::from(right);
                    format!(
                        "{}{}{}",
                        if left { ":" } else { "" },
                        "-".repeat(dashes),
                        if right { ":" } else { "" }
                    )
                } else {
                    let pad = width - cell.chars().count();
                    format!("{cell}{}", " ".repeat(pad))
                };
                line.push(' ');
                line.push_str(&text);
                line.push_str(" |");
            }
            line
        })
        .collect()
}

/// The cell a key moves to in a table of `rows` rows (the heading row is
/// `0`) and `cols` columns. Past the last column the next row begins. `None`
/// at the table's edge.
pub(crate) fn step(
    (row, col): (usize, usize),
    rows: usize,
    cols: usize,
    step: Step,
) -> Option<(usize, usize)> {
    if cols == 0 || row >= rows || col >= cols {
        return None;
    }
    match step {
        Step::Up => Some((row.checked_sub(1)?, col)),
        Step::Down => (row + 1 < rows).then_some((row + 1, col)),
        Step::Right if col + 1 < cols => Some((row, col + 1)),
        Step::Right => (row + 1 < rows).then_some((row + 1, 0)),
        Step::Left if col > 0 => Some((row, col - 1)),
        Step::Left => Some((row.checked_sub(1)?, cols - 1)),
    }
}

/// The source line of a row, given the line of the heading row.
pub(crate) fn line_of(start: usize, row: usize) -> usize {
    if row == 0 {
        start
    } else {
        start + row + 1
    }
}

#[cfg(test)]
mod tests {
    use super::{changed, line_of, prefix, step, Step, TableChange::*};

    const TABLE: [&str; 4] = [
        "| Place | Tide |",
        "| --- | ---: |",
        "| Pier | 1.2 |",
        "| Skerry | 0.4 |",
    ];

    fn after(change: super::TableChange) -> Vec<String> {
        changed(&TABLE, change).expect("a change the table takes")
    }

    #[test]
    fn rows_are_added_moved_and_removed_below_the_heading() {
        assert_eq!(
            after(RowBelow(0)),
            [
                "| Place  | Tide |",
                "| ------ | ---: |",
                "|        |      |",
                "| Pier   | 1.2  |",
                "| Skerry | 0.4  |",
            ]
        );
        assert_eq!(after(RowAbove(1)), after(RowBelow(0)));
        assert_eq!(after(RowBelow(2))[4], "|        |      |");
        assert_eq!(
            after(RowDown(1))[2..],
            ["| Skerry | 0.4  |", "| Pier   | 1.2  |"]
        );
        assert_eq!(after(RowUp(2)), after(RowDown(1)));
        assert_eq!(after(DeleteRow(1)).len(), 3);
        assert_eq!(after(DeleteRow(1))[2], "| Skerry | 0.4  |");
    }

    #[test]
    fn the_heading_stays_where_it_is() {
        for change in [
            RowAbove(0),
            RowUp(0),
            RowUp(1),
            RowDown(0),
            RowDown(2),
            DeleteRow(0),
        ] {
            assert_eq!(changed(&TABLE, change), None, "{change:?}");
        }
        assert_eq!(changed(&TABLE, DeleteRow(3)), None);
    }

    #[test]
    fn columns_are_added_moved_and_removed_with_their_alignment() {
        assert_eq!(
            after(ColumnRight(0)),
            [
                "| Place  |     | Tide |",
                "| ------ | --- | ---: |",
                "| Pier   |     | 1.2  |",
                "| Skerry |     | 0.4  |",
            ]
        );
        assert_eq!(after(ColumnLeft(1)), after(ColumnRight(0)));
        assert_eq!(
            after(ColumnToRight(0)),
            [
                "| Tide | Place  |",
                "| ---: | ------ |",
                "| 1.2  | Pier   |",
                "| 0.4  | Skerry |",
            ]
        );
        assert_eq!(after(ColumnToLeft(1)), after(ColumnToRight(0)));
        assert_eq!(after(DeleteColumn(0))[..2], ["| Tide |", "| ---: |"]);
        for change in [
            ColumnToLeft(0),
            ColumnToRight(1),
            ColumnLeft(2),
            DeleteColumn(2),
        ] {
            assert_eq!(changed(&TABLE, change), None, "{change:?}");
        }
        // The last column stays.
        let one = ["| Place |", "| --- |", "| Pier |"];
        assert_eq!(changed(&one, DeleteColumn(0)), None);
    }

    #[test]
    fn short_rows_are_filled_and_escaped_pipes_stay_in_their_cell() {
        let ragged = ["  | a \\| b | c |", "  |---|---|", "  | d |"];
        assert_eq!(
            changed(&ragged, RowBelow(1)).unwrap(),
            [
                "  | a \\| b | c   |",
                "  | ------ | --- |",
                "  | d      |     |",
                "  |        |     |",
            ]
        );
    }

    #[test]
    fn lines_that_are_not_a_table_are_left_alone() {
        assert_eq!(changed(&["| a |"], RowBelow(0)), None);
        assert_eq!(changed(&["| a |", "| b |"], RowBelow(0)), None);
    }

    #[test]
    fn a_table_in_a_quote_or_a_list_keeps_what_is_before_it() {
        let lined_up = [
            "| A   |     |",
            "| --- | --- |",
            "|     |     |",
            "| one |     |",
        ];
        for [first, rest] in [["> ", "> "], [">", ">"], ["- ", "  "], ["12) > ", "    > "]] {
            let quoted = |rows: &[&str]| -> Vec<String> {
                let marks = |ix| if ix == 0 { first } else { rest };
                let rows = rows.iter().enumerate();
                rows.map(|(ix, row)| format!("{}{row}", marks(ix)))
                    .collect()
            };
            let lines = quoted(&["| A | |", "|---|---|", "| one |"]);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            assert_eq!(changed(&lines, RowAbove(1)), Some(quoted(&lined_up)));
        }
    }

    #[test]
    fn only_marks_of_quotes_and_lists_are_before_a_row() {
        for (line, before) in [
            ("> - 1. > | a |", "> - 1. > "),
            (">\t* | a |", ">\t* "),
            ("+ a | b", "+ "),
            ("| > a |", ""),
            ("--- | ---", ""),
            ("1.5 | 2", ""),
            ("1990 | 2", ""),
            ("-1 | 2", ""),
            ("\\> a | b", ""),
        ] {
            assert_eq!(prefix(line), before, "{line}");
        }
    }

    #[test]
    fn keys_move_through_the_cells_and_stop_at_the_edges() {
        // Three rows with the heading, two columns.
        assert_eq!(step((0, 0), 3, 2, Step::Down), Some((1, 0)));
        assert_eq!(step((2, 0), 3, 2, Step::Down), None);
        assert_eq!(step((0, 1), 3, 2, Step::Up), None);
        assert_eq!(step((1, 0), 3, 2, Step::Right), Some((1, 1)));
        assert_eq!(step((1, 1), 3, 2, Step::Right), Some((2, 0)));
        assert_eq!(step((2, 1), 3, 2, Step::Right), None);
        assert_eq!(step((1, 0), 3, 2, Step::Left), Some((0, 1)));
        assert_eq!(step((0, 0), 3, 2, Step::Left), None);
        assert_eq!(step((3, 0), 3, 2, Step::Down), None);
    }

    #[test]
    fn a_rows_line_skips_the_row_of_dashes() {
        assert_eq!(line_of(10, 0), 10);
        assert_eq!(line_of(10, 1), 12);
    }
}
