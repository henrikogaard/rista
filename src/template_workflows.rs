//! Prepare a new note without changing the vault. Explicit previews and
//! automatic creation use the same destination, source and expansion code.
use super::{find_vault_markdown, vault_rel, TemplateJob};
use crate::settings::{Language, Period, Settings};
use crate::templater::{self, Expanded, IncludeError, MAX_EXPANSION_BYTES};
use crate::vault_settings_import::checked_vault_path;
use chrono::{NaiveDate, NaiveDateTime};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rule {
    pub period: Option<Period>,
    pub folder: String,
    // A sample title for folder rules, a saved Moment pattern for periods.
    pub name: String,
    // As in Settings, absent means the conventional period file, empty means off.
    pub template: Option<String>,
}

impl Rule {
    pub fn current(settings: &Settings, period: Option<Period>, folder: &str) -> Self {
        if let Some(p) = period {
            let (dir, format) = settings.period(p);
            Self {
                period,
                folder: dir.into(),
                name: format.into(),
                template: settings.period_templates.get(p.name()).cloned(),
            }
        } else {
            Self {
                period,
                folder: folder.into(),
                name: settings.language.text("Untitled", "Uten tittel").into(),
                template: Some(
                    settings
                        .folder_templates
                        .get(folder)
                        .cloned()
                        .unwrap_or_default(),
                ),
            }
        }
    }

    pub fn apply(&self, settings: &mut Settings) {
        if let Some(period) = self.period {
            let (dir, format) = settings.period_mut(period);
            dir.clone_from(&self.folder);
            format.clone_from(&self.name);
            if let Some(template) = &self.template {
                settings
                    .period_templates
                    .insert(period.name().into(), template.clone());
            } else {
                settings.period_templates.remove(period.name());
            }
        } else if let Some(template) = self.template.as_ref().filter(|path| !path.is_empty()) {
            settings
                .folder_templates
                .insert(self.folder.clone(), template.clone());
        } else {
            settings.folder_templates.remove(&self.folder);
        }
    }

    pub fn destination(&self, root: &Path, date: NaiveDate) -> Option<PathBuf> {
        let name = if self.period.is_some() {
            if self.name.len() > 256 || self.name.ends_with(".md") || self.name.contains('%') {
                return None;
            }
            let mut literal = false;
            let mut variable = false;
            for (index, c) in self.name.char_indices() {
                match c {
                    '[' if !literal => literal = true,
                    ']' if literal => literal = false,
                    '[' | ']' => return None,
                    _ if !literal => {
                        variable |= ["YY", "M", "D", "ddd", "GGGG", "gggg", "W", "w", "Q"]
                            .iter()
                            .any(|&token| self.name[index..].starts_with(token));
                    }
                    _ => {}
                }
            }
            // A constant name would silently reopen the same note every time.
            if literal || !variable {
                return None;
            }
            crate::settings::period_filename(date, &self.name)
        } else {
            if self.name.contains('/') {
                return None;
            }
            let title = self.name.strip_suffix(".md").unwrap_or(&self.name).trim();
            format!("{title}.md")
        };
        let path = if self.folder.is_empty() {
            name
        } else {
            format!("{}/{name}", self.folder)
        };
        if path.split('/').any(|part| {
            part.trim().is_empty() || part.starts_with('.') || part.chars().any(char::is_control)
        }) {
            return None;
        }
        checked_vault_path(root, &path)
    }

    pub fn source(&self, root: &Path, settings: &Settings) -> Result<Option<PathBuf>, Problem> {
        match self.template.as_deref() {
            Some("") => Ok(None),
            Some(path) => checked_vault_path(root, path)
                .map(Some)
                .ok_or(Problem::Source),
            None => {
                let period = self.period.ok_or(Problem::Source)?;
                let name = format!("{}.md", period.name());
                let path = if settings.templates_dir.is_empty() {
                    name
                } else {
                    format!("{}/{name}", settings.templates_dir)
                };
                let path = checked_vault_path(root, &path).ok_or(Problem::Source)?;
                match path.try_exists() {
                    Ok(true) => Ok(Some(path)),
                    Ok(false) => Ok(None),
                    Err(_) => Err(Problem::Source),
                }
            }
        }
    }
}

#[derive(Debug)]
pub(super) enum Problem {
    Destination,
    Source,
    TooLarge,
    Include(IncludeError),
    Collision,
    Write,
    Stale,
    Save,
}

impl Problem {
    pub fn message(&self, lang: Language) -> String {
        match self {
            Self::Destination => lang.text(
                "Check the vault folder and filename. Use a Moment pattern for periodic notes.",
                "Sjekk mappen i hvelvet og filnavnet. Bruk et Moment-mønster for periodiske notater.",
            ),
            Self::Source => lang.text(
                "Cannot read this template. Choose a Markdown file inside the vault.",
                "Kan ikke lese malen. Velg en Markdown-fil i hvelvet.",
            ),
            Self::TooLarge => lang.text(
                "Template or output exceeds 4 MiB. Shorten the template or its includes.",
                "Malen eller resultatet er over 4 MiB. Forkort malen eller inkluderte notater.",
            ),
            Self::Collision => lang.text(
                "This path is taken. Choose another name or open the existing note.",
                "Stien er i bruk. Velg et annet navn eller åpne det eksisterende notatet.",
            ),
            Self::Write => lang.text(
                "Could not create the note. Check the destination and try again.",
                "Kunne ikke opprette notatet. Sjekk målmappen og prøv på nytt.",
            ),
            Self::Stale => lang.text(
                "The vault or rule changed. Reopen the preview.",
                "Hvelvet eller regelen er endret. Åpne forhåndsvisningen på nytt.",
            ),
            Self::Save => lang.text(
                "Could not save the rule. Check settings access and try again.",
                "Kunne ikke lagre regelen. Sjekk tilgangen til innstillingene og prøv på nytt.",
            ),
            Self::Include(IncludeError::Missing(name)) => {
                let help = lang.text(
                    "Missing, ambiguous or unreadable include. Check the path to",
                    "Filen mangler, har flere treff eller kan ikke leses. Sjekk stien til",
                );
                return format!("{help} “{name}”.");
            }
            Self::Include(IncludeError::Recursive(name)) => {
                let help = lang.text(
                    "Include cycle or limit reached. Check",
                    "Et notat inkluderer seg selv, eller grensen er nådd. Sjekk",
                );
                return format!("{help} “{name}”.");
            }
        }.into()
    }
}

// Only native paths acquire Windows separators. Configured paths stay slash-only.
fn recheck_vault_path(root: &Path, path: &Path) -> Option<PathBuf> {
    let relative = path.strip_prefix(root).ok()?.to_str()?;
    checked_vault_path(root, &relative.replace(std::path::MAIN_SEPARATOR, "/"))
}

pub(super) fn read_template(root: &Path, file: &Path) -> Result<String, Problem> {
    let path = recheck_vault_path(root, file).ok_or(Problem::Source)?;
    if !path.is_file() || !crate::cli::is_markdown(&path) {
        return Err(Problem::Source);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| {
            f.take(MAX_EXPANSION_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|_| Problem::Source)?;
    if bytes.len() > MAX_EXPANSION_BYTES {
        return Err(Problem::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| Problem::Source)
}

impl TemplateJob {
    pub(super) fn for_note(
        root: &Path,
        path: PathBuf,
        template: Option<&Path>,
        now: NaiveDateTime,
        heading: bool,
    ) -> Result<Self, Problem> {
        let template = match template {
            Some(file) => read_template(root, file)?,
            None if heading => "# {{title}}\n\n".into(),
            None => String::new(),
        };
        Ok(Self {
            template,
            path,
            now,
            frontmatter: None,
            selection: String::new(),
        })
    }

    pub(super) fn expand(
        &self,
        root: &Path,
        answers: &[String],
        clipboard: Option<&str>,
    ) -> Result<Expanded, Problem> {
        let title = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let include = |name: &str| {
            let path = find_vault_markdown(root, name)?;
            read_template(root, &path).ok()
        };
        let ctx = templater::TemplateCtx {
            rel_path: &vault_rel(root, &self.path),
            abs_path: &crate::native_path::desktop(&self.path).to_string_lossy(),
            frontmatter: self.frontmatter.as_deref().unwrap_or(&self.template),
            clipboard,
            selection: &self.selection,
            include: Some(&include),
            answers,
            ..templater::TemplateCtx::new(&title, self.now)
        };
        let expanded = templater::expand_bounded(&self.template, &ctx, MAX_EXPANSION_BYTES)
            .map_err(|_| Problem::TooLarge)?;
        if let Some(error) = expanded.include_error {
            return Err(Problem::Include(error));
        }
        Ok(expanded)
    }
}

// Recheck containment after prompts and before committing the exact preview.
// Publish a fully written file exclusively, even if a second window raced us.
pub(super) fn write(root: &Path, path: &Path, text: &str) -> Result<(), Problem> {
    let path = recheck_vault_path(root, path).ok_or(Problem::Destination)?;
    crate::cli::create_parent_directories(root, &path).map_err(|_| Problem::Write)?;
    crate::cli::write_new_file(&path, text.as_bytes()).map_err(|err| {
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            Problem::Collision
        } else {
            Problem::Write
        }
    })
}

/// A heading without its `{{placeholders}}`, which say nothing in a list.
fn without_placeholders(heading: &str) -> String {
    let (mut plain, mut rest) = (String::new(), heading);
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((_, after)) = after.split_once("}}") else {
            break;
        };
        plain.push_str(before);
        rest = after;
    }
    plain.push_str(rest);
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a template holds, for a row in a list: its headings, or the first
/// line of text when it has none.
pub(super) fn outline(template: &str) -> String {
    let lines = || {
        crate::folder::body(template)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    };
    fn heading(line: &str) -> Option<&str> {
        line.starts_with('#')
            .then(|| line.trim_start_matches('#').strip_prefix(' '))
            .flatten()
    }
    let headings = lines()
        .filter_map(heading)
        .map(without_placeholders)
        .filter(|heading| !heading.is_empty())
        .take(4)
        .collect::<Vec<_>>();
    if headings.is_empty() {
        return lines()
            .find(|line| heading(line).is_none())
            .unwrap_or_default()
            .to_owned();
    }
    headings.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_summed_up_by_its_headings() {
        assert_eq!(
            outline("---\ntags: [meeting]\n---\n\n# {{title}}\n\nText\n\n## Agenda {{date}}\n## Actions\n"),
            "Agenda · Actions"
        );
        assert_eq!(
            outline("# {{title}}\n\nNotes from {{date}}"),
            "Notes from {{date}}"
        );
        assert_eq!(outline("\nDear {{name}},\n\nThanks"), "Dear {{name}},");
        assert_eq!(outline("#tag only"), "#tag only");
        assert_eq!(outline(""), "");
    }
    #[cfg(unix)]
    use crate::app::template_files;
    use std::fs;

    fn vault(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("rista-workflow-{tag}-{}", std::process::id()));
        fs::create_dir_all(root.join("templates")).unwrap();
        root.canonicalize().unwrap()
    }

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2025, 12, 29)
            .unwrap()
            .and_hms_opt(13, 4, 5)
            .unwrap()
    }

    fn prepare(root: &Path, settings: &Settings, rule: &Rule) -> Result<TemplateJob, Problem> {
        let path = rule
            .destination(root, now().date())
            .ok_or(Problem::Destination)?;
        let source = rule.source(root, settings)?;
        TemplateJob::for_note(root, path, source.as_deref(), now(), rule.period.is_some())
    }

    #[test]
    fn preview_and_save_daily_weekly_and_folder_once_with_selection_and_nested_includes() {
        let root = vault("preview");
        let mut settings = Settings::default();
        let template = "---\nstatus: draft\n---\n# {{title}}\n{{date:DD.MM.YYYY}} {{time}}\n<% tp.file.include('[[First]]') %>";
        fs::write(root.join("templates/common.md"), template).unwrap();
        fs::write(
            root.join("templates/First.md"),
            "<% tp.file.include('[[Second]]') %>",
        )
        .unwrap();
        fs::write(
            root.join("Second.md"),
            "<% tp.file.selection() %> {{cursor}}<%* tR += '{{title}}' %>",
        )
        .unwrap();
        for (period, format, stem) in [
            (Some(Period::Day), "YYYY/MM/DD", "2025/12/29"),
            (Some(Period::Week), "GGGG-[W]WW", "2026-W01"),
            (None, "Årsplan", "Årsplan"),
        ] {
            let rule = Rule {
                period,
                folder: "Journal".into(),
                name: format.into(),
                template: Some("templates/common.md".into()),
            };
            let mut preview = prepare(&root, &settings, &rule).unwrap();
            preview.selection = "✓ {{title}}".into();
            let result = preview.expand(&root, &[], None).unwrap();
            assert_eq!(preview.path, root.join(format!("Journal/{stem}.md")));
            let title = stem.rsplit('/').next().unwrap();
            assert_eq!(result.text, format!("---\nstatus: draft\n---\n# {title}\n29.12.2025 13:04\n✓ {{{{title}}}} <%* tR += '{{{{title}}}}' %>"));
            assert_eq!(result.unsupported, 1);
            assert!(result.text[result.cursor.unwrap()..].starts_with("<%*"));
            assert!(!preview.path.exists());
            rule.apply(&mut settings);
            rule.apply(&mut settings);
            let mut saved = Rule::current(&settings, period, "Journal");
            if period.is_none() {
                assert_eq!(saved.name, "Untitled");
                saved.name = format.into();
            }
            assert_eq!(saved, rule);
            let mut automatic = prepare(&root, &settings, &saved).unwrap();
            assert!(automatic.selection.is_empty());
            automatic.selection.clone_from(&preview.selection);
            assert_eq!(automatic.expand(&root, &[], None).unwrap(), result);
            write(&root, &preview.path, &result.text).unwrap();
            assert!(matches!(
                write(&root, &preview.path, "replacement"),
                Err(Problem::Collision)
            ));
            assert_eq!(fs::read(&preview.path).unwrap(), result.text.as_bytes());
        }
        assert_eq!(
            fs::read_to_string(root.join("templates/common.md")).unwrap(),
            template
        );
        assert_eq!(settings.folder_templates.len(), 1);
        assert_eq!(settings.period_templates.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_period_and_disabled_rules_beat_folder_and_conventional_templates() {
        let root = vault("precedence");
        let mut settings = Settings::default();
        for name in ["daily", "folder", "override"] {
            fs::write(root.join(format!("templates/{name}.md")), name).unwrap();
        }
        let mut folder = Rule::current(&settings, None, "");
        folder.template = Some("templates/folder.md".into());
        folder.apply(&mut settings);
        let daily = |s: &Settings| Rule::current(s, Some(Period::Day), "");
        let render = |s: &Settings| {
            prepare(&root, s, &daily(s))
                .unwrap()
                .expand(&root, &[], None)
                .unwrap()
                .text
        };
        assert_eq!(render(&settings), "daily");
        let mut rule = daily(&settings);
        rule.template = Some("templates/override.md".into());
        rule.apply(&mut settings);
        assert_eq!(render(&settings), "override");
        rule.template = Some(String::new());
        rule.apply(&mut settings);
        assert_eq!(render(&settings), "# 2025-12-29\n\n");
        rule.template = None;
        rule.apply(&mut settings);
        assert_eq!(render(&settings), "daily");
        assert_eq!(
            Rule::current(&settings, None, "Child").template.as_deref(),
            Some("")
        );
        folder.template = Some(String::new());
        folder.apply(&mut settings);
        assert!(settings.folder_templates.is_empty());
        assert!(!root.join("2025-12-29.md").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_or_invalid_sources_and_races_do_not_write() {
        let root = vault("recovery");
        let settings = Settings::default();
        let mut rule = Rule::current(&settings, Some(Period::Week), "");
        for name in [
            "",
            "Y",
            "YYYY-[W",
            "%G",
            "[literal]",
            "../YYYY",
            "YYYY/../DD",
        ] {
            rule.name = name.into();
            assert!(rule.destination(&root, now().date()).is_none());
        }
        rule.name = "GGGG-[W]WW".into();
        rule.template = Some("templates/test.md".into());
        assert!(matches!(
            prepare(&root, &settings, &rule),
            Err(Problem::Source)
        ));
        let path = root.join("templates/test.md");
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_EXPANSION_BYTES as u64 + 1)
            .unwrap();
        assert!(matches!(
            prepare(&root, &settings, &rule),
            Err(Problem::TooLarge)
        ));
        assert!(crate::app::template_snippet(&root, &path, "Title", now()).is_none());
        for text in [
            "<% tp.file.include('Missing') %>",
            "<% tp.file.include('test') %>",
        ] {
            fs::write(&path, text).unwrap();
            let job = prepare(&root, &settings, &rule).unwrap();
            assert!(matches!(
                job.expand(&root, &[], None),
                Err(Problem::Include(_))
            ));
            assert!(!job.path.exists());
        }
        let source = "<% tp.system.clipboard() %> {{bad}} <%* {{title}}";
        fs::write(&path, source).unwrap();
        let job = prepare(&root, &settings, &rule).unwrap();
        let preview = job.expand(&root, &[], None).unwrap();
        assert_eq!(preview.text, source);
        fs::write(&job.path, "taken during preview").unwrap();
        assert!(matches!(
            write(&root, &job.path, &preview.text),
            Err(Problem::Collision)
        ));
        assert_eq!(
            fs::read_to_string(&job.path).unwrap(),
            "taken during preview"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn template_picker_and_delayed_writes_skip_symlinks() {
        use std::os::unix::fs::symlink;
        let root = vault("symlink");
        let settings = Settings::default();
        let mut rule = Rule::current(&settings, None, "New");
        let job = prepare(&root, &settings, &rule).unwrap();
        symlink(&root, root.join("New")).unwrap();
        symlink(&root, root.join("templates/loop")).unwrap();
        assert!(template_files(&root, "templates").is_empty());
        assert!(template_files(&root, "../").is_empty());
        rule.template = Some("templates/loop/read.md".into());
        assert!(rule.source(&root, &settings).is_err());
        assert!(write(&root, &job.path, "text").is_err());
        assert!(!root.join("Untitled.md").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
