use super::*;
use serde_json::json;

fn vault() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "rista-clip-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    root.canonicalize().unwrap()
}

fn article() -> serde_json::Value {
    let png = resvg::tiny_skia::Pixmap::new(2, 1)
        .unwrap()
        .encode_png()
        .unwrap();
    json!({
        "title":"Río: \"Fjord\"",
        "source":"https://example.org/notes?a=1&b=2",
        "created":"2026-12-13T10:05:01",
        "markdown":"## Snow\n\n[Site](<https://example.org>)\n\n{{image:1}} {{image:2}}",
        "images":[
            {"alt":"A [view]", "url":"https://example.org/a.jpg", "png":STANDARD.encode(png)},
            {"alt":"Lost", "url":"https://example.org/lost", "png":"invalid"}
        ],
        "omitted":0
    })
}

fn parse(value: serde_json::Value) -> Clip {
    Clip::parse(&serde_json::to_vec(&value).unwrap()).unwrap()
}

#[test]
fn portable_capture_keeps_metadata_and_falls_back_to_links() {
    let root = vault();
    let clip = parse(article());
    assert!(clip.images[0].png.is_some());
    assert!(clip.images[1].png.is_none());
    let path = clip.save(&root, "Inbox").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(path, root.join("Inbox/2026-12-13 1005 Río Fjord.md"));
    assert_eq!(crate::inbox::created_at(&text), Some(clip.created));
    assert!(text.contains("title: \"Río: \\\"Fjord\\\"\""));
    assert!(text.contains("source: \"https://example.org/notes?a=1&b=2\""));
    assert!(text.contains("## Snow\n\n[Site](<https://example.org>)"));
    assert!(text.contains(r"![A \[view\]](assets/clip-20261213-100501-1.png)"));
    assert!(text.contains("[Lost](<https://example.org/lost>)"));
    assert!(!text.contains("{{image:"));
    assert_eq!(
        fs::read(root.join("Inbox/assets/clip-20261213-100501-1.png")).unwrap(),
        *clip.images[0].png.as_ref().unwrap()
    );
    assert!(clip.save(&root, "Inbox").is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), text);
    assert_eq!(fs::read_dir(root.join("Inbox/assets")).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn edits_deselection_and_removed_markers_leave_no_orphans() {
    let root = vault();
    let mut clip = parse(article());
    clip.title = "Edited".into();
    clip.images[0].include = false;
    let path = clip.save(&root, "Deep/Research").unwrap();
    assert!(fs::read_to_string(path)
        .unwrap()
        .contains("[A \\[view\\]](<https://example.org/a.jpg>)"));
    assert!(!root.join("Deep/Research/assets").exists());
    clip.markdown.clear();
    clip.images[0].include = true;
    let bookmark = clip.save(&root, "").unwrap();
    assert!(fs::read_to_string(bookmark)
        .unwrap()
        .contains("<https://example.org/notes?a=1&b=2>"));
    assert!(!root.join("assets").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn refuses_untrusted_paths_and_invalid_input_before_creating_files() {
    let root = vault();
    let mut value = article();
    value["vault"] = json!("/tmp");
    assert!(Clip::parse(value.to_string().as_bytes()).is_err());
    let mut clip = parse(article());
    for folder in ["../Other", "/tmp", ".rista", "Inbox/.git"] {
        assert!(clip.save(&root, folder).is_err());
    }
    for source in [
        "file:///etc/passwd",
        "https://user:pw@example.org",
        "javascript:void(0)",
    ] {
        clip.source = source.into();
        assert!(clip.save(&root, "Inbox").is_err());
    }
    clip.source = "https://example.org".into();
    clip.markdown = "x".repeat(cli::MAX_NOTE_BYTES);
    assert!(clip.save(&root, "Inbox").is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_assets_and_never_overwrites_foreign_files() {
    let root = vault();
    let clip = parse(article());
    fs::create_dir(root.join("Inbox")).unwrap();
    std::os::unix::fs::symlink(&root, root.join("Inbox/assets")).unwrap();
    assert!(clip.save(&root, "Inbox").is_err());
    assert_eq!(fs::read_dir(root.join("Inbox")).unwrap().count(), 1);
    fs::create_dir(root.join("assets")).unwrap();
    let existing = root.join("assets/clip-20261213-100501-1.png");
    fs::write(&existing, "unrelated").unwrap();
    let note = clip.save(&root, "").unwrap();
    assert_eq!(fs::read_to_string(existing).unwrap(), "unrelated");
    assert!(fs::read_to_string(note)
        .unwrap()
        .contains("assets/clip-20261213-100501-1-2.png"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_late_note_collision_rolls_back_only_new_images() {
    let root = vault();
    let note = root.join("Claimed.md");
    let asset = root.join("assets/new.png");
    fs::write(&note, "other writer").unwrap();
    let bytes = vec![1, 2, 3];
    assert!(publish(&root, &note, "clip", &[(asset.clone(), &bytes)]).is_err());
    assert_eq!(fs::read_to_string(note).unwrap(), "other writer");
    assert!(!asset.exists());
    assert_eq!(fs::read_dir(root.join("assets")).unwrap().count(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_or_oversized_snapshots_are_never_used_as_local_assets() {
    let mut value = article();
    let mut bytes = STANDARD
        .decode(value["images"][0]["png"].as_str().unwrap())
        .unwrap();
    bytes[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    value["images"][0]["png"] = json!(STANDARD.encode(bytes));
    value["images"][1]["url"] = json!("file:///outside");
    let clip = parse(value);
    assert!(clip.images.iter().all(|i| !i.include && i.png.is_none()));
    assert!(clip.images[1].url.is_none());
    assert!(Clip::parse(&vec![b' '; MAX_CLIP + 1]).is_err());
}
