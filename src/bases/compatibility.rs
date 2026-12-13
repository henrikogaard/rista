//! Static checks shared by migration and rendering. A missing note property
//! is valid. Unknown metadata, functions and schema keys are not.
use super::{aggregate, eval, parse_expr, summarize_builtin, BaseSpec, Env, Expr, Lit, ViewSpec};
use serde_yaml::{Mapping, Value};

pub fn base_diagnostics(yaml: &str) -> Vec<Result<(), String>> {
    let spec = super::parse_spec(yaml);
    if spec.views.is_empty() {
        return vec![Err(spec.error.unwrap_or_else(|| "views".into()))];
    }
    spec.views
        .iter()
        .map(|v| v.condition.as_ref().map(|_| ()).map_err(Clone::clone))
        .collect()
}

pub(super) enum Filter {
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
    Test(Expr),
}

impl Filter {
    pub(super) fn parse(node: &Value, spec: &BaseSpec) -> Result<Self, String> {
        let children = |node: &Value| match node {
            Value::Sequence(items) => items.iter().map(|item| Self::parse(item, spec)).collect(),
            node => Ok(vec![Self::parse(node, spec)?]),
        };
        match node {
            Value::String(s) => Ok(Self::Test(checked(s, spec)?)),
            Value::Bool(b) => Ok(Self::Test(Expr::Lit(Lit::Bool(*b)))),
            Value::Sequence(_) => Ok(Self::All(children(node)?)),
            Value::Mapping(map) if !map.is_empty() => {
                let mut all = vec![];
                for (key, value) in map {
                    let group = match key.as_str() {
                        Some("and") => Self::All(children(value)?),
                        Some("or") => Self::Any(children(value)?),
                        Some("not") => Self::Not(Box::new(Self::Any(children(value)?))),
                        _ => return Err(format!("filters.{key:?}")),
                    };
                    all.push(group);
                }
                Ok(Self::All(all))
            }
            _ => Err("filters".into()),
        }
    }

    pub(super) fn matches(&self, env: &mut Env) -> Result<bool, String> {
        match self {
            Self::Test(expr) => Ok(eval(expr, env)?.truthy()),
            Self::Not(filter) => Ok(!filter.matches(env)?),
            Self::All(filters) => filters
                .iter()
                .try_fold(true, |ok, f| Ok(ok && f.matches(env)?)),
            Self::Any(filters) => filters
                .iter()
                .try_fold(false, |ok, f| Ok(ok || f.matches(env)?)),
        }
    }
}

fn valid_file(name: &str) -> bool {
    matches!(
        name,
        "name"
            | "basename"
            | "path"
            | "ext"
            | "folder"
            | "size"
            | "mtime"
            | "ctime"
            | "day"
            | "tags"
            | "links"
            | "embeds"
            | "backlinks"
            | "starred"
    )
}

fn signature(name: &str, method: bool, count: usize) -> bool {
    let n = count + usize::from(method);
    match name {
        "contains" | "containsAll" | "containsAny" | "containsNone" | "startsWith" | "endsWith"
        | "indexOf" => n == 2,
        "isEmpty" | "lower" | "upper" | "trim" | "title" | "reverse" | "sort" | "last"
        | "unique" => n == 1,
        "split" | "join" => (1..=2).contains(&n),
        "replace" => n == 3,
        "slice" => (2..=3).contains(&n),
        "round" | "floor" | "ceil" | "abs" => n == 1 || (method && n == 2),
        "sum" | "avg" | "mean" | "min" | "max" | "count" | "len" | "first" => {
            n > 0 && (!method || count == 0)
        }
        _ if method => false,
        "now" | "today" => n == 0,
        "link" | "date" | "duration" | "year" | "month" | "day" | "weekday" | "hour" | "minute"
        | "second" | "datetime" | "number" | "list" => n == 1,
        "dateAdd" | "dateSubtract" | "format" => n == 2,
        "rollup" | "if" => n == 3,
        _ => false,
    }
}

pub(super) fn validate(expr: &Expr, spec: &BaseSpec) -> Result<(), String> {
    fn walk(
        expr: &Expr,
        spec: &BaseSpec,
        stack: &mut Vec<String>,
        budget: &mut usize,
    ) -> Result<(), String> {
        *budget = budget.checked_sub(1).ok_or("formula complexity")?;
        let args = match expr {
            Expr::Ref(Some(ns), name) => match ns.as_str() {
                "note" | "this" => return Ok(()),
                "file" if valid_file(name) => return Ok(()),
                "formula" if !stack.contains(name) && stack.len() < 32 => {
                    let e = spec
                        .formulas
                        .get(name)
                        .ok_or_else(|| format!("formula.{name}"))?;
                    stack.push(name.clone());
                    let result = walk(e, spec, stack, budget);
                    stack.pop();
                    return result;
                }
                _ => return Err(format!("{ns}.{name}")),
            },
            Expr::Method(target, name, args) => {
                let valid = match target.as_ref() {
                    Expr::Ref(None, n) if n == "file" => {
                        matches!(
                            name.as_str(),
                            "inFolder" | "hasLink" | "hasBacklink" | "hasTag"
                        ) && args.len() == 1
                    }
                    Expr::Ref(Some(ns), n) if ns == "this" && n == "file" => {
                        valid_file(name) && args.is_empty()
                    }
                    _ => signature(name, true, args.len()),
                };
                if !valid {
                    return Err(format!(".{name}()"));
                }
                walk(target, spec, stack, budget)?;
                args
            }
            Expr::Call(name, args) => {
                if !signature(name, false, args.len()) {
                    return Err(format!("{name}()"));
                }
                if name == "rollup" {
                    if let Expr::Lit(Lit::Str(agg)) = &args[2] {
                        aggregate(agg, vec![])?;
                    }
                }
                if name == "date" {
                    if let Expr::Lit(value) = &args[0] {
                        super::apply_fn(name, std::slice::from_ref(value))?;
                    }
                }
                args
            }
            Expr::Binary(op, lhs, rhs) => {
                if matches!(*op, "/" | "%") && matches!(**rhs, Expr::Lit(Lit::Num(0.0))) {
                    return Err("division by zero".into());
                }
                walk(lhs, spec, stack, budget)?;
                return walk(rhs, spec, stack, budget);
            }
            Expr::Unary(_, inner) => return walk(inner, spec, stack, budget),
            Expr::List(items) => items,
            _ => return Ok(()),
        };
        for e in args {
            walk(e, spec, stack, budget)?;
        }
        Ok(())
    }
    walk(expr, spec, &mut Vec::new(), &mut 512)
}

pub(super) fn checked(src: &str, spec: &BaseSpec) -> Result<Expr, String> {
    let expr = parse_expr(src).map_err(|e| format!("{src}: {e}"))?;
    validate(&expr, spec).map_err(|e| format!("{src}: {e}"))?;
    Ok(expr)
}

fn string(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn fields(map: &Mapping, accepts: impl Fn(&str, &Value) -> bool) -> Result<(), String> {
    for (key, value) in map {
        let name = key.as_str().ok_or("key")?;
        if !accepts(name, value) {
            return Err(name.to_string());
        }
    }
    Ok(())
}

pub(super) fn root(map: &Mapping, spec: &BaseSpec) -> Result<(), String> {
    fields(map, |k, v| match k {
        "filters" => true,
        "views" => v.is_sequence(),
        "formulas" | "summaries" => v
            .as_mapping()
            .is_some_and(|m| fields(m, |_, v| string(v)).is_ok()),
        "properties" => v.is_mapping(),
        _ => false,
    })?;
    if let Some(props) = map.get("properties").and_then(Value::as_mapping) {
        for (k, v) in props {
            let name = k.as_str().ok_or("properties")?;
            if name.starts_with("file.") || name.starts_with("formula.") {
                checked(name, spec)?;
            }
            fields(v.as_mapping().ok_or("properties")?, |key, v| {
                key == "displayName" && v.is_string()
            })
            .map_err(|key| format!("properties.{name}.{key}"))?;
        }
    }
    for (kind, formulas) in [("formula", &spec.formulas), ("summary", &spec.summaries)] {
        for (name, expr) in formulas {
            validate(expr, spec).map_err(|e| format!("{kind}.{name}: {e}"))?;
        }
    }
    Ok(())
}

fn key_spec(value: &Value, group: bool) -> Result<(), String> {
    if string(value) {
        return Ok(());
    }
    let m = value.as_mapping().ok_or("property")?;
    fields(m, |key, value| match key {
        "direction" => value
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("asc") || s.eq_ignore_ascii_case("desc")),
        "property" => string(value),
        "prop" => group && string(value),
        _ => false,
    })?;
    if !m.contains_key("property") && !m.contains_key("prop") {
        return Err("property".into());
    }
    Ok(())
}

pub(super) fn condition(
    map: Option<&Mapping>,
    spec: &BaseSpec,
    view: &ViewSpec,
) -> Result<Filter, String> {
    if let Some(e) = &spec.error {
        return Err(e.clone());
    }
    if !matches!(
        view.kind.as_str(),
        "table" | "list" | "cards" | "gallery" | "kanban" | "board" | "calendar" | "timeline"
    ) {
        return Err(format!("type: {}", view.kind));
    }
    if let Some(map) = map {
        fields(map, |k, v| match k {
            "type" | "name" | "date" | "dateProperty" | "date_property" | "property" | "image"
            | "imageProperty" | "image_property" => string(v),
            "order" => v.as_sequence().is_some_and(|s| s.iter().all(string)),
            "limit" => v.as_u64().is_some(),
            "imageFit" | "image_fit" => matches!(v.as_str(), Some("cover" | "contain")),
            "imageAspectRatio" | "image_aspect_ratio" => {
                v.as_f64().is_some_and(|n| n.is_finite() && n > 0.)
            }
            "columnSize" | "column_size" => v.as_mapping().is_some_and(|m| {
                fields(m, |_, v| {
                    v.as_f64().is_some_and(|n| n.is_finite() && n > 0.)
                })
                .is_ok()
            }),
            "summaries" => {
                view.kind == "table"
                    && v.as_mapping()
                        .is_some_and(|m| fields(m, |_, v| string(v)).is_ok())
            }
            "filters" | "sort" | "group_by" | "groupBy" | "group" => true,
            _ => false,
        })?;
        for key in ["sort", "group_by", "groupBy", "group"] {
            if let Some(v) = map.get(key) {
                let items = if key == "sort" {
                    v.as_sequence().map(Vec::as_slice)
                } else {
                    None
                };
                for item in items.unwrap_or(std::slice::from_ref(v)) {
                    key_spec(item, key != "sort").map_err(|e| format!("{key}.{e}"))?;
                }
            }
        }
    }
    for prop in view
        .columns
        .iter()
        .chain(view.group_by.iter())
        .chain(view.date_prop.iter())
        .chain(view.sort.iter().map(|k| &k.prop))
    {
        checked(prop, spec)?;
    }
    if let Some(image) = &view.image_prop {
        if image.contains('.') && !image.starts_with("note.") {
            return Err(format!("image: {image}"));
        }
    }
    for (prop, name) in &view.summaries {
        if (!view.columns.is_empty() && !view.columns.contains(prop))
            || (summarize_builtin(name, &[Lit::Num(1.)]).is_none()
                && !spec.summaries.contains_key(name))
        {
            return Err(format!("summaries.{prop}: {name}"));
        }
    }
    let filters = spec
        .filters
        .iter()
        .chain(view.filters.iter())
        .map(|f| Filter::parse(f, spec))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("filters: {e}"))?;
    Ok(Filter::All(filters))
}
