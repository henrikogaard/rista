use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Export {
    source: PathBuf,
    destination: PathBuf,
}

impl Export {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rista-import-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let source = dir.join("Export");
        fs::create_dir(&source).unwrap();
        Self {
            source,
            destination: dir.join("Notes"),
        }
    }

    fn add(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn preview(&self) -> Plan {
        preview(&self.source, &self.destination, Language::English).unwrap()
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        fs::remove_dir_all(self.source.parent().unwrap()).unwrap();
    }
}

#[test]
fn three_markdown_exports_round_trip_and_repeat() {
    for (start, target, link) in [
        (
            "Start 0123456789abcdef0123456789abcdef.md",
            "År/By 9876543210abcdef9876543210abcdef.md",
            "[By](År/By%209876543210abcdef9876543210abcdef.md#kai)",
        ),
        ("Bear.md", "År/By.md", "[[By#kai|By]]"),
        ("Apple Notes.md", "År/By.md", "[By](År/By.md#kai)"),
    ] {
        let export = Export::new();
        let body = format!("---\ntags: [reise]\ndate: 2026-01-01\n---\n# Start\n{link} #tur **bold**\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n![foto](År/a%20b.png)\n![lost](missing.jpg)\n");
        export.add(start, &body);
        export.add(target, "# By\n## kai");
        export.add("Nord/Tur.md", "# Tur");
        export.add("Sør/Tur.md", "# Tur");
        export.add("År/a b.png", include_bytes!("../../assets/icon.png"));
        export.add("Table.csv", "name,value\nÅ,3\n");
        export.add("legacy.html", "<aside>extra</aside>");
        let plan = export.preview();
        assert!(!export.destination.exists());
        assert_eq!(plan.files.len(), 6);
        assert_eq!(plan.new_count(), 6);
        assert!(plan.can_apply());
        assert!(plan
            .warnings
            .iter()
            .any(|w| w.contains("missing.jpg") && w.contains(start)));
        assert!(plan.warnings.iter().any(|w| w.contains("legacy.html")));
        assert!(!plan.warnings.iter().any(|w| w.contains("a%20b.png")));
        assert_eq!(plan.apply().unwrap(), 6);
        let output = fs::read_to_string(export.destination.join(start)).unwrap();
        assert_eq!(output, body.replace("[[By#kai|By]]", "[By](År/By.md#kai)"));
        assert_eq!(
            crate::properties::note_tags(&output, &crate::properties::properties(&output)),
            ["reise", "tur"]
        );
        assert_eq!(fs::read_to_string(export.source.join(start)).unwrap(), body);
        for path in [
            target,
            "Nord/Tur.md",
            "Sør/Tur.md",
            "År/a b.png",
            "Table.csv",
        ] {
            assert_eq!(
                fs::read(export.source.join(path)).unwrap(),
                fs::read(export.destination.join(path)).unwrap()
            );
        }
        let again = export.preview();
        assert_eq!(again.new_count(), 0);
        assert_eq!(again.apply().unwrap(), 0);
    }
}

#[test]
fn protected_text_ambiguous_and_external_links_stay_intact() {
    let export = Export::new();
    let text = "---\na: '[[Book]]'\n---\n[[Tur]] [[Lost]] `[[Book]]` \\[[Book]]\n\n~~~\n[[Book]]\n~~~\n\n[Site](https://example.com) [Bear](bear://x-callback-url/open-note?id=1) [Outside](../x.pdf)\n\n![A][img]\n\n[img]: Attach/missing.png\n\n<aside>extra</aside>";
    export.add("Book.md", text);
    export.add("A/Tur.md", "A");
    export.add("B/Tur.md", "B");
    let plan = export.preview();
    for problem in [
        "Tur",
        "Lost",
        "bear://",
        "../x.pdf",
        "Attach/missing.png",
        "HTML",
    ] {
        assert!(
            plan.warnings.iter().any(|w| w.contains(problem)),
            "{problem} {:?}",
            plan.warnings
        );
    }
    plan.apply().unwrap();
    assert_eq!(
        fs::read_to_string(export.destination.join("Book.md")).unwrap(),
        text
    );
}

#[test]
fn resume_skips_identical_bytes_and_never_overwrites_collisions() {
    let export = Export::new();
    export.add("A.md", "same");
    export.add("B.md", "new");
    fs::create_dir(&export.destination).unwrap();
    let a = export.destination.join("A.md");
    fs::write(&a, "edited").unwrap();
    let conflict = export.preview();
    assert!(!conflict.can_apply());
    assert!(conflict.apply().is_err());
    assert!(!export.destination.join("B.md").exists());
    assert_eq!(fs::read_to_string(&a).unwrap(), "edited");
    fs::write(&a, "same").unwrap();
    let resume = export.preview();
    assert_eq!(resume.new_count(), 1);
    assert_eq!(resume.apply().unwrap(), 1);
    assert_eq!(
        fs::read_to_string(export.destination.join("B.md")).unwrap(),
        "new"
    );
}

#[test]
fn source_and_destination_changes_require_another_preview() {
    let export = Export::new();
    export.add("A.md", "before");
    let plan = export.preview();
    export.add("A.md", "edited");
    assert!(plan.apply().is_err());
    assert!(!export.destination.exists());
    let plan = export.preview();
    fs::create_dir(&export.destination).unwrap();
    fs::write(export.destination.join("A.md"), "mine").unwrap();
    assert!(plan.apply().is_err());
    assert_eq!(
        fs::read_to_string(export.destination.join("A.md")).unwrap(),
        "mine"
    );
    for target in [
        export.source.clone(),
        export.source.join("sub"),
        export.source.parent().unwrap().to_owned(),
    ] {
        assert!(preview(&export.source, &target, Language::English).is_err());
    }
}

#[cfg(unix)]
#[test]
fn links_hidden_state_and_binary_notes_are_never_copied() {
    use std::os::unix::fs::symlink;
    let export = Export::new();
    export.add("Sub/A.md", "ok");
    export.add(".rista/preferences.md", "hidden");
    export.add("binary.md", [0xff]);
    export.add("nul.md", [0]);
    symlink(export.source.join("Sub"), export.source.join("Alias")).unwrap();
    let plan = export.preview();
    assert_eq!(plan.new_count(), 1);
    assert_eq!(plan.warnings.len(), 4);
    fs::create_dir(&export.destination).unwrap();
    symlink(&export.source, export.destination.join("Sub")).unwrap();
    assert!(plan.apply().is_err());
    assert!(!export.source.join("A.md").exists());
    assert!(!export.preview().can_apply());
}

#[test]
fn portable_name_collisions_are_detected_even_on_case_sensitive_volumes() {
    assert_eq!(
        key(Path::new("Å/BOOK.md")),
        key(Path::new("a\u{30a}/book.MD"))
    );
}

#[test]
fn nested_images_and_ambiguous_path_links_are_flagged() {
    let export = Export::new();
    export.add(
        "Guide.md",
        "[![photo](lost.png)](https://example.com)\n\n[[A/Sub]]",
    );
    export.add("A/Sub.md", "one");
    export.add("A/Sub.markdown", "two");
    let plan = export.preview();
    for target in ["lost.png", "A/Sub"] {
        assert!(plan.warnings.iter().any(|w| w.contains(target)), "{target}");
    }
    plan.apply().unwrap();
    assert_eq!(
        fs::read(export.source.join("Guide.md")).unwrap(),
        fs::read(export.destination.join("Guide.md")).unwrap()
    );
}

#[test]
fn unsupported_bundles_remain_together_in_the_source() {
    let export = Export::new();
    export.add("Welcome.md", "# Hello");
    export.add("Backup.textbundle/text.md", "private");
    export.add("Backup.textbundle/assets/image.jpg", "photo");
    let plan = export.preview();
    assert_eq!(plan.new_count(), 1);
    assert!(plan
        .warnings
        .iter()
        .any(|w| w.contains("Backup.textbundle")));
}

#[cfg(unix)]
#[test]
fn no_clobber_even_after_the_last_check() {
    use std::os::unix::fs::symlink;
    let export = Export::new();
    export.add("New.md", "new");
    let plan = export.preview();
    let other = export.source.parent().unwrap().join("other");
    fs::create_dir(&other).unwrap();
    symlink(&other, &export.destination).unwrap();
    assert!(install(&export.destination, &plan.files[0]).is_err());
    assert!(!other.join("New.md").exists());
    fs::write(other.join("New.md"), "mine").unwrap();
    assert!(install(&other, &plan.files[0]).is_err());
    assert_eq!(fs::read_to_string(other.join("New.md")).unwrap(), "mine");
}

#[cfg(unix)]
#[test]
fn trailing_separator_does_not_turn_a_link_into_a_destination() {
    let export = Export::new();
    export.add("Note.md", "text");
    let other = export.source.parent().unwrap().join("other");
    fs::create_dir(&other).unwrap();
    std::os::unix::fs::symlink(&other, &export.destination).unwrap();
    let destination = export.destination.join("");
    assert!(preview(&export.source, &destination, Language::English).is_err());
}

#[test]
fn exported_dates_and_relative_paths_survive_wiki_conversion() {
    let export = Export::new();
    export.add("År/Note.md", "[[Min by|Kart]]");
    export.add("Bilder/Min by.md", "By");
    let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    File::options()
        .write(true)
        .open(export.source.join("År/Note.md"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    export.preview().apply().unwrap();
    let note = export.destination.join("År/Note.md");
    assert_eq!(fs::metadata(&note).unwrap().modified().unwrap(), old);
    assert_eq!(
        fs::read_to_string(note).unwrap(),
        "[Kart](../Bilder/Min%20by.md)"
    );
}
