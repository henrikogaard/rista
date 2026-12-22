use super::{
    compute, dataview, forget_rows, parse_spec, properties, BaseSpec, Computed, PathBuf, RowCache,
    VaultIndexes,
};
use std::{fs, time::Instant};

struct Fixture {
    root: PathBuf,
    notes: Vec<PathBuf>,
    cache: RowCache,
    tasks: Vec<properties::VaultTask>,
    host: Option<PathBuf>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("rista-reports-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self {
            root,
            notes: Vec::new(),
            cache: RowCache::new(),
            tasks: vec![],
            host: None,
        }
    }

    fn write(&mut self, file: &str, text: &str) {
        let path = self.root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        if !self.notes.contains(&path) {
            self.notes.push(path.clone());
        }
        self.tasks.retain(|task| task.path != path);
        self.tasks.extend(
            properties::open_task_lines(text)
                .into_iter()
                .map(|(line, text)| properties::VaultTask {
                    plan: crate::task_plan::split(&text).1,
                    path: path.clone(),
                    line,
                    text,
                }),
        );
        forget_rows(&mut self.cache, &[path]);
    }

    fn query(&mut self, source: &str) -> Computed {
        assert_eq!(super::dataview_diagnostic(source), Ok(()));
        self.run(&dataview::parse(source).unwrap())
    }

    fn run(&mut self, spec: &BaseSpec) -> Computed {
        compute(
            spec,
            &spec.views[0],
            &self.notes,
            &self.root,
            VaultIndexes {
                images: &Default::default(),
                starred: &Default::default(),
                tasks: &self.tasks,
            },
            self.host.as_deref(),
            &mut self.cache,
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn matrix(result: Computed) -> Vec<Vec<String>> {
    assert_eq!(result.error, None);
    result
        .rows
        .into_iter()
        .map(|r| r.cells.into_iter().map(|c| c.text).collect())
        .collect()
}

#[test]
fn localized_name_keeps_saved_sort_keys_and_custom_headers() {
    use crate::settings::Language::{English, Norwegian};
    let mut f = Fixture::new("localized-header");
    f.write("Coast.md", "# Coast");
    let base = "views: [{order: [file.name]}]";
    let table = f.run(&parse_spec(base));
    assert_eq!(table.header(0, Norwegian), "Navn");
    assert_eq!(table.header(0, English), "Name");
    assert_eq!(table.headers[0], "Name");
    for query in ["navn~coast", "name~coast"] {
        assert!(super::search_term_match(
            &table.rows[0],
            &table,
            query,
            Norwegian
        ));
    }
    let custom = f.run(&parse_spec(&format!(
        "properties: {{file.name: {{displayName: Name}}}}\n{base}"
    )));
    assert_eq!(custom.header(0, Norwegian), "Name");
}

#[test]
fn a_number_is_shown_as_written_and_sorted_as_a_number() {
    use crate::settings::Language::English;
    let mut f = Fixture::new("written-numbers");
    f.write("A.md", "---\nversion: 1.10\n---\n");
    f.write("B.md", "---\nversion: 1.9\nlist: [1.0, sea]\n---\n");
    f.write("C.md", "---\nversion: 1.1\n---\n");
    f.write("D.md", "---\nversion: 0x10\n---\n");
    let shown = |table: &Computed| -> Vec<Vec<String>> {
        let cells = |row: &super::Row| row.cells.iter().map(super::Cell::shown).collect();
        table.rows.iter().map(cells).collect()
    };
    let table = f.run(&parse_spec(
        "formulas: {twice: 'version * 2'}\nviews: [{order: [version, note.version, list, formula.twice], sort: [{property: version}, {property: file.name}]}]",
    ));
    assert_eq!(
        shown(&table),
        [
            ["1.10", "1.10", "", "2.2"],
            ["1.1", "1.1", "", "2.2"],
            ["1.9", "1.9", "1.0, sea", "3.8"],
            ["0x10", "0x10", "", "32"],
        ]
    );
    // Both are found as they are written and as the number they are.
    for (row, query) in [
        (0, "1.10"),
        (0, "version=1.1"),
        (1, "version=1.10"),
        (0, "version~1.10"),
    ] {
        let row = &table.rows[row];
        assert!(
            super::search_term_match(row, &table, query, English),
            "{query}"
        );
    }
    let table = f.run(&parse_spec(
        "views: [{order: [version], filters: 'version == 1.1', sort: [{property: file.name}]}]",
    ));
    assert_eq!(shown(&table), [["1.10"], ["1.1"]]);
    // One group for one number.
    assert_eq!(table.rows[0].cells[0].text, table.rows[1].cells[0].text);
}

#[test]
fn unsupported_definitions_never_show_partial_rows() {
    let mut f = Fixture::new("invalid");
    f.write("A.md", "---\nscore: 3\n---\n");
    f.write("B.md", "");
    for (yaml, issue) in [
        ("views: [{type: map}]", "map"),
        ("views: [{type: table, custom: 3}]", "custom"),
        ("views: [{order: [file.unknown]}]", "file.unknown"),
        (
            "views: [{sort: {property: score, direction: sideways}}]",
            "direction",
        ),
        ("filters: {either: ['false']}", "either"),
        ("views: [{order: [file.name, 'score * 2']}]", "score * 2"),
    ] {
        let result = f.run(&parse_spec(yaml));
        assert!(result.rows.is_empty(), "{yaml}");
        assert!(
            result.error.as_deref().unwrap().contains(issue),
            "{:?}",
            result.error
        );
    }
}

#[test]
fn hidden_sort_applies_before_limit() {
    let mut f = Fixture::new("sort");
    f.write("A.md", "---\nrank: 1\n---\n");
    f.write("B.md", "---\nrank: 3\n---\n");
    let spec = parse_spec("views: [{order: [file.name], sort: -rank, limit: 1}]");
    assert_eq!(matrix(f.run(&spec)), [["B.md"]]);
}

#[test]
#[ignore = "manual 5,000-note cost comparison"]
fn large_fixture_refresh() {
    let mut f = Fixture::new("large");
    for i in 0..5000 {
        f.write(
            &format!("Notes/{i}.md"),
            &format!("---\nrank: {i}\n---\n[[Hub]]\n"),
        );
    }
    let spec = parse_spec("filters: 'file.inFolder(\"Notes\") && rank >= 20'\nviews: [{order: [file.name, rank], sort: -rank, limit: 10}]");
    for (phase, first) in [
        ("cold", "4999.md"),
        ("warm", "4999.md"),
        ("changed", "0.md"),
    ] {
        if phase == "changed" {
            f.write("Notes/0.md", "---\nrank: 5000\n---\n");
        }
        let start = Instant::now();
        let result = matrix(f.run(&spec));
        eprintln!("{phase} {:?}", start.elapsed());
        assert_eq!(result.len(), 10);
        assert_eq!(result[0][0], first);
        assert_eq!(f.cache.len(), 5000);
    }
}

#[test]
fn diagnostics_match_native_plans_before_any_notes_exist() {
    use super::{base_diagnostics, dataview_diagnostic};
    let yaml = "views: [{name: All, type: table}, {name: Places, type: map}, {name: Old, order: [file.unknown]}]";
    let results = base_diagnostics(yaml);
    assert_eq!(results.len(), 3);
    assert_eq!(results[0], Ok(()));
    assert!(results[1]
        .as_ref()
        .unwrap_err()
        .contains("Places: type: map"));
    assert!(results[2].as_ref().unwrap_err().contains("file.unknown"));
    for yaml in [
        "[",
        "views: 4",
        "filters: 'x =='",
        "views: [3]",
        "formulas: {risk: 'script()'}",
        "formulas: {risk: 'score / 0'}",
        "formulas: {a: formula.b, b: formula.a}",
        "views: [{type: list, extension: v}]",
        "views: [{order: [file.name], summaries: {file.name: Countish}}]",
        "filters: 'file.size >ø'",
    ] {
        assert!(base_diagnostics(yaml)[0].is_err(), "{yaml}");
    }
    for source in [
        "TASK",
        "TASK WHERE completed",
        "dv.pages()",
        "TABLE file.bad",
        "TABLE FROM",
        "LIST WHERE script()",
        "LIST WHERE score / 0",
        "LIST WHERE x =",
        "LIST FLATTEN tags",
        "LIST GROUP BY status",
        "LIST LIMIT 1.5",
        "LIST WHERE date(2025-02-30)",
        "LIST SORT x MAYBE",
        "LIST FROM #tag garbage",
    ] {
        assert!(dataview_diagnostic(source).is_err(), "{source}");
    }
}

#[test]
fn dates_projects_and_missing_properties_follow_the_saved_notes() {
    let mut f = Fixture::new("daily");
    f.write(
        "Daily/2026-12-05.md",
        "---\nproject: '[[Nord]]'\nstatus: open\nrank: 1\n---\n#field\n",
    );
    f.write(
        "Daily/Sub/2026-12-06.md",
        "---\nstatus: open\nrank: 4\n---\n#field\n",
    );
    f.write("Daily/Scratch.md", "---\nrank: 9\nstatus: open\n---\n");
    f.write("Nord.md", "---\nhours: 3\n---\n");
    f.write(
        "Index.md",
        "```dataview\nLIST WHERE project = [[Nord]]\n```\n",
    );
    let table = r#"TABLE file.day AS "Day", project
                     FROM "Daily"
                     WHERE status = "open" AND file.day >= date(2026-12-05)
                     SORT rank DESC, file.name ASC"#;
    let result = f.query(table);
    assert_eq!(result.headers[1], "Day");
    assert_eq!(
        matrix(result),
        [
            ["2026-12-06", "2026-12-06", ""],
            ["2026-12-05", "2026-12-05", "Nord"]
        ]
    );
    assert_eq!(
        matrix(f.query("LIST FROM #field WHERE project = null")),
        [["2026-12-06"]]
    );
    assert_eq!(
        matrix(f.query("LIST WHERE project = [[Nord]]")),
        [["2026-12-05"]]
    );
    assert!(matrix(f.query("LIST WHERE project = [[Missing]]")).is_empty());
    let incoming = "LIST WHERE contains(file.outlinks, [[Nord]])";
    assert_eq!(matrix(f.query(incoming)), [["2026-12-05"]]);
    f.write(
        "Daily/2026-12-05.md",
        "---\nproject: '[[Øst]]'\nstatus: closed\n---\n",
    );
    assert!(matrix(f.query(incoming)).is_empty());
    f.write("Øst.md", "");
    assert_eq!(
        matrix(f.query("LIST WHERE contains(file.outlinks, [[Øst]])")),
        [["2026-12-05"]]
    );
    assert_eq!(matrix(f.query(table)), [["2026-12-06", "2026-12-06", ""]]);
    let old = f.root.join("Daily/Sub/2026-12-06.md");
    let new = f.root.join("2026-12-06.md");
    fs::rename(&old, &new).unwrap();
    *f.notes.iter_mut().find(|n| **n == old).unwrap() = new;
    assert!(matrix(f.query(table)).is_empty());
    assert!(!f.cache.contains_key(&old));
    assert_eq!(
        matrix(f.query("TABLE WITHOUT ID file.name, rank WHERE rank = 4")),
        [["2026-12-06", "4"]]
    );
}

#[test]
fn task_limit_counts_checkboxes_and_retains_source_lines() {
    let mut f = Fixture::new("task");
    f.write(
        "Team/A.md",
        "- [x] Done\n- [ ] Finish\n```\n- [ ] Example\n```\n- [ ] Send\n",
    );
    f.write("Team/B.md", "- [ ] Archive");
    f.write("Other.md", "- [ ] Private");
    let source = r#"TASK FROM "Team" WHERE !completed SORT file.name LIMIT 2"#;
    let result = f.query(source);
    assert_eq!(result.rows[1].line, Some(6));
    assert_eq!(matrix(result), [["A", "Finish"], ["A", "Send"]]);
    f.write("Team/A.md", "- [x] Finish\n- [ ] Send\n");
    assert_eq!(matrix(f.query(source)), [["A", "Send"], ["B", "Archive"]]);
}

#[test]
fn grouped_rollups_refresh_related_values_and_keep_source_bytes() {
    let mut f = Fixture::new("relations");
    f.write("Work/A.md", "---\ntags: [work]\nproject: '[[Nord]]'\n---\n");
    f.write("Work/B.md", "---\ntags: [work]\nproject: '[[Øst]]'\n---\n");
    f.write("Nord.md", "---\nhours: 2\n---\n");
    f.write("Øst.md", "---\nhours: 3\n---\n");
    let yaml = r#"filters: 'file.hasTag("work")'
formulas:
  hours: 'rollup(project, "hours", "sum")'
views:
  - type: table
    order: [file.name, project, formula.hours]
    groupBy: {property: project, direction: DESC}
    sort: -formula.hours
    summaries: {formula.hours: Sum}
  - type: map
    pluginSetting: 42 # keep this
"#;
    let file = f.root.join("Metrics.base");
    fs::write(&file, yaml).unwrap();
    let source = fs::read_to_string(&file).unwrap();
    let diagnostics = super::base_diagnostics(&source);
    assert_eq!(diagnostics[0], Ok(()));
    assert!(diagnostics[1].is_err());
    let spec = parse_spec(&source);
    let rows = f.run(&spec);
    assert!(rows.grouped && rows.group_desc);
    assert_eq!(rows.group_ix, Some(1));
    assert_eq!(rows.summaries, [(2, "Sum".to_string(), "5".to_string())]);
    assert_eq!(matrix(rows), [["B.md", "Øst", "3"], ["A.md", "Nord", "2"]]);
    f.write("Nord.md", "---\nhours: 8\n---\n");
    assert_eq!(
        matrix(f.run(&spec)),
        [["A.md", "Nord", "8"], ["B.md", "Øst", "3"]]
    );
    assert_eq!(fs::read(&file).unwrap(), yaml.as_bytes());
}

#[test]
fn host_and_literal_links_compare_the_same_project_and_graph() {
    let mut f = Fixture::new("host");
    f.write("Projects/Nord.md", "# Nord");
    f.write("Notes/A.md", "---\nproject: '[[Nord]]'\n---\n");
    f.host = Some(f.root.join("Projects/Nord.md"));
    for query in [
        "LIST WHERE project = this.file.link",
        "LIST WHERE contains(file.outlinks, this.file.link)",
        "LIST WHERE file.link = [[Notes/A]]",
        "TABLE file.name WHERE project = [[Nord]]",
    ] {
        assert_eq!(matrix(f.query(query)), [["A"]], "{query}");
    }
    assert_eq!(
        matrix(f.query("LIST WHERE contains(file.inlinks, [[A]])")),
        [["Nord"]]
    );
}

#[test]
fn migration_diagnostics_accept_each_example_in_the_guide() {
    let guide = include_str!("../../docs/structured-reports.md");
    let mut checked = 0;
    for block in guide.split("```").skip(1).step_by(2) {
        let (language, body) = block.split_once('\n').unwrap();
        match language {
            "dataview" => assert_eq!(super::dataview_diagnostic(body), Ok(()), "{body}"),
            "base" => assert_eq!(super::base_diagnostics(body), [Ok(())], "{body}"),
            _ => panic!("unexpected example {language}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 4);
}
