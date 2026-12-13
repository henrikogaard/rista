use super::*;
use crate::export::tests::style;
use std::collections::HashMap;

fn snapshot(source: &Path, text: &str) -> Snapshot {
    let page = crate::publish::render(
        text,
        source,
        source.parent(),
        &[],
        &style(),
        &HashMap::new(),
    )
    .unwrap();
    Snapshot::new(page, text).unwrap()
}

#[test]
fn publish_cancel_preview_update_and_remove_only_the_reviewed_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let vault = root.join("vault");
    let folder = root.join("public");
    let config = root.join("config");
    let source = vault.join("Private name.md");
    fs::create_dir(&folder).unwrap();
    fs::create_dir(&vault).unwrap();
    fs::write(&source, "saved").unwrap();
    fs::write(vault.join("Private.md"), "secret").unwrap();
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    let open = || Destination::inspect(&source, Some(&vault), &folder, &config).unwrap();
    let first = snapshot(&source, "# Hello\n\n[[Private]]");
    let preview = first.preview.path().to_owned();
    assert!(preview.is_file());
    assert!(!open().published());
    drop(first);
    assert!(!preview.exists());
    assert!(!folder.join("index.html").exists());
    assert!(!config.exists());

    let first = snapshot(&source, "# Hello\n\n[[Private]]");
    let fresh = open();
    let result = fresh.apply(Some(&first)).unwrap();
    let output = folder.join("index.html");
    assert_eq!(
        fs::read(&output).unwrap(),
        fs::read(first.preview.path()).unwrap()
    );
    assert!(!fs::read_to_string(&output).unwrap().contains("Private"));
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    assert_eq!(result.number(), 1);
    assert_eq!(open().status(&first), Status::Current);
    assert!(fresh.apply(Some(&first)).is_err());
    let second = snapshot(&source, "# New");
    assert_eq!(open().status(&second), Status::Changed);
    let private_edit = snapshot(&source, "%%comment%%# Hello\n\n[[Private]]");
    assert_eq!(open().status(&private_edit), Status::Changed);
    let updated = open().apply(Some(&second)).unwrap();
    assert_eq!(updated.number(), 2);
    assert_eq!(open().status(&second), Status::Current);
    assert!(result.apply(None).is_err());
    assert_eq!(fs::read_to_string(&output).unwrap(), second.page.html);
    assert!(
        Destination::inspect(&vault.join("Private.md"), Some(&vault), &folder, &config).is_err()
    );
    assert!(!open().apply(None).unwrap().published());
    assert!(!output.exists());
    assert_eq!(fs::read_to_string(folder.join("keep.txt")).unwrap(), "keep");
    assert_eq!(fs::read_to_string(source).unwrap(), "saved");
}

#[test]
fn publish_preserves_collisions_changed_output_and_failed_receipts() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let folder = root.join("out");
    let target = folder.join("index.html");
    let config = root.join("config");
    let note = root.join("note.md");
    fs::create_dir(&folder).unwrap();
    fs::write(&note, "# Mine").unwrap();
    assert!(Destination::inspect(&note, Some(&root), &folder, &config).is_err());
    let open = || Destination::inspect(&note, None, &folder, &config);
    let new = open().unwrap();
    let review = snapshot(&note, "# Mine");
    fs::write(&config, "not a directory").unwrap();
    assert!(new.apply(Some(&review)).is_err());
    assert!(!target.exists());
    fs::remove_file(&config).unwrap();
    fs::write(&target, "other").unwrap();
    assert!(open().is_err());
    assert!(new.apply(Some(&review)).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "other");
    fs::remove_file(&target).unwrap();
    let owned = new.apply(Some(&review)).unwrap();
    fs::write(&target, "edited outside").unwrap();
    assert!(open().is_err());
    assert!(owned.apply(Some(&review)).is_err());
    assert!(owned.apply(None).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "edited outside");
    #[cfg(unix)]
    {
        // Even identical bytes in a different file do not confer ownership.
        fs::rename(&target, folder.join("other.html")).unwrap();
        fs::write(&target, &review.page.html).unwrap();
        assert!(owned.apply(None).is_err());
        fs::remove_file(&target).unwrap();
        std::os::unix::fs::symlink(&note, &target).unwrap();
        assert!(owned.apply(None).is_err());
        assert!(new.apply(Some(&review)).is_err());
        assert!(target.is_symlink());
        assert_eq!(fs::read_to_string(&note).unwrap(), "# Mine");
        fs::rename(&folder, root.join("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(new.apply(Some(&review)).is_err());
        assert!(!target.exists());
    }
}
