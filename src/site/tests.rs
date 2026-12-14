use super::*;
use crate::export::tests::style;

fn garden() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().canonicalize().unwrap();
    let root = parent.join("vault");
    let output = parent.join("site");
    let config = parent.join("config");
    fs::create_dir(&output).unwrap();
    fs::create_dir(&config).unwrap();
    for name in [
        "Home.md",
        "Coast/North/Log.md",
        "Coast/South/Log.md",
        "Private.md",
    ] {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(Path::new("docs/fixtures/Garden").join(name), path).unwrap();
    }
    fs::copy("assets/icon.png", root.join("compass.png")).unwrap();
    fs::create_dir_all(root.join(".rista/history")).unwrap();
    fs::write(root.join(".rista/history/Hidden.md"), "PRIVATE_HISTORY").unwrap();
    (dir, root, output, config)
}

fn selection(root: &Path) -> Selection {
    let mut selection = Selection::default();
    selection
        .include(
            root,
            &[root.join("Coast"), root.join("Home.md")],
            &Default::default(),
        )
        .unwrap();
    selection.home = Some("Home.md".into());
    selection
}

fn build(root: &Path, selection: &Selection) -> Site {
    Site::build(
        root,
        selection,
        &Default::default(),
        &style(),
        Language::English,
    )
    .unwrap()
}

#[test]
fn only_selected_pages_and_assets_leave_the_vault() {
    let (_dir, root, output, config) = garden();
    let mut chosen = selection(&root);
    let site = build(&root, &chosen);
    assert_eq!(site.pages.len(), 3);
    let home = &site.pages["index.html"];
    assert_eq!(home.page.assets.len(), 1);
    assert_eq!(home.page.omitted_links, 3);
    assert_eq!(
        home.page
            .omitted_targets
            .iter()
            .map(|t| t.target.as_str())
            .collect::<Vec<_>>(),
        ["Log", "Private.md", "Missing"]
    );
    use crate::publish::Reason;
    assert_eq!(
        home.page
            .omitted_targets
            .iter()
            .map(|t| t.reason)
            .collect::<Vec<_>>(),
        [Reason::Ambiguous, Reason::Excluded, Reason::Unresolved]
    );
    assert_eq!(home.page.omitted_embeds, 1);
    assert_eq!(home.broken, ["#yesterday"]);
    assert!(!home.page.html.contains("href=\"#yesterday\""));
    assert_eq!(site.pages.values().filter(|p| p.collision).count(), 2);
    for (name, entry) in &site.pages {
        let html = &entry.page.html;
        assert!(html.contains("<nav"));
        assert!(html.contains("href=\"index.html\""));
        if entry.source.ends_with("North/Log.md") {
            assert!(home
                .page
                .html
                .contains(&format!("href=\"{name}#åpent-hav\"")));
            assert!(html.contains("id=\"åpent-hav\""));
        } else if entry.source.ends_with("South/Log.md") {
            assert!(home.page.html.contains(&format!("href=\"{name}#東京\"")));
            assert!(html.contains("id=\"東京\""));
        }
        for private in [
            "PRIVATE_",
            ".rista",
            "Coast/",
            "Private",
            "compass.png",
            root.to_str().unwrap(),
        ] {
            assert!(!html.contains(private), "{private}");
        }
    }
    let preview = site.preview().unwrap();
    let plan = Destination::inspect(&site, &output, &config).unwrap();
    assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
    fs::write(root.join("Home.md"), "Edit after review").unwrap();
    plan.write(&site).unwrap();
    for name in site.pages.keys() {
        assert_eq!(
            fs::read(output.join(name)).unwrap(),
            fs::read(preview.path().join(name)).unwrap()
        );
    }
    assert_eq!(fs::read_dir(&output).unwrap().count(), 3);
    chosen.every_page = true;
    let changed = build(&root, &chosen);
    assert!(changed.pages["index.html"]
        .page
        .html
        .contains("Edit after review"));
    assert!(changed
        .pages
        .values()
        .all(|entry| entry.page.html.contains("Southern shore")));
}

#[test]
fn rebuild_retires_renamed_and_withdrawn_pages_only_after_review() {
    let (_dir, root, output, config) = garden();
    fs::write(output.join("other.html"), "mine").unwrap();
    let first = build(&root, &selection(&root));
    Destination::inspect(&first, &output, &config)
        .unwrap()
        .write(&first)
        .unwrap();
    fs::rename(
        root.join("Coast/North/Log.md"),
        root.join("Coast/North/Ferry.md"),
    )
    .unwrap();
    let mut chosen = selection(&root);
    chosen.remove(Path::new("Coast/South/Log.md"));
    let second = build(&root, &chosen);
    let next = Destination::inspect(&second, &output, &config).unwrap();
    assert_eq!(next.removed.len(), 2);
    assert!(next.removed.iter().all(|name| output.join(name).exists()));
    next.write(&second).unwrap();
    assert_eq!(
        fs::read_to_string(output.join("other.html")).unwrap(),
        "mine"
    );
    assert_eq!(fs::read_dir(&output).unwrap().count(), 3);
    for (name, entry) in &second.pages {
        let html = fs::read_to_string(output.join(name)).unwrap();
        assert_eq!(entry.page.html, html);
        assert!(!html.contains("SOUTH_ONLY"));
    }
    assert!(Destination::inspect(&second, &output, &config)
        .unwrap()
        .removed
        .is_empty());
}

#[test]
fn no_unreviewed_selection_or_destination_changes() {
    let (_dir, root, output, config) = garden();
    let mut chosen = Selection::default();
    for path in [root.join(".rista"), output.clone()] {
        assert!(chosen.include(&root, &[path], &Default::default()).is_err());
    }
    assert!(chosen.notes.is_empty());
    chosen = selection(&root);
    chosen.remove(Path::new("Home.md"));
    assert!(chosen.home.is_none());
    assert!(Site::build(
        &root,
        &chosen,
        &Default::default(),
        &style(),
        Language::English
    )
    .is_err());
    let site = build(&root, &selection(&root));
    assert!(Destination::inspect(&site, &root, &config).is_err());
    assert!(Destination::inspect(&site, &root.join("Coast"), &config).is_err());
    let ready = Destination::inspect(&site, &output, &config).unwrap();
    fs::write(output.join("index.html"), "someone else").unwrap();
    assert!(ready.write(&site).is_err());
    assert!(Destination::inspect(&site, &output, &config).is_err());
    assert_eq!(
        fs::read_to_string(output.join("index.html")).unwrap(),
        "someone else"
    );
    assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
}

#[test]
fn edited_withdrawn_page_blocks_the_entire_rebuild() {
    let (_dir, root, output, config) = garden();
    let mut chosen = selection(&root);
    let first = build(&root, &chosen);
    Destination::inspect(&first, &output, &config)
        .unwrap()
        .write(&first)
        .unwrap();
    let (name, old) = first
        .pages
        .iter()
        .find(|(n, _)| *n != "index.html")
        .unwrap();
    chosen.remove(&old.source);
    let second = build(&root, &chosen);
    let next = Destination::inspect(&second, &output, &config).unwrap();
    fs::write(output.join(name), "edited").unwrap();
    assert!(next.write(&second).is_err());
    assert_eq!(fs::read_to_string(output.join(name)).unwrap(), "edited");
    assert_eq!(
        fs::read_to_string(output.join("index.html")).unwrap(),
        first.pages["index.html"].page.html
    );
}

#[test]
#[cfg(unix)]
fn symlinks_cannot_redirect_source_or_destination() {
    use std::os::unix::fs::symlink;
    let (_dir, root, output, config) = garden();
    let chosen = selection(&root);
    let site = build(&root, &chosen);
    let outside = config.join("outside");
    fs::write(&outside, "PRIVATE").unwrap();
    symlink(&output, config.join("out")).unwrap();
    assert!(Destination::inspect(&site, &config.join("out"), &config).is_err());
    assert!(Destination::inspect(&site, &config.join("out/"), &config).is_err());
    let ready = Destination::inspect(&site, &output, &config).unwrap();
    symlink(&outside, output.join("index.html")).unwrap();
    assert!(ready.write(&site).is_err());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "PRIVATE");
    fs::rename(root.join("Home.md"), root.join("Old.md")).unwrap();
    symlink(outside, root.join("Home.md")).unwrap();
    assert!(Site::build(
        &root,
        &chosen,
        &Default::default(),
        &style(),
        Language::English
    )
    .is_err());
}

#[test]
#[cfg(unix)]
fn same_path_replacements_cannot_inherit_ownership() {
    let (_dir, root, output, config) = garden();
    let site = build(&root, &selection(&root));
    let before = Destination::inspect(&site, &output, &config).unwrap();
    fs::rename(&output, output.with_file_name("original")).unwrap();
    fs::create_dir(&output).unwrap();
    assert!(before.write(&site).is_err());
    assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
    Destination::inspect(&site, &output, &config)
        .unwrap()
        .write(&site)
        .unwrap();
    let index = output.join("index.html");
    fs::rename(&index, output.join("saved")).unwrap();
    fs::copy(output.join("saved"), &index).unwrap();
    assert!(Destination::inspect(&site, &output, &config).is_err());
}

#[test]
fn sharing_the_vault_index_keeps_the_same_html() {
    use std::time::Instant;
    let root = Path::new("/vault");
    let files: Vec<_> = (0..1000)
        .map(|i| root.join(format!("note-{i}.md")))
        .collect();
    let included = files
        .iter()
        .take(24)
        .enumerate()
        .map(|(i, path)| (path.clone(), format!("page-{i}.html")))
        .collect();
    let style = style();
    let text = "# Title\n\n[[note-1]] [two](note-2.md) [[note-42]]";
    let start = Instant::now();
    let individual: Vec<_> = files
        .iter()
        .take(24)
        .map(|path| {
            publish::render(text, path, Some(root), &files, &style, &included)
                .unwrap()
                .html
        })
        .collect();
    let separate = start.elapsed();
    let start = Instant::now();
    let inventory = publish::Inventory::new(Some(root), &files, &included);
    for (path, expected) in files.iter().zip(individual) {
        let page = inventory.render(text, path, &style).unwrap();
        assert_eq!(page.html, expected);
        assert_eq!(page.omitted_targets.len(), 1);
        assert_eq!(page.omitted_targets[0].target, "note-42.md");
        assert!(!page.html.contains("note-42"));
    }
    eprintln!(
        "24 pages from 1000 notes, per-page index {separate:?}, shared index {:?}",
        start.elapsed()
    );
}
