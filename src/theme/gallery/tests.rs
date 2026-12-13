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
