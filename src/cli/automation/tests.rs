use super::*;
use serde_json::Value;

fn vault() -> PathBuf {
    super::super::tests::temp_dir().canonicalize().unwrap()
}

fn request(root: &Path, action: &str, args: &[&str]) -> CliRequest {
    let mut argv = vec![action.into(), root.as_os_str().to_owned()];
    argv.extend(args.iter().map(OsString::from));
    let Startup::Headless(request) = parse_argv(argv).unwrap() else {
        panic!("expected a headless command")
    };
    request
}

fn report(root: &Path, action: &str, args: &[&str]) -> Value {
    let request = request(root, action, args);
    assert!(is_read_only(&request.command));
    let lines = run_read_only(&request.command, true).unwrap();
    assert_eq!(lines.len(), 1);
    let result: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(result["version"], 1);
    result["results"].clone()
}

fn write(request: &CliRequest) -> Result<PathBuf, CliError> {
    assert!(!is_read_only(&request.command));
    let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 21)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    let settings = Settings::default();
    let (_, destination) = write_destination(&request.command, &settings, now)?;
    let path = execute_write(&request.command, &settings, now, &mut io::empty())?;
    assert_eq!(path, destination);
    Ok(path)
}

#[test]
fn structured_queries_filter_typed_properties_and_keep_legacy_output() {
    let root = vault();
    let text = "---\nstatus: open\nrank: 3\nready: true\ntags: [港]\n---\n# Río\n";
    fs::write(root.join("Río.md"), text).unwrap();
    fs::write(root.join("later.md"), text.replace('3', "1")).unwrap();
    fs::create_dir(root.join(".hidden")).unwrap();
    fs::write(root.join(".hidden/no.md"), text).unwrap();
    let rows = report(&root, "query", &["[status:open] [rank>=2]"]);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["path"], "Río.md");
    assert_eq!(rows[0]["properties"]["rank"], 3);
    assert_eq!(rows[0]["properties"]["ready"], true);
    assert_eq!(rows[0]["tags"][0], "港");
    assert_eq!(report(&root, "query", &["[absent]"]), serde_json::json!([]));
    // A path in a folder has `/` on every system.
    fs::create_dir(root.join("Coast")).unwrap();
    fs::write(root.join("Coast").join("Log.md"), "- [ ] tide\n").unwrap();
    let typed = format!("Coast{}Log", std::path::MAIN_SEPARATOR);
    for path in ["Coast/Log", &typed] {
        let rows = report(&root, "query", &[&format!("path:{path}")]);
        assert_eq!(rows[0]["path"], "Coast/Log.md");
        assert_eq!(report(&root, "tasks", &[path])[0]["path"], "Coast/Log.md");
    }
    assert!(run_read_only(&request(&root, "query", &["[bad"]).command, true).is_err());
    let search = request(&root, "search", &["[rank>=2]"]);
    assert_eq!(
        run_read_only(&search.command, false).unwrap(),
        [display_path(&root.join("Río.md"))]
    );
    assert_eq!(
        report(&root, "search", &["[rank>=2]"])[0],
        display_path(&root.join("Río.md"))
    );
    assert!(!root.join(".rista").exists());
}

#[test]
fn task_actions_preserve_anchors_newlines_and_advance_repeats() {
    let root = vault();
    let path = root.join("Team.markdown");
    let original = "---\nitems:\n  - [ ] metadata\n---\n~~~\n- [ ] code\n~~~\n%%\n- [ ] hidden\n%%\n- [x] old\n  * [ ] Río ^r  \r\nend";
    fs::write(&path, original).unwrap();
    let tasks = report(&root, "tasks", &[]);
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["line"], 12);
    assert_eq!(tasks[0]["text"], "Río ^r");
    let change = |action: &str| {
        let rows = report(&root, "tasks", &["RÍO"]);
        let revision = rows[0]["revision"].as_str().unwrap();
        let edit = request(
            &root,
            "task",
            &["Team.markdown", "12", action, "--expect", revision],
        );
        assert_eq!(write(&edit).unwrap(), path);
        fs::read_to_string(&path).unwrap()
    };
    assert_eq!(
        change("2026-12-21 high weekly 09:00"),
        original.replace(" ^r", " @due(2026-12-21 high weekly 09:00) ^r")
    );
    assert_eq!(report(&root, "tasks", &[])[0]["due"], "2026-12-21");
    assert_eq!(
        change("complete"),
        original.replace(" ^r", " @due(2026-12-28 high weekly 09:00) ^r")
    );
    assert_eq!(change("clear"), original);
    assert_eq!(change("complete"), original.replace("* [ ]", "* [x]"));
    assert_eq!(report(&root, "tasks", &[]), serde_json::json!([]));
    assert_eq!(crate::history::snapshots(&root, &path).len(), 4);
}

#[test]
fn revision_refuses_stale_lines_identical_vaults_and_missing_targets() {
    let root = vault();
    let other = vault();
    let original = "- [ ] first\n- [ ] second\n";
    for dir in [&root, &other] {
        fs::write(dir.join("Day.md"), original).unwrap();
    }
    let tasks = report(&root, "tasks", &[]);
    let revision = tasks[0]["revision"].as_str().unwrap();
    let edit = |dir: &Path, name: &str, line: &str| {
        request(dir, "task", &[name, line, "complete", "--expect", revision])
    };
    assert!(write(&edit(&other, "Day.md", "1")).is_err());
    assert!(write(&edit(&root, "Day.md", "2")).is_err());
    assert!(write(&edit(&root, "Gone.md", "1")).is_err());
    assert!(!root.join("Gone.md").exists());
    let stale = edit(&root, "Day.md", "1");
    fs::write(root.join("Day.md"), "new\n").unwrap();
    assert!(write(&stale).is_err());
    assert_eq!(fs::read_to_string(root.join("Day.md")).unwrap(), "new\n");
    assert_eq!(fs::read_to_string(other.join("Day.md")).unwrap(), original);
    for dir in [&root, &other] {
        assert!(!dir.join(".rista").exists());
    }
}

#[test]
fn template_merges_once_preserving_existing_properties_and_history() {
    let root = vault();
    let path = root.join("Møte.md");
    let original = "---\nstatus: active # keep\n---\nOriginal";
    fs::write(&path, original).unwrap();
    fs::create_dir(root.join("templates")).unwrap();
    fs::write(
        root.join("templates/Brief.md"),
        "---\nstatus: draft\npriority: 3\n---\n# {{title}} · <% tp.frontmatter.status %>\n",
    )
    .unwrap();
    fs::write(root.join("templates/Ask.md"), "<% tp.file.selection() %>").unwrap();
    fs::write(root.join("templates/Bad.md"), "{{title").unwrap();
    fs::write(root.join("templates/Invalid.md"), "---\nopen: [\n---\nText").unwrap();
    let notes = report(&root, "query", &["[status:active]"]);
    let revision = notes[0]["revision"].as_str().unwrap();
    let apply = |name: &str| {
        write(&request(
            &root,
            "template",
            &["Møte.md", name, "--expect", revision],
        ))
    };
    for invalid in ["Missing", "Ask", "Bad", "Invalid", "../Møte"] {
        assert!(apply(invalid).is_err());
    }
    assert!(!root.join(".rista").exists());
    assert_eq!(apply("Brief").unwrap(), path);
    assert!(apply("Brief").is_err());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "---\nstatus: active # keep\npriority: 3\n---\nOriginal\n# Møte · active\n"
    );
    let snapshots = crate::history::snapshots(&root, &path);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(fs::read_to_string(&snapshots[0].1).unwrap(), original);
}

#[test]
fn a_template_gets_the_line_breaks_of_the_note() {
    let windows = "---\r\nb: 1\r\n---\r\nx\r\ny\r\n";
    let unix = windows.replace("\r\n", "\n");
    let note = "---\na: 1\n---\nText.\n";
    let merged = "---\na: 1\nb: 1\n---\nText.\nx\ny\n";
    let crlf = |text: &str| text.replace('\n', "\r\n");
    for template in [windows, &unix] {
        assert_eq!(insert_template(note, template).unwrap(), merged);
        assert_eq!(
            insert_template(&crlf(note), template).unwrap(),
            crlf(merged)
        );
    }
}

#[test]
fn changed_disk_bytes_are_never_replaced_by_an_earlier_edit() {
    let root = vault();
    let path = root.join("Draft.md");
    fs::write(&path, "before").unwrap();
    let result = update_atomically(&root, &path, true, |bytes| {
        assert_eq!(bytes, b"before");
        fs::write(&path, "other writer").unwrap();
        Ok(b"automation".to_vec())
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"other writer");
}

#[cfg(unix)]
#[test]
fn edit_refuses_paths_through_symlinks_or_parent_components() {
    let root = vault();
    let outside = vault();
    let note = outside.join("A.md");
    fs::write(&note, "- [ ] task").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("alias")).unwrap();
    assert_eq!(report(&root, "tasks", &[]), serde_json::json!([]));
    for path in ["alias/A.md", "../A.md", note.to_str().unwrap()] {
        let edit = request(
            &root,
            "task",
            &[path, "1", "complete", "--expect", "0000000000000000"],
        );
        assert!(write_destination(
            &edit.command,
            &Settings::default(),
            chrono::Local::now().naive_local()
        )
        .is_err());
    }
    assert_eq!(fs::read_to_string(note).unwrap(), "- [ ] task");
}

#[test]
fn empty_vault_arguments_never_fall_back_to_the_working_directory() {
    for args in [
        vec!["daily", ""],
        vec!["inbox", "", "text"],
        vec!["new", "", "Note"],
        vec!["append", "", "Note", "text"],
        vec!["links", "Note", "--vault", ""],
        vec!["tasks", ""],
    ] {
        assert!(parse_argv(args.into_iter().map(OsString::from).collect()).is_err());
    }
}

#[test]
fn url_and_ipc_retain_the_action_origin_target_and_revision() {
    let root = vault();
    fs::write(root.join("A.md"), "- [ ] Plan\n").unwrap();
    let tasks = report(&root, "tasks", &[]);
    let revision = tasks[0]["revision"].as_str().unwrap();
    let url = format!(
        "rista://task?vault={}&file=A.md&line=1&action=complete&expect={revision}",
        root.display()
    );
    let parsed = parse_url(&url).unwrap();
    assert_eq!(parsed.origin, RequestOrigin::Url);
    assert_eq!(
        parsed.command,
        request(
            &root,
            "task",
            &["A.md", "1", "complete", "--expect", revision]
        )
        .command
    );
    // Windows does not forward requests to a running app.
    #[cfg(unix)]
    {
        let mut frame = vec![];
        crate::cli_ipc::write_frame(&mut frame, &parsed).unwrap();
        assert_eq!(
            crate::cli_ipc::read_frame::<CliRequest>(&mut frame.as_slice()).unwrap(),
            parsed
        );
    }
    for bad in [
        format!("{url}&line=2"),
        url.replace("line=1", "line=0"),
        url.replace("complete", "2026-02-31"),
        url.replace("&expect=", "&unknown="),
    ] {
        assert!(parse_url(&bad).is_err());
    }
    assert!(parse_url("rista://tasks?vault=relative").is_err());
    // A path without a drive is not absolute on Windows.
    let vault = if cfg!(windows) { "C:/v" } else { "/v" };
    for (url, action, args) in [
        (
            "query?vault=/v&query=%5Brank%3E2%5D",
            "query",
            vec!["[rank>2]"],
        ),
        ("tasks?vault=/v&query=R%C3%ADo", "tasks", vec!["Río"]),
        (
            "template?vault=/v&file=A.md&template=R%C3%ADo&expect=0123456789abcdef",
            "template",
            vec!["A.md", "Río", "--expect", "0123456789abcdef"],
        ),
    ] {
        let url = url.replace("/v", vault);
        let parsed = parse_url(&format!("rista://{url}")).unwrap();
        assert_eq!(parsed.origin, RequestOrigin::Url);
        assert_eq!(
            parsed.command,
            request(Path::new(vault), action, &args).command
        );
    }
    assert!(!root.join(".rista").exists());
}
