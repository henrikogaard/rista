//! A deliberately bounded subset of Dataview Query Language. Build the
//! native plan directly, never interpolate the source into YAML or code.
use super::{
    compatibility, parse_spec, tokenize, BaseSpec, Cell, Expr, Filter, Lit, Parser, Row, SortKey,
    Tok,
};
use crate::properties::VaultTask;
use std::collections::HashMap;

pub fn dataview_diagnostic(source: &str) -> Result<(), String> {
    parse(source).map(|_| ())
}

fn keyword(parser: &mut Parser, word: &str) -> bool {
    if matches!(parser.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(word)) {
        parser.pos += 1;
        true
    } else {
        false
    }
}

// A bare DQL name means a property even when it shadows file metadata.
fn normalize(expr: &mut Expr) -> Result<(), String> {
    match expr {
        Expr::Ref(ns @ None, name) => {
            if name.starts_with('#') {
                return Err(name.clone());
            }
            *ns = Some("note".into());
        }
        Expr::Ref(Some(ns), name) if ns == "file" => match name.as_str() {
            "link" => *name = "path".into(),
            "name" => *name = "basename".into(),
            "inlinks" => *name = "backlinks".into(),
            "outlinks" => *name = "links".into(),
            _ => {}
        },
        Expr::Binary(_, a, b) => {
            normalize(a)?;
            normalize(b)?;
        }
        Expr::Unary(_, a) => normalize(a)?,
        Expr::Call(name, args) => {
            if name == "contains"
                && matches!(args.as_slice(), [Expr::Ref(Some(ns), field), Expr::Call(link, _)] if ns == "file" && field == "outlinks" && link == "link")
            {
                *expr = Expr::Method(
                    Box::new(Expr::Ref(None, "file".into())),
                    "hasLink".into(),
                    vec![args.remove(1)],
                );
                return Ok(());
            }
            for arg in args {
                normalize(arg)?;
            }
        }
        Expr::Method(base, name, args) => {
            if matches!(&**base, Expr::Ref(Some(ns), field) if ns == "this" && field == "file")
                && name == "link"
                && args.is_empty()
            {
                *expr = Expr::Ref(None, "this".into());
            } else {
                normalize(base)?;
                for arg in args {
                    normalize(arg)?;
                }
            }
        }
        Expr::List(_) => return Err("[...]".into()),
        _ => {}
    }
    Ok(())
}

fn field(p: &mut Parser, spec: &BaseSpec) -> Result<String, String> {
    let mut expr = p.postfix()?;
    normalize(&mut expr)?;
    compatibility::validate(&expr, spec)?;
    match expr {
        Expr::Ref(Some(ns), name) if ns == "file" || ns == "note" => Ok(format!("{ns}.{name}")),
        _ => Err("field".into()),
    }
}

pub(super) fn parse(source: &str) -> Result<BaseSpec, String> {
    let mut p = Parser {
        toks: tokenize(source, true)?,
        pos: 0,
    };
    let Some(Tok::Ident(kind)) = p.next() else {
        return Err("LIST / TABLE / TASK".into());
    };
    let kind = kind.to_ascii_lowercase();
    let mut spec = parse_spec("{}");
    let mut view = spec.views.pop().unwrap();
    view.name = format!("Dataview · {}", kind.to_ascii_uppercase());
    view.kind = kind.clone();
    view.columns = vec!["file.basename".into()];
    match kind.as_str() {
        "table" => {
            if keyword(&mut p, "without") {
                if !keyword(&mut p, "id") {
                    return Err("WITHOUT ID".into());
                }
                view.columns.clear();
            }
            loop {
                let prop = field(&mut p, &spec).map_err(|e| format!("TABLE: {e}"))?;
                if view.columns.contains(&prop) {
                    return Err(format!("TABLE: {prop}"));
                }
                if keyword(&mut p, "as") {
                    let Some(Tok::Str(label)) = p.next() else {
                        return Err("AS \"…\"".into());
                    };
                    spec.properties.insert(prop.clone(), label);
                }
                view.columns.push(prop);
                if p.peek() != Some(&Tok::Comma) {
                    break;
                }
                p.pos += 1;
            }
        }
        "list" | "task" => {}
        _ => return Err(kind),
    }
    let mut conditions = vec![];
    if keyword(&mut p, "from") {
        let (method, value) = match p.next() {
            Some(Tok::Str(folder)) if !folder.trim_matches('/').is_empty() => ("inFolder", folder),
            Some(Tok::Ident(tag)) if tag.starts_with('#') => ("hasTag", tag),
            _ => return Err("FROM \"…\" / #tag".into()),
        };
        conditions.push(Filter::Test(Expr::Method(
            Box::new(Expr::Ref(None, "file".into())),
            method.into(),
            vec![Expr::Lit(Lit::Str(value))],
        )));
    }
    if keyword(&mut p, "where") {
        let mut expr = p.expr().map_err(|e| format!("WHERE: {e}"))?;
        if kind == "task" {
            if !matches!(&expr, Expr::Unary("!", v) if matches!(&**v, Expr::Ref(None, k) if k == "completed"))
            {
                return Err("TASK WHERE !completed".into());
            }
        } else {
            normalize(&mut expr)?;
            compatibility::validate(&expr, &spec).map_err(|e| format!("WHERE: {e}"))?;
            conditions.push(Filter::Test(expr));
        }
    } else if kind == "task" {
        return Err("TASK WHERE !completed".into());
    }
    if keyword(&mut p, "sort") {
        loop {
            let prop = field(&mut p, &spec).map_err(|e| format!("SORT: {e}"))?;
            let desc = keyword(&mut p, "desc");
            if !desc {
                keyword(&mut p, "asc");
            }
            view.sort.push(SortKey { prop, desc });
            if p.peek() != Some(&Tok::Comma) {
                break;
            }
            p.pos += 1;
        }
    }
    if keyword(&mut p, "limit") {
        match p.next() {
            Some(Tok::Num(n)) if n.fract() == 0. && n <= usize::MAX as f64 => {
                view.limit = Some(n as usize)
            }
            _ => return Err("LIMIT".into()),
        }
    }
    if let Some(token) = p.next() {
        return Err(match token {
            Tok::Ident(word) => word,
            other => format!("{other:?}"),
        });
    }
    view.condition = Ok(Filter::All(conditions));
    spec.views.push(view);
    Ok(spec)
}

/// Expand the vault's existing open-task index in sorted note order. The
/// limit counts individual checkboxes, including multiple in the same note.
pub(super) fn task_rows(notes: Vec<Row>, tasks: &[VaultTask], limit: Option<usize>) -> Vec<Row> {
    let mut by_path = HashMap::new();
    for task in tasks {
        by_path
            .entry(&task.path)
            .or_insert_with(Vec::new)
            .push(task);
    }
    let mut rows = vec![];
    for note in notes {
        if let Some(tasks) = by_path.get(&note.path) {
            for task in tasks {
                if Some(rows.len()) == limit {
                    return rows;
                }
                let mut cells = note.cells.clone();
                cells.push(Cell {
                    text: task.text.clone(),
                    lit: Lit::Null,
                    link: None,
                });
                rows.push(Row {
                    path: note.path.clone(),
                    cells,
                    line: Some(task.line),
                    cover: None,
                });
            }
        }
    }
    rows
}
