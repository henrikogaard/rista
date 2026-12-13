use super::*;
use std::fs;

const UPDATE: &str = include_str!("../../../docs/fixtures/theme-gallery/tidepool-v2.json");
const BROKEN: &str = include_str!("../../../docs/fixtures/theme-gallery/broken.json");

fn profile() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "rista-gallery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(path.join("theme-gallery")).unwrap();
    path
}

#[test]
fn gallery_filters_local_examples_and_isolates_bad_files() {
    let root = profile();
    fs::write(root.join("theme-gallery/broken.json"), BROKEN).unwrap();
    let gallery = browse(&root);
    assert_eq!(gallery.skipped, 1);
    assert_eq!(gallery.items.len(), 3);
    let count = |query, mode, style| {
        gallery
            .items
            .iter()
            .filter(|i| i.entry.matches(query, mode, style))
            .count()
    };
    assert_eq!(count("tIDe", Some("light"), Some(Style::Cool)), 1);
    assert_eq!(count("rísta", Some("dark"), None), 2);
    assert_eq!(count("", Some("light"), Some(Style::Warm)), 0);
    assert_eq!(count("mit", None, None), 3);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gallery_rejects_non_palette_data_and_invalid_roles() {
    let good: Value = serde_json::from_str(EXAMPLES[0]).unwrap();
    for (pointer, replacement) in [
        ("/id", json!("../escape")),
        ("/format", json!(2)),
        ("/revision", json!(0)),
        ("/themes/0/mode", json!("light")),
        ("/themes/0/colors/link", json!(true)),
        ("/themes/1/highlight/syntax/comment/color", json!("invalid")),
        ("/themes/0/colors", json!({"script":"#FF00AA"})),
        (
            "/themes/0/highlight",
            json!({"syntax":{"string":{"url":"file:///theme"}}}),
        ),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(pointer).unwrap() = replacement;
        assert!(parse(&bad.to_string()).is_err(), "{pointer}");
    }
    let mut bad = good;
    bad["script"] = json!("alert(1)");
    assert!(parse(&bad.to_string()).is_err());
    assert!(parse(BROKEN).is_err());
    assert!(parse(&" ".repeat(LIMIT + 1)).is_err());
}

fn tide(root: &Path) -> Item {
    browse(root)
        .items
        .into_iter()
        .find(|i| i.entry.id == "tidepool")
        .unwrap()
}

#[test]
fn gallery_install_update_revert_remove_and_reopen_preserve_custom_palettes() {
    let root = profile();
    let themes = root.join("themes");
    fs::create_dir(&themes).unwrap();
    let custom = themes.join("mine.json");
    let original = r#"{"themes":[{"name":"My own","mode":"dark","colors":{}}]}"#;
    fs::write(&custom, original).unwrap();
    let installed = themes.join("gallery/tidepool.json");
    let incoming = root.join("theme-gallery/tidepool.json");
    let item = tide(&root);
    change(&root, &item, Change::Install).unwrap();
    let baseline = fs::read(&installed).unwrap();
    assert!(change(&root, &item, Change::Install).is_err());
    fs::write(&incoming, UPDATE).unwrap();
    let update = tide(&root);
    change(&root, &update, Change::Update).unwrap();
    assert_ne!(fs::read(&installed).unwrap(), baseline);
    assert!(change(&root, &update, Change::Remove).is_err());
    fs::remove_file(incoming).unwrap();
    let offline = theme::load_catalog(&themes, None);
    assert_eq!(
        offline.sources["Tidepool Night"]["colors"]["primary.background"],
        "#FFD195"
    );
    assert!(offline.sources.contains_key("My own"));
    change(&root, &tide(&root), Change::Revert).unwrap();
    assert_eq!(fs::read(&installed).unwrap(), baseline);
    change(&root, &tide(&root), Change::Remove).unwrap();
    assert!(!installed.exists());
    assert_eq!(fs::read_to_string(custom).unwrap(), original);
    assert!(!theme::load_catalog(&themes, None)
        .sources
        .contains_key("Tidepool Day"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gallery_samples_and_native_theme_agree_in_both_appearances() {
    use gpui_kit::component::Theme;
    use std::rc::Rc;

    let mut native = Theme::default();
    for raw in EXAMPLES.into_iter().chain([UPDATE]) {
        let entry = parse(raw).unwrap();
        assert_eq!(
            parse(&serde_json::to_string_pretty(&entry).unwrap()).unwrap(),
            entry
        );
        for variant in &entry.themes {
            let dark = variant["mode"] == "dark";
            let c = |key| pair::color(variant, key, &BASES[usize::from(!dark)]);
            native.apply_config(&Rc::new(serde_json::from_value(variant.clone()).unwrap()));
            assert_eq!(native.is_dark(), dark);
            assert_eq!(native.group_box, c("group_box.background"));
            assert_eq!(native.primary, c("primary.background"));
            assert_eq!(native.link, c("link"));
            for (ink, paper) in [
                ("foreground", "group_box.background"),
                ("link", "group_box.background"),
                ("primary.foreground", "primary.background"),
                ("syntax.keyword", "rista.code"),
            ] {
                assert!(
                    pair::contrast(c(ink), c(paper)) >= 4.5,
                    "{} {ink}",
                    variant["name"]
                );
            }
        }
    }
}

#[test]
fn gallery_blocks_stale_updates_and_preserves_valid_or_broken_edits() {
    let root = profile();
    let themes = root.join("themes");
    let file = themes.join("gallery/tidepool.json");
    let update = root.join("theme-gallery/new.json");
    change(&root, &tide(&root), Change::Install).unwrap();
    let original = fs::read_to_string(&file).unwrap();
    fs::write(&update, UPDATE).unwrap();
    let reviewed = tide(&root);
    fs::write(&update, UPDATE.replace("#FFD195", "#F0F0F0")).unwrap();
    assert_eq!(
        change(&root, &reviewed, Change::Update),
        Err(store::Failure::Changed)
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    fs::write(&update, UPDATE).unwrap();
    let edit = original.replace("#7FE5D4", "#ABCDEF");
    fs::write(&file, &edit).unwrap();
    assert_eq!(
        theme::load_catalog(&themes, None).sources["Tidepool Night"]["colors"]
            ["primary.background"],
        "#ABCDEF"
    );
    let changed = tide(&root);
    assert!(changed.modified());
    for action in [Change::Update, Change::Remove, Change::Revert] {
        assert_eq!(
            change(&root, &changed, action),
            Err(store::Failure::Changed)
        );
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), edit);
    fs::write(&file, "{").unwrap();
    assert!(change(&root, &changed, Change::Restore).is_err());
    assert_eq!(
        theme::load_catalog(&themes, None).sources["Tidepool Night"]["colors"]
            ["primary.background"],
        "#7FE5D4"
    );
    let first = themes.join("gallery/tidepool-1.backup");
    fs::write(&first, "previous backup").unwrap();
    change(&root, &tide(&root), Change::Restore).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    assert_eq!(fs::read_to_string(first).unwrap(), "previous backup");
    assert_eq!(
        fs::read_to_string(themes.join("gallery/tidepool-2.backup")).unwrap(),
        "{"
    );
    change(&root, &tide(&root), Change::Update).unwrap();
    fs::write(&file, &edit).unwrap();
    assert!(change(&root, &tide(&root), Change::Revert).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), edit);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gallery_never_claims_personal_names_files_or_unrelated_receipts() {
    let root = profile();
    let themes = root.join("themes");
    fs::create_dir_all(themes.join("gallery")).unwrap();
    let custom = themes.join("manual.json");
    let copy = themes.join("gallery/tidepool.json");
    let receipt = copy.with_extension("receipt");
    let collision = r#"{"themes":[{"name":"Tidepool Day","mode":"light","colors":{}}]}"#;
    let item = tide(&root);
    fs::write(&custom, collision).unwrap();
    assert_eq!(
        change(&root, &item, Change::Install),
        Err(store::Failure::Collision)
    );
    assert_eq!(fs::read_to_string(&custom).unwrap(), collision);
    assert!(!copy.exists());
    fs::remove_file(&custom).unwrap();
    fs::write(&copy, EXAMPLES[0]).unwrap();
    assert!(change(&root, &item, Change::Install).is_err());
    assert_eq!(fs::read_to_string(&copy).unwrap(), EXAMPLES[0]);
    fs::remove_file(&copy).unwrap();
    change(&root, &item, Change::Install).unwrap();
    let reviewed = tide(&root);
    let baseline = fs::read(&copy).unwrap();
    fs::write(&custom, collision).unwrap();
    let catalog = theme::load_catalog(&themes, None);
    assert_eq!(catalog.sources["Tidepool Day"]["colors"], json!({}));
    assert!(!catalog.sources.contains_key("Tidepool Night"));
    fs::write(
        &receipt,
        fs::read_to_string(&receipt)
            .unwrap()
            .replace("rista-theme-gallery/1", "other"),
    )
    .unwrap();
    assert!(change(&root, &reviewed, Change::Remove).is_err());
    assert!(change(&root, &tide(&root), Change::Install).is_err());
    assert_eq!(fs::read(&copy).unwrap(), baseline);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gallery_checks_creators_and_keeps_local_themes_without_the_source() {
    let root = profile();
    let source = root.join("theme-gallery/local.json");
    fs::write(&source, UPDATE.replace("Rísta", "Someone else")).unwrap();
    assert_eq!(browse(&root).skipped, 1);
    assert_eq!(tide(&root).entry.revision, 1);
    fs::write(
        &source,
        EXAMPLES[0]
            .replace("tidepool", "cove")
            .replace("Tidepool", "Cove"),
    )
    .unwrap();
    let cove = browse(&root)
        .items
        .into_iter()
        .find(|i| i.entry.id == "cove")
        .unwrap();
    change(&root, &cove, Change::Install).unwrap();
    fs::remove_file(source).unwrap();
    let offline = browse(&root)
        .items
        .into_iter()
        .find(|i| i.entry.id == "cove")
        .unwrap();
    assert_eq!(offline.revision(), Some(1));
    change(&root, &offline, Change::Remove).unwrap();
    assert_eq!(browse(&root).items.len(), EXAMPLES.len());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn gallery_skips_symlinks_and_never_replaces_their_targets() {
    use std::os::unix::fs::symlink;
    let root = profile();
    let target = root.join("other.json");
    fs::write(&target, UPDATE).unwrap();
    symlink(&target, root.join("theme-gallery/link.json")).unwrap();
    assert_eq!(browse(&root).skipped, 1);
    assert_eq!(tide(&root).entry.revision, 1);
    let folder = root.join("themes/gallery");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("tidepool.json");
    symlink(&target, &path).unwrap();
    assert!(change(&root, &tide(&root), Change::Install).is_err());
    assert!(path.is_symlink());
    fs::remove_file(&path).unwrap();
    change(&root, &tide(&root), Change::Install).unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&target, &path).unwrap();
    for action in [Change::Remove, Change::Restore] {
        assert!(change(&root, &tide(&root), action).is_err());
    }
    assert!(path.is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), UPDATE);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gallery_bounds_local_scans_and_filters_without_rereading_files() {
    use std::time::Instant;

    let root = profile();
    let start = Instant::now();
    let examples = browse(&root);
    let small = start.elapsed();
    let source = root.join("theme-gallery");
    for i in 0..66 {
        let raw = EXAMPLES[2]
            .replace("linen", &format!("linen-{i}"))
            .replace("Linen", &format!("Linen {i}"));
        fs::write(source.join(format!("{i:02}.json")), raw).unwrap();
    }
    let start = Instant::now();
    let full = browse(&root);
    let large = start.elapsed();
    assert_eq!(full.items.len(), examples.items.len() + 64);
    assert_eq!(full.skipped, 2);
    assert!(!full.items.iter().any(|i| i.entry.id == "linen-64"));
    fs::remove_dir_all(&root).unwrap();
    let start = Instant::now();
    for i in 0..64 {
        let query = format!("linen-{i}");
        assert!(full.items.iter().any(|item| item.entry.matches(
            &query,
            Some("light"),
            Some(Style::Quiet)
        )));
    }
    eprintln!(
        "Gallery scan, examples {small:?}, with 64 files {large:?}, 64 in-memory searches {:?}",
        start.elapsed()
    );
}
