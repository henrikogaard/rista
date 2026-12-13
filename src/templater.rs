//! Template expansion: Obsidian core `{{…}}` variables plus a safe,
//! declarative subset of Templater's `<% tp.… %>` commands. No script
//! runs — `<%* … %>` blocks and unknown commands stay as written.

use chrono::{Datelike, NaiveDate, NaiveDateTime};

/// Looks up a note by name for `tp.file.include`.
pub type Include<'a> = &'a dyn Fn(&str) -> Option<String>;

pub const MAX_EXPANSION_BYTES: usize = 4 * 1024 * 1024;

/// What a template can read about the note it fills.
pub struct TemplateCtx<'a> {
    /// The note's title (file stem).
    pub title: &'a str,
    /// "Now" for `{{date}}` and `tp.date.now()` — a periodic note's own date.
    pub now: NaiveDateTime,
    /// Vault-relative path, e.g. `Projects/Plan.md`.
    pub rel_path: &'a str,
    /// Absolute path.
    pub abs_path: &'a str,
    /// Text whose frontmatter `tp.frontmatter.key` reads (the template
    /// itself when creating a note, the note when inserting).
    pub frontmatter: &'a str,
    pub clipboard: Option<&'a str>,
    /// The editor selection the template replaces (`tp.file.selection()`).
    pub selection: &'a str,
    /// `tp.file.include("[[Note]]")` → that note's text.
    pub include: Option<Include<'a>>,
    /// Answers to `prompts(…)`, in order.
    pub answers: &'a [String],
}

impl<'a> TemplateCtx<'a> {
    pub fn new(title: &'a str, now: NaiveDateTime) -> Self {
        Self {
            title,
            now,
            rel_path: "",
            abs_path: "",
            frontmatter: "",
            clipboard: None,
            selection: "",
            include: None,
            answers: &[],
        }
    }
}

/// An expanded template.
#[derive(Debug, Default, PartialEq)]
pub struct Expanded {
    pub text: String,
    /// Byte offset of the first `{{cursor}}` / `tp.file.cursor()`.
    pub cursor: Option<usize>,
    /// Variables, commands and scripts left as written.
    pub unsupported: usize,
    pub include_error: Option<IncludeError>,
}

/// A question a template asks before it expands.
#[derive(Debug, Clone, PartialEq)]
pub enum Prompt {
    /// `tp.system.prompt("Question", "default")`.
    Text { question: String, default: String },
    /// `tp.system.suggester(["Label", …], ["value", …], …, "Placeholder")`.
    Choice {
        labels: Vec<String>,
        values: Vec<String>,
        placeholder: String,
    },
}

/// The prompts `text` asks, in the order `expand` consumes answers.
pub fn prompts(text: &str) -> Vec<Prompt> {
    let mut out = Vec::new();
    for call in calls(text) {
        match (call.module.as_str(), call.name.as_str()) {
            ("system", "prompt") => out.push(Prompt::Text {
                question: arg_str(&call.args, 0).unwrap_or_default(),
                default: arg_str(&call.args, 1).unwrap_or_default(),
            }),
            ("system", "suggester") => {
                let labels = arg_list(&call.args, 0);
                let values = match call.args.get(1) {
                    Some(Arg::List(v)) => v.clone(),
                    _ => labels.clone(),
                };
                out.push(Prompt::Choice {
                    labels,
                    values,
                    placeholder: arg_str(&call.args, 3).unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    out
}

pub fn requires_interactive_context(text: &str) -> bool {
    calls(text).any(|call| {
        call.is_call
            && matches!(
                (call.module.as_str(), call.name.as_str()),
                ("system", "clipboard")
                    | ("system", "prompt")
                    | ("system", "suggester")
                    | ("file", "selection")
            )
    })
}

pub fn include_references(text: &str) -> Vec<String> {
    calls(text)
        .filter(|call| call.is_call && call.module == "file" && call.name == "include")
        .filter_map(|call| arg_str(&call.args, 0))
        .collect()
}

/// Static compatibility check for import previews. Never resolves a file or reads user data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diagnostic {
    Script,
    Unsupported,
    Malformed,
}

pub fn diagnostics(source: &str) -> Vec<Diagnostic> {
    tags(source)
        .filter_map(|tag| tag.expression.err())
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum IncludeError {
    Missing(String),
    Recursive(String),
}

enum Expression<'a> {
    Title,
    Date(&'a str),
    Cursor,
    Call(Call),
}

struct Tag<'a> {
    start: usize,
    end: usize,
    expression: Result<Expression<'a>, Diagnostic>,
    trim_before: bool,
    trim_after: bool,
}

// Scan each source once. In particular, a script or an unterminated tag owns
// its entire span, even if it contains another variable or prompt.
fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from
            + text.as_bytes()[from..]
                .windows(2)
                .position(|s| s == b"{{" || s == b"<%")?;
        let curly = text[start..].starts_with("{{");
        let rest = &text[start + 2..];
        let close = rest.find(if curly { "}}" } else { "%>" });
        let end = close.map_or(text.len(), |i| start + i + 4);
        from = end;
        let code = &rest[..close.unwrap_or(rest.len())];
        let expression = if close.is_none() {
            Err(Diagnostic::Malformed)
        } else if curly {
            let (name, format) = code
                .split_once(':')
                .map_or((code, None), |(n, f)| (n, Some(f.trim())));
            match (name.trim().to_ascii_lowercase().as_str(), format) {
                ("title", None) => Ok(Expression::Title),
                ("date" | "time", Some("")) => Err(Diagnostic::Malformed),
                ("date", f) => Ok(Expression::Date(f.unwrap_or("YYYY-MM-DD"))),
                ("time", f) => Ok(Expression::Date(f.unwrap_or("HH:mm"))),
                ("cursor", None) => Ok(Expression::Cursor),
                _ => Err(Diagnostic::Unsupported),
            }
        } else {
            let command = code.trim_matches(['-', '_']).trim();
            if command.starts_with('*') {
                Err(Diagnostic::Script)
            } else {
                parse_call(command)
                    .ok_or(Diagnostic::Unsupported)
                    .and_then(|call| {
                        call.check()?;
                        Ok(Expression::Call(call))
                    })
            }
        };
        Some(Tag {
            start,
            end,
            trim_before: expression.is_ok() && !curly && code.starts_with(['-', '_']),
            trim_after: expression.is_ok() && !curly && code.ends_with(['-', '_']),
            expression,
        })
    })
}

fn calls(source: &str) -> impl Iterator<Item = Call> + '_ {
    tags(source).filter_map(|tag| match tag.expression {
        Ok(Expression::Call(call)) => Some(call),
        _ => None,
    })
}

#[cfg(test)]
pub fn expand(text: &str, ctx: &TemplateCtx) -> Expanded {
    expand_bounded(text, ctx, usize::MAX).expect("unbounded template expansion")
}

pub fn expand_bounded(text: &str, ctx: &TemplateCtx, limit: usize) -> Result<Expanded, ()> {
    let mut expansion = Expansion {
        limit,
        stack: Vec::new(),
        remaining: 64,
        result: Expanded::default(),
    };
    expansion.render(text, ctx)?;
    Ok(expansion.result)
}

// Share one cursor, warning list, size limit and include budget across the tree.
// Only template sources enter render. Values and prompt answers are plain text.
struct Expansion {
    limit: usize,
    stack: Vec<String>,
    remaining: usize,
    result: Expanded,
}

impl Expansion {
    fn append(&mut self, value: &str) -> Result<(), ()> {
        if self.result.text.len().saturating_add(value.len()) > self.limit {
            return Err(());
        }
        self.result.text.push_str(value);
        Ok(())
    }

    fn render(&mut self, text: &str, ctx: &TemplateCtx) -> Result<(), ()> {
        let mut from = 0;
        // Included prompts use their own defaults, never an outer answer.
        let mut answers = if self.stack.is_empty() {
            ctx.answers
        } else {
            &[]
        }
        .iter();
        let start = self.result.text.len();
        for tag in tags(text) {
            self.append(&text[from..tag.start])?;
            let value = match tag.expression {
                Ok(Expression::Title) => Some(Value::Text(ctx.title.into())),
                Ok(Expression::Date(pattern)) => Some(Value::Text(fmt(ctx.now, pattern))),
                Ok(Expression::Cursor) => Some(Value::Cursor),
                Ok(Expression::Call(call)) => eval(&call, ctx, &mut answers),
                Err(_) => None,
            };
            from = tag.end;
            if tag.trim_before && value.is_some() {
                let out = &mut self.result.text;
                let trimmed = out[start..].trim_end_matches([' ', '\t']);
                let len = trimmed.strip_suffix('\n').unwrap_or(trimmed).len();
                out.truncate(start + len);
                self.result.cursor = self.result.cursor.map(|at| at.min(out.len()));
            }
            if tag.trim_after && value.is_some() {
                let rest = text[from..].trim_start_matches([' ', '\t']);
                from = text.len() - rest.strip_prefix('\n').unwrap_or(rest).len();
            }
            match value {
                Some(Value::Cursor) => {
                    self.result.cursor.get_or_insert(self.result.text.len());
                }
                Some(Value::Text(s)) => self.append(&s)?,
                Some(Value::Include(name)) => {
                    let error = if self.stack.len() >= 5
                        || self.stack.contains(&name)
                        || self.remaining == 0
                    {
                        IncludeError::Recursive(name)
                    } else {
                        // A failed lookup can also traverse the whole vault.
                        self.remaining -= 1;
                        if let Some(source) = ctx.include.and_then(|include| include(&name)) {
                            self.stack.push(name);
                            self.render(&source, ctx)?;
                            self.stack.pop();
                            continue;
                        }
                        IncludeError::Missing(name)
                    };
                    self.result.include_error.get_or_insert(error);
                    self.result.unsupported += 1;
                    self.append(&text[tag.start..tag.end])?;
                }
                None => {
                    self.result.unsupported += 1;
                    self.append(&text[tag.start..tag.end])?;
                }
            }
        }
        self.append(&text[from..])
    }
}

fn fmt(dt: NaiveDateTime, format: &str) -> String {
    crate::bases::format_moment(dt, format)
}

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Str(String),
    Num(f64),
    Bool(bool),
    List(Vec<String>),
    /// `tp.file.title` and other property reads used as arguments.
    Prop(String, String),
    Null,
}

struct Call {
    module: String,
    name: String,
    args: Vec<Arg>,
    is_call: bool,
}

impl Call {
    // Keep the import scan, prompt collection and rendering on the same subset.
    fn check(&self) -> Result<(), Diagnostic> {
        let args = self.args.as_slice();
        let valid = match (self.module.as_str(), self.name.as_str(), self.is_call) {
            ("file", "title", false) => true,
            ("frontmatter", key, false) => !key.is_empty(),
            ("file", "include", true) => matches!(args, [Arg::Str(_) | Arg::Prop(..)]),
            ("file", "folder" | "path", true) => matches!(args, [] | [Arg::Bool(_)]),
            ("file", "cursor", true) => matches!(args, [] | [Arg::Num(_)]),
            ("file", "selection", true) | ("system", "clipboard", true) => args.is_empty(),
            ("file", "creation_date" | "last_modified_date", true) => args.len() <= 1,
            ("system", "prompt", true) => args.len() <= 4,
            ("system", "suggester", true) => {
                matches!(args.first(), Some(Arg::List(v)) if !v.is_empty())
            }
            ("date", "now" | "today" | "tomorrow" | "yesterday", true) => args.len() <= 4,
            ("date", "weekday", true) => matches!(args.get(1), Some(Arg::Num(_))),
            _ => return Err(Diagnostic::Unsupported),
        };
        valid.then_some(()).ok_or(Diagnostic::Malformed)
    }
}

/// `tp.module.name(args…)`, `tp.module.name`, or `tp.frontmatter["key"]`.
fn parse_call(code: &str) -> Option<Call> {
    let rest = code.trim().strip_prefix("tp.")?;
    let dot = rest.find(['.', '['])?;
    let module = rest[..dot].to_string();
    let rest = rest[dot..].trim_start_matches('.');
    if let Some(key) = rest.strip_prefix('[') {
        let key = key.strip_suffix(']')?;
        let mut p = Parser { s: key, i: 0 };
        let Arg::Str(key) = p.arg()? else {
            return None;
        };
        return (p.done()).then_some(Call {
            module,
            name: key,
            args: Vec::new(),
            is_call: false,
        });
    }
    let name_len = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let name = rest[..name_len].to_string();
    let tail = rest[name_len..].trim();
    if tail.is_empty() {
        return Some(Call {
            module,
            name,
            args: Vec::new(),
            is_call: false,
        });
    }
    let inner = tail.strip_prefix('(')?.strip_suffix(')')?;
    let mut p = Parser { s: inner, i: 0 };
    let mut args = Vec::new();
    p.ws();
    while !p.done() {
        args.push(p.arg()?);
        p.ws();
        if p.peek() == Some(',') {
            p.i += 1;
            p.ws();
        } else if !p.done() {
            return None;
        }
    }
    Some(Call {
        module,
        name,
        args,
        is_call: true,
    })
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += self.peek().unwrap().len_utf8();
        }
    }
    fn done(&mut self) -> bool {
        self.ws();
        self.i >= self.s.len()
    }
    fn string(&mut self) -> Option<String> {
        let quote = self.peek()?;
        self.i += 1;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            self.i += c.len_utf8();
            match c {
                '\\' => {
                    let next = self.peek()?;
                    self.i += next.len_utf8();
                    out.push(match next {
                        'n' => '\n',
                        't' => '\t',
                        c => c,
                    });
                }
                c if c == quote => return Some(out),
                c => out.push(c),
            }
        }
        None
    }
    fn arg(&mut self) -> Option<Arg> {
        self.ws();
        match self.peek()? {
            '"' | '\'' | '`' => self.string().map(Arg::Str),
            '[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.peek() == Some(']') {
                        self.i += 1;
                        return Some(Arg::List(items));
                    }
                    if !matches!(self.peek()?, '"' | '\'' | '`') {
                        return None;
                    }
                    items.push(self.string()?);
                    self.ws();
                    if self.peek() == Some(',') {
                        self.i += 1;
                    } else if self.peek() != Some(']') {
                        return None;
                    }
                }
            }
            _ => {
                let end = self.s[self.i..]
                    .find([',', ')', ']'])
                    .map_or(self.s.len(), |e| self.i + e);
                let word = self.s[self.i..end].trim();
                self.i = end;
                Some(match word {
                    "true" => Arg::Bool(true),
                    "false" => Arg::Bool(false),
                    "null" | "undefined" => Arg::Null,
                    w => match w.parse::<f64>() {
                        Ok(n) => Arg::Num(n),
                        Err(_) => {
                            let call = parse_call(w)?;
                            if call.is_call {
                                return None;
                            }
                            Arg::Prop(call.module, call.name)
                        }
                    },
                })
            }
        }
    }
}

fn arg_str(args: &[Arg], ix: usize) -> Option<String> {
    match args.get(ix)? {
        Arg::Str(s) => Some(s.clone()),
        Arg::Num(n) => Some(n.to_string()),
        _ => None,
    }
}

fn arg_list(args: &[Arg], ix: usize) -> Vec<String> {
    match args.get(ix) {
        Some(Arg::List(v)) => v.clone(),
        _ => Vec::new(),
    }
}

// ------------------------------------------------------------------
// Evaluation
// ------------------------------------------------------------------

enum Value {
    Text(String),
    Cursor,
    Include(String),
}

fn eval<'a>(
    call: &Call,
    ctx: &TemplateCtx,
    answers: &mut impl Iterator<Item = &'a String>,
) -> Option<Value> {
    // Arguments that are property reads (`tp.file.title`) resolve first.
    let args: Vec<Arg> = call
        .args
        .iter()
        .map(|a| match a {
            Arg::Prop(m, n) => prop(m, n, ctx).map_or(Arg::Null, Arg::Str),
            a => a.clone(),
        })
        .collect();
    let text = |s: String| Some(Value::Text(s));
    let format = |ix: usize, default: &str| arg_str(&args, ix).unwrap_or_else(|| default.into());
    let date = |offset_days: i64| {
        let base = reference_date(&args, ctx.now);
        base.checked_add_signed(chrono::Duration::days(offset_days))
    };
    match (call.module.as_str(), call.name.as_str(), call.is_call) {
        ("date", "now", true) => {
            let base = reference_date(&args, ctx.now);
            let shifted = match args.get(1) {
                Some(Arg::Num(days)) => {
                    base.checked_add_signed(chrono::Duration::try_days(*days as i64)?)
                }
                Some(Arg::Str(iso)) => shift_iso(base, iso),
                _ => Some(base),
            }?;
            text(fmt(shifted, &format(0, "YYYY-MM-DD")))
        }
        ("date", "today", true) => text(fmt(ctx.now, &format(0, "YYYY-MM-DD"))),
        ("date", "tomorrow", true) => text(fmt(date(1)?, &format(0, "YYYY-MM-DD"))),
        ("date", "yesterday", true) => text(fmt(date(-1)?, &format(0, "YYYY-MM-DD"))),
        ("date", "weekday", true) => {
            let Some(Arg::Num(day)) = args.get(1) else {
                return None;
            };
            let base = reference_date(&args, ctx.now);
            let monday = base.checked_sub_signed(chrono::Duration::days(
                base.weekday().num_days_from_monday() as i64,
            ))?;
            text(fmt(
                monday.checked_add_signed(chrono::Duration::try_days(*day as i64)?)?,
                &format(0, "YYYY-MM-DD"),
            ))
        }
        ("file", "cursor", true) => Some(Value::Cursor),
        ("file", kind @ ("creation_date" | "last_modified_date"), true) => {
            // The file's own timestamps; "now" for a note not yet written.
            let stamp = std::fs::metadata(ctx.abs_path)
                .and_then(|m| {
                    if kind == "creation_date" {
                        m.created()
                    } else {
                        m.modified()
                    }
                })
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
                .unwrap_or(ctx.now);
            text(fmt(stamp, &format(0, "YYYY-MM-DD HH:mm")))
        }
        ("file", "folder", true) => {
            let relative = matches!(args.first(), Some(Arg::Bool(true)));
            let folder = ctx.rel_path.rsplit_once('/').map_or("", |(f, _)| f);
            text(if relative {
                folder.to_string()
            } else {
                folder.rsplit('/').next().unwrap_or_default().to_string()
            })
        }
        ("file", "path", true) => {
            let relative = matches!(args.first(), Some(Arg::Bool(true)));
            text(if relative { ctx.rel_path } else { ctx.abs_path }.to_string())
        }
        ("file", "selection", true) => text(ctx.selection.to_string()),
        ("file", "include", true) => {
            let link = arg_str(&args, 0)?;
            let name = link.trim().trim_start_matches("[[").trim_end_matches("]]");
            Some(Value::Include(name.to_owned()))
        }
        ("system", "clipboard", true) => text(ctx.clipboard?.to_string()),
        ("system", "prompt", true) => {
            let default = arg_str(&args, 1).unwrap_or_default();
            text(answers.next().cloned().unwrap_or(default))
        }
        ("system", "suggester", true) => text(answers.next().cloned().unwrap_or_default()),
        (module, name, false) => prop(module, name, ctx).map(Value::Text),
        _ => None,
    }
}

/// Property reads: `tp.file.title`, `tp.frontmatter.key`.
fn prop(module: &str, name: &str, ctx: &TemplateCtx) -> Option<String> {
    match (module, name) {
        ("file", "title") => Some(ctx.title.to_string()),
        ("frontmatter", key) => frontmatter_value(ctx.frontmatter, key),
        _ => None,
    }
}

/// `tp.date.*`'s optional `reference, reference_format` arguments
/// (positions 2 and 3): a date string parsed with that Moment format.
fn reference_date(args: &[Arg], now: NaiveDateTime) -> NaiveDateTime {
    let (Some(reference), Some(format)) = (arg_str(args, 2), arg_str(args, 3)) else {
        return now;
    };
    NaiveDate::parse_from_str(&reference, &crate::bases::moment_to_chrono(&format))
        .map(|d| d.and_time(now.time()))
        .unwrap_or(now)
}

/// ISO-8601 durations as `tp.date.now` offsets: `P1D`, `-P1W`, `P-1M`, `P1Y2M`.
fn shift_iso(base: NaiveDateTime, iso: &str) -> Option<NaiveDateTime> {
    let iso = iso.trim();
    let (sign, rest) = match iso.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, iso),
    };
    let mut rest = rest.strip_prefix('P')?;
    let mut out = base;
    while !rest.is_empty() {
        let num_len = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '-'))
            .unwrap_or(rest.len());
        let n: i64 = rest[..num_len].parse().ok()?;
        let n = n.checked_mul(sign)?;
        let unit = rest[num_len..].chars().next()?;
        let months = |m: i64| {
            let step = chrono::Months::new(m.unsigned_abs().try_into().ok()?);
            if m >= 0 {
                out.checked_add_months(step)
            } else {
                out.checked_sub_months(step)
            }
        };
        out = match unit {
            'D' => out.checked_add_signed(chrono::Duration::try_days(n)?)?,
            'W' => out.checked_add_signed(chrono::Duration::try_weeks(n)?)?,
            'M' => months(n)?,
            'Y' => months(n.checked_mul(12)?)?,
            _ => return None,
        };
        rest = &rest[num_len + 1..];
    }
    Some(out)
}

/// A frontmatter value as text — lists join with `, `.
fn frontmatter_value(text: &str, key: &str) -> Option<String> {
    let (yaml, _) = split_frontmatter(text)?;
    let map: serde_yaml::Mapping = serde_yaml::from_str(yaml).ok()?;
    let value = map.get(serde_yaml::Value::String(key.to_string()))?;
    Some(match value {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Sequence(items) => items
            .iter()
            .filter_map(|v| match v {
                serde_yaml::Value::String(s) => Some(s.clone()),
                serde_yaml::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => return None,
    })
}

// ------------------------------------------------------------------
// Frontmatter merge
// ------------------------------------------------------------------

/// `(yaml, body)` when `text` opens with a `---` frontmatter block.
pub fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some((&rest[..at], &rest[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

/// Top-level `key:` blocks of a YAML frontmatter body, each with its
/// continuation lines (indented lines and `- item` lists).
fn key_blocks(yaml: &str) -> Vec<(String, &str)> {
    let mut blocks: Vec<(String, usize, usize)> = Vec::new();
    let mut at = 0;
    for line in yaml.split_inclusive('\n') {
        let starts_key = !line.starts_with([' ', '\t', '-', '#']) && line.contains(':');
        if starts_key {
            let key = line[..line.find(':').unwrap_or(0)]
                .trim()
                .trim_matches(['"', '\''])
                .to_string();
            blocks.push((key, at, at + line.len()));
        } else if let Some(last) = blocks.last_mut() {
            last.2 = at + line.len();
        }
        at += line.len();
    }
    blocks
        .into_iter()
        .map(|(key, s, e)| (key, &yaml[s..e]))
        .collect()
}

/// Inserting a template that has frontmatter into `doc`: the note's
/// frontmatter gains the template's keys it lacks (the note's values
/// win), and only the template's body goes in at the caret. Returns
/// `(frontmatter edit, body)` — the edit replaces a byte range of `doc`
/// (or inserts a new block at 0).
pub fn merge_into(doc: &str, template: &str) -> (Option<(std::ops::Range<usize>, String)>, String) {
    let Some((tpl_yaml, tpl_body)) = split_frontmatter(template) else {
        return (None, template.to_string());
    };
    let body = tpl_body.trim_start_matches('\n').to_string();
    match split_frontmatter(doc) {
        Some((doc_yaml, _)) => {
            let have: Vec<String> = key_blocks(doc_yaml).into_iter().map(|(k, _)| k).collect();
            let mut added = String::new();
            for (key, block) in key_blocks(tpl_yaml) {
                if !have.contains(&key) {
                    added.push_str(block);
                    if !block.ends_with('\n') {
                        added.push('\n');
                    }
                }
            }
            if added.is_empty() {
                return (None, body);
            }
            // Right before the closing `---`.
            let yaml_start = doc.find('\n').map_or(0, |i| i + 1);
            let at = yaml_start + doc_yaml.len();
            (Some((at..at, added)), body)
        }
        None => (Some((0..0, format!("---\n{tpl_yaml}---\n\n"))), body),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 10, 9)
            .unwrap()
            .and_hms_opt(8, 3, 0)
            .unwrap()
    }

    fn run(text: &str) -> Expanded {
        let ctx = TemplateCtx {
            rel_path: "Projects/Q4/Plan.md",
            abs_path: "/v/Projects/Q4/Plan.md",
            frontmatter: "---\nstatus: draft\ntags:\n  - a\n  - b\n---\n",
            clipboard: Some("CLIP"),
            selection: "picked",
            ..TemplateCtx::new("Plan", now())
        };
        expand(text, &ctx)
    }

    #[test]
    fn core_variables_formats_and_cursor() {
        let out = run("# {{title}}\n{{date}} {{time}} · {{date:dddd D. MMMM}} · {{ time : HH[h]mm }}\n{{cursor}}x{{cursor}}");
        assert_eq!(
            out.text,
            "# Plan\n2026-10-09 08:03 · Friday 9. October · 08h03\nx"
        );
        assert_eq!(out.cursor, Some(out.text.len() - 1));
    }

    #[test]
    fn templater_dates() {
        assert_eq!(run("<% tp.date.now() %>").text, "2026-10-09");
        assert_eq!(
            run("<% tp.date.now(\"YYYY-MM-DD\", 7) %>").text,
            "2026-10-16"
        );
        assert_eq!(
            run("<% tp.date.now('YYYY-MM-DD', \"P-1M\") %>").text,
            "2026-09-09"
        );
        assert_eq!(run("<% tp.date.now(\"Do\", \"-P1W\") %>").text, "2nd");
        assert_eq!(
            run("<% tp.date.tomorrow(\"DD\") %> <% tp.date.yesterday(\"DD\") %>").text,
            "10 08"
        );
        assert_eq!(run("<% tp.date.weekday(\"ddd D\", 0) %>").text, "Mon 5");
        assert_eq!(
            run("<% tp.date.now(\"YYYY-MM-DD\", 1, \"2026-01-31\", \"YYYY-MM-DD\") %>").text,
            "2026-02-01"
        );
    }

    #[test]
    fn templater_file_frontmatter_and_system() {
        assert_eq!(
            run("<% tp.file.title %>|<% tp.file.folder() %>|<% tp.file.folder(true) %>|<% tp.file.path(true) %>").text,
            "Plan|Q4|Projects/Q4|Projects/Q4/Plan.md"
        );
        assert_eq!(
            run("<% tp.frontmatter.status %> <% tp.frontmatter[\"tags\"] %>").text,
            "draft a, b"
        );
        assert_eq!(run("<% tp.system.clipboard() %>").text, "CLIP");
        assert_eq!(run("> <% tp.file.selection() %>").text, "> picked");
        // A file that doesn't exist yet: "now".
        assert_eq!(
            run("<% tp.file.creation_date(\"YYYY-MM-DD\") %>").text,
            "2026-10-09"
        );
        let out = run("a <% tp.file.cursor(1) %>b");
        assert_eq!((out.text.as_str(), out.cursor), ("a b", Some(2)));
    }

    #[test]
    fn unsupported_and_scripts_stay_as_written() {
        let out = run("<%* tR += 'x' %> <% tp.web.daily_quote() %> <% 1 + 1 %>");
        assert_eq!(
            out.text,
            "<%* tR += 'x' %> <% tp.web.daily_quote() %> <% 1 + 1 %>"
        );
        assert_eq!(out.unsupported, 3);
        assert_eq!(run("{{weather}} {{date").text, "{{weather}} {{date");
    }

    #[test]
    fn static_diagnostics_and_expansion_agree_on_inert_syntax() {
        let source = "{{title}}<% tp.system.prompt('Name') %><%* tR += '{{date}}' %><% tp.web.foo() %>{{unknown}}<% tp.file.include() %>{{title";
        assert_eq!(
            diagnostics(source),
            [
                Diagnostic::Script,
                Diagnostic::Unsupported,
                Diagnostic::Unsupported,
                Diagnostic::Malformed,
                Diagnostic::Malformed
            ]
        );
        assert_eq!(run(source).unsupported, 5);
        assert!(diagnostics("<% tp.file.include('[[Note]]') %> {{time:HH:mm}}").is_empty());
        assert_eq!(
            run("<% tp.date.now('YYYY', 1, 'ø2026-01-01', 'øYYYY-MM-DD') %>").text,
            "2026"
        );
    }

    #[test]
    fn includes_stop_at_cycles_and_report_the_missing_name() {
        let loop_tag = "<% tp.file.include('Loop') %>";
        let include = |name: &str| (name == "Loop").then(|| format!("x{loop_tag}"));
        let ctx = TemplateCtx {
            include: Some(&include),
            ..TemplateCtx::new("Title", now())
        };
        let out = expand(loop_tag, &ctx);
        assert_eq!(out.text, format!("x{loop_tag}"));
        assert_eq!(
            out.include_error,
            Some(IncludeError::Recursive("Loop".into()))
        );
        assert_eq!(
            expand("<% tp.file.include('[[Absent]]') %>", &ctx).include_error,
            Some(IncludeError::Missing("Absent".into()))
        );
    }

    #[test]
    fn script_tags_never_ask_questions_or_change_their_contents() {
        let script = "<%* tp.system.prompt('Secret?') %>";
        assert!(prompts(script).is_empty());
        for text in [script, "<%-* tp.file.title %>", "<%* broken {{title}}"] {
            assert_eq!(run(text).text, text);
        }
    }

    #[test]
    fn nested_includes_report_unsupported_tags_and_preserve_the_first_cursor() {
        let include = |name: &str| match name {
            "First" => Some("ø<% tp.file.include('Second') %>".to_owned()),
            "Second" => Some("{{cursor}}<%* tp.file.title %>".to_owned()),
            _ => None,
        };
        let ctx = TemplateCtx {
            include: Some(&include),
            ..TemplateCtx::new("Title", now())
        };
        let out = expand("A<% tp.file.include('First') %>", &ctx);
        assert_eq!(out.cursor, Some("Aø".len()));
        assert_eq!(out.unsupported, 1);
        assert_eq!(out.text, "Aø<%* tp.file.title %>");
    }

    #[test]
    fn includes_use_prompt_defaults_and_leave_outer_answers_literal() {
        let include = |_: &str| Some("<% tp.system.prompt('Nested', 'default') %>".into());
        let ctx = TemplateCtx {
            include: Some(&include),
            answers: &["{{title}}".into()],
            ..TemplateCtx::new("Title", now())
        };
        let source = "<% tp.file.include('First') %> | <% tp.system.prompt('Outer') %>";
        assert_eq!(prompts(source).len(), 1);
        assert_eq!(expand(source, &ctx).text, "default | {{title}}");
    }

    #[test]
    fn failed_include_lookups_also_count_towards_the_limit() {
        let calls = std::cell::Cell::new(0);
        let missing = |_: &str| {
            calls.set(calls.get() + 1);
            None
        };
        let ctx = TemplateCtx {
            include: Some(&missing),
            ..TemplateCtx::new("Title", now())
        };
        let source = "<% tp.file.include('Missing') %>".repeat(65);
        assert!(expand(&source, &ctx).include_error.is_some());
        assert_eq!(calls.get(), 64);
    }

    #[test]
    fn invalid_date_offsets_are_preserved_without_overflow() {
        for tag in [
            "<% tp.date.now('YY', 1e30) %>",
            "<% tp.date.now('YY', 'P99999999999999999Y') %>",
        ] {
            assert_eq!(run(tag).text, tag);
        }
    }

    #[test]
    fn whitespace_control_trims_newlines() {
        assert_eq!(run("a\n<%- tp.file.title -%>\nb").text, "aPlanb");
    }

    #[test]
    fn prompts_are_listed_and_answered_in_order() {
        let text = "<% tp.system.prompt(\"Who?\", \"me\") %>-<% tp.system.suggester([\"High\", \"Low\"], [\"h\", \"l\"]) %>";
        assert_eq!(
            prompts(text),
            vec![
                Prompt::Text {
                    question: "Who?".into(),
                    default: "me".into()
                },
                Prompt::Choice {
                    labels: vec!["High".into(), "Low".into()],
                    values: vec!["h".into(), "l".into()],
                    placeholder: String::new(),
                },
            ]
        );
        let answers = vec!["Ann".to_string(), "l".to_string()];
        let ctx = TemplateCtx {
            answers: &answers,
            ..TemplateCtx::new("t", now())
        };
        assert_eq!(expand(text, &ctx).text, "Ann-l");
        assert_eq!(run(text).text, "me-");
    }

    #[test]
    fn includes_expand_recursively() {
        let include = |name: &str| (name == "Footer").then(|| "— {{title}}".to_string());
        let ctx = TemplateCtx {
            include: Some(&include),
            ..TemplateCtx::new("Plan", now())
        };
        assert_eq!(
            expand("Body\n<% tp.file.include(\"[[Footer]]\") %>", &ctx).text,
            "Body\n— Plan"
        );
    }

    #[test]
    fn bounded_expansion_rejects_oversized_include_output() {
        let include = |_name: &str| Some("expanded".repeat(32));
        let ctx = TemplateCtx {
            include: Some(&include),
            ..TemplateCtx::new("Plan", now())
        };

        assert!(expand_bounded("<% tp.file.include(\"[[Footer]]\") %>", &ctx, 64).is_err());
    }

    #[test]
    fn bounded_expansion_rejects_large_include_output() {
        let include = |name: &str| (name == "Large").then(|| "0123456789".repeat(100));
        let ctx = TemplateCtx {
            include: Some(&include),
            ..TemplateCtx::new("Plan", now())
        };
        assert!(expand_bounded("<% tp.file.include(\"[[Large]]\") %>", &ctx, 32).is_err());
    }

    #[test]
    fn template_frontmatter_merges_into_the_note() {
        let doc = "---\nstatus: done\n---\n\nText";
        let tpl = "---\nstatus: draft\ntags:\n- meeting\n---\n\n## Notes\n";
        let (edit, body) = merge_into(doc, tpl);
        assert_eq!(edit, Some((17..17, "tags:\n- meeting\n".to_string())));
        assert_eq!(body, "## Notes\n");
        let (edit, _) = merge_into("Plain", tpl);
        assert_eq!(
            edit,
            Some((
                0..0,
                "---\nstatus: draft\ntags:\n- meeting\n---\n\n".to_string()
            ))
        );
        assert_eq!(
            merge_into(doc, "no frontmatter"),
            (None, "no frontmatter".to_string())
        );
    }

    #[test]
    fn file_dates_come_from_the_file() {
        let path = std::env::temp_dir().join(format!("rista-tpl-{}.md", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        let abs = path.to_string_lossy().to_string();
        let ctx = TemplateCtx {
            abs_path: &abs,
            ..TemplateCtx::new("t", now())
        };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        assert_eq!(
            expand("<% tp.file.last_modified_date(\"YYYY-MM-DD\") %>", &ctx).text,
            today
        );
        let _ = std::fs::remove_file(path);
    }
}
