//! Disk-only reports and conditional edits share the same note identity.
//! The editor still owns dirty-buffer checks when it handles a forwarded edit.
use super::*;
use crate::{properties, search_query, task_plan};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

#[cfg(test)]
mod tests;

// An opaque optimistic concurrency token, not a persistent ID. Hash the note
// once even when it holds thousands of tasks. Include the root separately so
// opening a subfolder as a different vault cannot reuse its parent's token.
fn snapshot(root: &Path, path: &Path, bytes: &[u8]) -> DefaultHasher {
    let mut state = DefaultHasher::new();
    (root, path, bytes).hash(&mut state);
    state
}

fn revision(mut state: DefaultHasher, line: Option<usize>) -> String {
    line.hash(&mut state);
    format!("{:016x}", state.finish())
}

fn relative(root: &Path, path: &Path) -> Result<String, CliError> {
    path.strip_prefix(root)
        .ok()
        .filter(|path| path.to_str().is_some())
        .map(crate::native_path::portable)
        .ok_or_else(|| {
            CliError::new(
                format!(
                    "Expected a UTF-8 note path inside the vault: {}",
                    path.display()
                ),
                format!("Forventet en UTF-8-notatsti i hvelvet: {}", path.display()),
            )
        })
}

#[derive(Serialize)]
struct Note {
    path: String,
    revision: String,
    properties: BTreeMap<String, serde_yaml::Value>,
    tags: Vec<String>,
}

pub(super) fn query(vault: &Path, expression: &str, json: bool) -> Result<Vec<String>, CliError> {
    let options = search_query::EvaluationOptions::default();
    let query = search_query::parse_query(expression)
        .and_then(|query| search_query::compile_query(&query, options))
        .map_err(|error| CliError::new(error.message(false), error.message(true)))?;
    let root = canonical_vault(vault)?;
    let mut rows = Vec::new();
    for path in walk_files(&root)?.into_iter().filter(|p| is_markdown(p)) {
        let text = read_bounded_note(&path)?;
        let props = properties::properties(&text);
        let tags = search_query::extract_tags(&text, &props);
        let doc = search_query::SearchDocument::new(&path, relative(&root, &path)?, text)
            .with_metadata(props, tags);
        if search_query::evaluate_compiled(&query, &doc, options).matched {
            let bytes = doc.content.as_deref().unwrap_or_default().as_bytes();
            rows.push(Note {
                path: doc.relative_path,
                revision: revision(snapshot(&root, &path, bytes), None),
                properties: doc.properties.into_iter().collect(),
                tags: doc.tags,
            });
        }
    }
    if json {
        json_results(rows)
    } else {
        Ok(rows
            .into_iter()
            .map(|row| format!("{}  [{}]", row.path, row.revision))
            .collect())
    }
}

#[derive(Serialize)]
struct Task {
    path: String,
    line: usize,
    revision: String,
    text: String,
    due: Option<String>,
    priority: &'static str,
    repeat: &'static str,
    reminder: Option<String>,
}

pub(super) fn tasks(vault: &Path, filter: &str, json: bool) -> Result<Vec<String>, CliError> {
    let root = canonical_vault(vault)?;
    let needle = filter.to_lowercase();
    let path_needle = crate::native_path::portable(Path::new(&needle));
    let mut rows = Vec::new();
    for path in walk_files(&root)?.into_iter().filter(|p| is_markdown(p)) {
        let text = read_bounded_note(&path)?;
        let relative = relative(&root, &path)?;
        let state = snapshot(&root, &path, text.as_bytes());
        let matches_path = relative.to_lowercase().contains(&path_needle);
        for (line, text) in properties::open_task_lines(&text) {
            if !matches_path && !text.to_lowercase().contains(&needle) {
                continue;
            }
            let plan = task_plan::split(&text).1;
            rows.push(Task {
                path: relative.clone(),
                line,
                revision: revision(state.clone(), Some(line)),
                text,
                due: plan.map(|p| p.due.to_string()),
                priority: match plan.map(|p| p.priority).unwrap_or_default() {
                    task_plan::Priority::High => "high",
                    task_plan::Priority::Normal => "normal",
                    task_plan::Priority::Low => "low",
                },
                repeat: match plan.map(|p| p.repeat).unwrap_or_default() {
                    task_plan::Repeat::Daily => "daily",
                    task_plan::Repeat::Weekly => "weekly",
                    task_plan::Repeat::Monthly => "monthly",
                    task_plan::Repeat::Once => "once",
                },
                reminder: plan
                    .and_then(|p| p.reminder)
                    .map(|time| time.format("%H:%M").to_string()),
            });
        }
    }
    if json {
        json_results(rows)
    } else {
        Ok(rows
            .into_iter()
            .map(|row| {
                format!(
                    "{}:{}  {}  [{}]",
                    row.path, row.line, row.text, row.revision
                )
            })
            .collect())
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Edit {
    pub(super) vault: PathBuf,
    note: PathBuf,
    change: Change,
    expect: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
enum Change {
    Task { line: usize, action: String },
    Template { name: String },
}

pub(super) fn invalid_revision() -> CliError {
    CliError::new(
        "Pass --expect with the revision from 'tasks' or 'query'.",
        "Bruk --expect med versjonen fra «tasks» eller «query».",
    )
}

fn stale() -> CliError {
    CliError::new(
        "The vault, note or task changed. Check the path and run 'tasks' or 'query' again.",
        "Hvelvet, notatet eller oppgaven er endret. Sjekk stien og kjør «tasks» eller «query» igjen.",
    )
}

impl Edit {
    pub(super) fn parse(
        vault: PathBuf,
        note: PathBuf,
        line: Option<&str>,
        value: &str,
        expect: &str,
    ) -> Result<Self, CliError> {
        if expect.len() != 16 || !expect.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid_revision());
        }
        if vault.as_os_str().is_empty() || note.to_str().is_none() || value.trim().is_empty() {
            return Err(CliError::new(
                "Specify a vault, UTF-8 note path and task action or template name.",
                "Oppgi hvelv, notatsti i UTF-8 og oppgavehandling eller malnavn.",
            ));
        }
        let change = if let Some(line) = line {
            let line = line
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| {
                    CliError::new(
                        "Use a positive line number from 'tasks'.",
                        "Bruk et positivt linjenummer fra «tasks».",
                    )
                })?;
            if value != "complete" {
                parse_plan(value)?;
            }
            Change::Task {
                line,
                action: value.into(),
            }
        } else {
            Change::Template { name: value.into() }
        };
        Ok(Self {
            vault,
            note,
            change,
            expect: expect.into(),
        })
    }

    pub(crate) fn confirmation(&self, language: Language) -> (&'static str, &'static str, String) {
        match &self.change {
            Change::Task { line, action } => (
                language.text("Update this task?", "Oppdatere denne oppgaven?"),
                language.text("Update", "Oppdater"),
                format!("{} {line} · {action}", language.text("Line", "Linje")),
            ),
            Change::Template { name } => (
                language.text("Apply this template?", "Bruke denne malen?"),
                language.text("Apply", "Bruk"),
                name.clone(),
            ),
        }
    }

    pub(super) fn destination(&self) -> Result<(PathBuf, PathBuf), CliError> {
        let root = canonical_vault(&self.vault)?;
        if self.note.is_absolute() {
            return Err(CliError::new(
                "Use the vault-relative path from 'tasks' or 'query'.",
                "Bruk den hvelvrelative stien fra «tasks» eller «query».",
            ));
        }
        let path = note_path(&root, &self.note, false)?;
        validate_markdown_destination(&path)?;
        validate_destination(&root, &path, true)?;
        if !path.is_file() {
            return Err(CliError::new(
                format!("Note not found: {}", path.display()),
                format!("Fant ikke notatet: {}", path.display()),
            ));
        }
        Ok((root, path))
    }

    pub(super) fn write(
        &self,
        settings: &Settings,
        now: NaiveDateTime,
    ) -> Result<PathBuf, CliError> {
        let (root, path) = self.destination()?;
        update_atomically(&root, &path, true, |bytes| {
            let line = match &self.change {
                Change::Task { line, .. } => Some(*line),
                Change::Template { .. } => None,
            };
            if revision(snapshot(&root, &path, bytes), line) != self.expect {
                return Err(stale());
            }
            let note = std::str::from_utf8(bytes).map_err(|_| stale())?;
            let updated = match &self.change {
                Change::Task { line, action } => change_task(note, *line, action, now)?,
                Change::Template { name } => {
                    let settings = settings.clone().for_vault(Some(&root));
                    let source =
                        configured_template_path(&root, &settings.templates_dir, name, false)?;
                    let template = read_bounded_note(&source)?;
                    if crate::templater::diagnostics(&template)
                        .contains(&crate::templater::Diagnostic::Malformed)
                    {
                        return Err(CliError::new(
                            format!("Fix malformed template tags in '{}'.", source.display()),
                            format!("Rett ugyldige malkoder i «{}».", source.display()),
                        ));
                    }
                    let expanded = expand_cli_template(&root, &path, &template, Some(note), now)?;
                    insert_template(note, &expanded)?
                }
            };
            Ok(updated.into_bytes())
        })?;
        Ok(path)
    }
}

fn parse_plan(action: &str) -> Result<Option<task_plan::Plan>, CliError> {
    if action == "clear" {
        return Ok(None);
    }
    task_plan::Plan::parse(action).map(Some).ok_or_else(|| {
        CliError::new(
            "Use 'complete', 'clear' or a plan such as '2027-03-01 high weekly 09:00'.",
            "Bruk «complete», «clear» eller en plan som «2027-03-01 high weekly 09:00».",
        )
    })
}

fn change_task(
    note: &str,
    line: usize,
    action: &str,
    now: NaiveDateTime,
) -> Result<String, CliError> {
    let (_, expected) = properties::open_task_lines(note)
        .into_iter()
        .find(|(n, _)| *n == line)
        .ok_or_else(stale)?;
    let (range, replacement) = if action == "complete" {
        match task_plan::recurrence_edit(note, line, now.date()).map_err(|()| {
            CliError::new(
                "The next date is out of range, or the task repeats on a rule Rísta cannot move. Change the plan first.",
                "Neste dato er utenfor gyldig område, eller oppgaven gjentas etter en regel Rísta ikke kan flytte. Endre planen først.",
            )
        })? {
            Some(edit) => edit,
            None => {
                let start = note
                    .split_inclusive('\n')
                    .take(line - 1)
                    .map(str::len)
                    .sum::<usize>();
                let row = note[start..].lines().next().unwrap_or_default();
                let mark = row.find("[ ]").ok_or_else(stale)? + 1;
                let (range, text) = task_plan::tick_edit(row, mark, Some(now.date()));
                (start + range.start..start + range.end, text)
            }
        }
    } else {
        task_plan::plan_edit(note, line, &expected, parse_plan(action)?).ok_or_else(stale)?
    };
    let mut updated = note.to_owned();
    updated.replace_range(range, &replacement);
    Ok(updated)
}

fn insert_template(note: &str, expanded: &str) -> Result<String, CliError> {
    let ends = crate::line_ends::LineEnds::of(note);
    let expanded = &*ends.of_other().read(expanded);
    let (edit, body) = crate::templater::merge_into(note, expanded);
    let mut updated = note.to_owned();
    if let Some((range, block)) = edit {
        updated.replace_range(range, &ends.write(&block));
    }
    if !body.is_empty() {
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push_str(if updated.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            });
        }
        updated.push_str(&ends.write(&body));
    }
    // The editor's merge preserves source formatting by copying key blocks.
    // Reject YAML layouts that cannot be merged that way without losing data.
    if properties::frontmatter_span(expanded).is_some() {
        let invalid = || {
            CliError::new(
                "Cannot merge frontmatter. Check both YAML blocks and use one key per line.",
                "Kan ikke flette egenskaper. Sjekk begge YAML-blokkene og bruk én nøkkel per linje.",
            )
        };
        let mapping = |text: &str| match properties::frontmatter_yaml(text) {
            Some(yaml) if !yaml.trim().is_empty() => {
                serde_yaml::from_str::<serde_yaml::Mapping>(&yaml).map_err(|_| invalid())
            }
            _ => Ok(serde_yaml::Mapping::new()),
        };
        let mut expected = mapping(expanded)?;
        for (key, value) in mapping(note)? {
            expected.insert(key, value);
        }
        if mapping(&updated)? != expected {
            return Err(invalid());
        }
    }
    Ok(updated)
}
