use super::{
    compute, forget_rows, parse_spec, BaseSpec, Computed, PathBuf, RowCache, VaultIndexes,
};
use std::{fs, time::Instant};

struct Fixture {
    root: PathBuf,
    notes: Vec<PathBuf>,
    cache: RowCache,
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
        }
    }

    fn write(&mut self, file: &str, text: &str) {
        let path = self.root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        if !self.cache.contains_key(&path) {
            self.notes.push(path.clone());
        }
        forget_rows(&mut self.cache, &[path]);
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
                tasks: &[],
            },
            None,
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
        "views: [{} , 3]",
        "formulas: {risk: 'script()'}",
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
        "LIST WHERE script()",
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
