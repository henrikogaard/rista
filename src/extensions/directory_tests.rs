use super::*;
use crate::extensions::tests::TempDir;
use serde_json::json;
use std::cell::Cell;

const SAMPLE: &[u8] = include_bytes!("../../docs/fixtures/plugin-directory.json");

fn fixture() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    let temp = TempDir::new();
    let root = temp.path().canonicalize().unwrap();
    let user = root.join("profile");
    let catalog = root.join("catalog.json");
    fs::write(&catalog, SAMPLE).unwrap();
    (temp, root, user, catalog)
}

fn release(root: &Path, user: &Path, catalog: &Path, index: usize) -> Review {
    load(root, user, Some(catalog))
        .unwrap()
        .remove(index)
        .unwrap()
        .review
        .unwrap()
}

#[test]
fn offline_search_and_cancel_are_read_only_and_bad_entries_are_isolated() {
    let (_temp, root, user, catalog) = fixture();
    let entries = load(&root, &user, Some(&catalog)).unwrap();
    assert_eq!(entries.len(), 5);
    let first = entries[0].as_ref().unwrap();
    for query in [
        "coast",
        "havneoppgave",
        "listen",
        "1.0.0",
        "macos",
        "statusmelding",
    ] {
        assert!(first.matches(query), "{query}");
    }
    assert!(!first.matches("seabirds"));
    assert_eq!(first.review.as_ref().unwrap().action, Action::Install);
    for (i, problem) in [
        (2, Problem::Unavailable),
        (3, Problem::Incompatible),
        (4, Problem::Invalid),
    ] {
        assert_eq!(
            entries[i].as_ref().unwrap().review.as_ref().unwrap_err(),
            &problem
        );
    }
    drop(entries);
    assert!(!root.join(".rista").exists());
    assert!(!user.exists());
    assert!(load(&root, &user, None).unwrap().is_empty());
    assert!(!root.join(".rista").exists());
}

#[test]
fn reviewed_update_and_offline_restore_clear_access_and_preserve_the_vault() {
    let (_temp, root, user, catalog) = fixture();
    let note = root.join("journal.md");
    let text = "---\nlocation: coast\n---\n# Notes\n";
    fs::write(&note, text).unwrap();
    let target = root.join(".rista/plugins/harbour-prompt.json");
    let cleared = Cell::new(0);
    let forget = |path: &Path| {
        assert_eq!(path, target);
        cleared.set(cleared.get() + 1);
        Ok(())
    };
    let first = release(&root, &user, &catalog, 0);
    first.apply_with(&root, &user, forget).unwrap();
    let original = fs::read(&target).unwrap();
    let update = release(&root, &user, &catalog, 1);
    assert_eq!(update.action, Action::Update);
    assert_eq!(update.added(), [Capability::Insert]);
    assert!(update.removed().is_empty());
    assert!(update
        .apply_with(
            &root,
            &user,
            |_| Err(io::ErrorKind::PermissionDenied.into())
        )
        .is_err());
    assert_eq!(fs::read(&target).unwrap(), original);
    update.apply_with(&root, &user, forget).unwrap();
    let installed = Registry::load(&user, Some(&root)).native;
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].plugin.version, "1.1.0");
    assert_eq!(
        load(&root, &user, Some(&catalog)).unwrap()[0]
            .as_ref()
            .unwrap()
            .review
            .as_ref()
            .unwrap_err(),
        &Problem::Older
    );
    fs::rename(&catalog, root.join("unmounted")).unwrap();
    let restore = load(&root, &user, None)
        .unwrap()
        .remove(0)
        .unwrap()
        .review
        .unwrap();
    assert_eq!(restore.action, Action::Restore);
    assert_eq!(restore.removed(), [Capability::Insert]);
    restore.apply_with(&root, &user, forget).unwrap();
    assert_eq!(cleared.get(), 3);
    assert_eq!(fs::read(&target).unwrap(), original);
    assert_eq!(fs::read_to_string(note).unwrap(), text);
    assert_eq!(fs::read(root.join("unmounted")).unwrap(), SAMPLE);
}

#[test]
fn reject_replaced_manifests_duplicate_ids_and_conflicting_paths_before_revocation() {
    let (_temp, root, user, catalog) = fixture();
    let first = release(&root, &user, &catalog, 0);
    let target = root.join(".rista/plugins/harbour-prompt.json");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, b"unrelated").unwrap();
    assert!(first
        .apply_with(&root, &user, |_| panic!("must not revoke"))
        .is_err());
    assert_eq!(fs::read(&target).unwrap(), b"unrelated");
    fs::rename(&target, root.join("other")).unwrap();
    first.apply_with(&root, &user, |_| Ok(())).unwrap();
    let update = release(&root, &user, &catalog, 1);
    fs::create_dir(&user).unwrap();
    fs::copy(&target, user.join("existing.json")).unwrap();
    assert!(update
        .apply_with(&root, &user, |_| panic!("must not revoke"))
        .is_err());
    fs::rename(&user, root.join("elsewhere")).unwrap();
    let edited = fs::read_to_string(&target)
        .unwrap()
        .replace("Harbour prompt", "Edited");
    fs::write(&target, &edited).unwrap();
    assert!(update
        .apply_with(&root, &user, |_| panic!("must not revoke"))
        .is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), edited);
}

#[test]
fn an_edit_during_approval_is_never_overwritten() {
    let (_temp, root, user, catalog) = fixture();
    release(&root, &user, &catalog, 0)
        .apply_with(&root, &user, |_| Ok(()))
        .unwrap();
    let update = release(&root, &user, &catalog, 1);
    assert_eq!(
        update.apply_with(&root, &user, |path| fs::write(path, "external edit")),
        Err(Problem::Changed)
    );
    assert_eq!(fs::read_to_string(&update.target).unwrap(), "external edit");
}

#[test]
fn malformed_mismatched_and_oversized_catalogs_never_offer_install() {
    let (_temp, root, user, catalog) = fixture();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(SAMPLE).unwrap();
    for (key, value) in [
        ("id", json!("../note")),
        ("permissions", json!(["insert"])),
        ("commands", json!([{"program":"tool"}])),
        ("version", json!("1.x")),
    ] {
        let mut row = rows[0].clone();
        row["plugin"][key] = value;
        fs::write(&catalog, json!([row]).to_string()).unwrap();
        let entry = load(&root, &user, Some(&catalog)).unwrap().remove(0);
        assert!(entry.is_err() || entry.unwrap().review.is_err());
    }
    let mut other = rows[0].clone();
    other["platforms"] = if cfg!(target_os = "macos") {
        json!(["linux"])
    } else {
        json!(["macos"])
    };
    fs::write(&catalog, json!([other]).to_string()).unwrap();
    assert_eq!(
        load(&root, &user, Some(&catalog))
            .unwrap()
            .remove(0)
            .unwrap()
            .review
            .unwrap_err(),
        Problem::Incompatible
    );
    fs::write(&catalog, b"[").unwrap();
    assert!(load(&root, &user, Some(&catalog)).is_err());
    fs::write(&catalog, vec![b' '; MAX_CATALOG_BYTES as usize + 1]).unwrap();
    assert!(load(&root, &user, Some(&catalog)).is_err());
    assert_eq!(
        version("1.10.0").unwrap().cmp(&version("1.2.0").unwrap()),
        std::cmp::Ordering::Greater
    );
}

#[cfg(unix)]
#[test]
fn refuse_linked_catalogs_and_vault_storage() {
    use std::os::unix::fs::symlink;
    let (_temp, root, user, catalog) = fixture();
    let link = root.join("link.json");
    symlink(&catalog, &link).unwrap();
    assert!(load(&root, &user, Some(&link)).is_err());
    let first = release(&root, &user, &catalog, 0);
    fs::create_dir(&user).unwrap();
    symlink(&user, root.join(".rista")).unwrap();
    assert!(first
        .apply_with(&root, &user, |_| panic!("must not revoke"))
        .is_err());
    assert!(!user.join("plugins").exists());
}
