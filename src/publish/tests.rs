use super::*;
use crate::export::tests::style;
use std::fs;

#[test]
fn omitted_note_count_is_distinct_from_the_number_of_links() {
    let root = Path::new("/vault");
    let review = |text| {
        render(
            text,
            &root.join("Here.md"),
            Some(root),
            &[root.join("Sound map.md"), root.join("Pier.md")],
            &style(),
            &HashMap::new(),
        )
        .unwrap()
    };
    let pair = review("[[Sound map]] [listen](Sound%20map.md)");
    assert_eq!(
        pair.omission_summary(Language::Norwegian),
        "2 lenker til 1 notat utelatt"
    );
    let many = review("[[Sound map]] [[Sound map]] [[Pier]]");
    assert_eq!(
        many.omission_summary(Language::English),
        "3 links to 2 notes omitted"
    );
    assert_eq!(
        many.omitted_targets
            .iter()
            .map(|target| target.review_label(Language::English))
            .collect::<Vec<_>>(),
        ["Sound map.md · 2 links", "Pier.md"]
    );
}

#[test]
fn review_groups_a_private_note_across_link_spellings_but_counts_every_link() {
    let root = Path::new("/vault");
    let page = render(
        "[[Missing]] [[Sound map]] [listen](Sound%20map.md) [[Missing]]",
        &root.join("Logbook/Here.md"),
        Some(root),
        &[root.join("Logbook/Sound map.md")],
        &style(),
        &HashMap::new(),
    )
    .unwrap();
    assert_eq!(page.omitted_links, 4);
    assert_eq!(page.omitted_targets.len(), 2);
    assert_eq!(page.omitted_targets[0].target, "Logbook/Sound map.md");
    assert_eq!(page.omitted_targets[0].reason, Reason::Excluded);
    assert_eq!(page.omitted_targets[1].reason, Reason::Unresolved);
    assert_eq!(
        page.omitted_targets[0].review_label(Language::English),
        "Logbook/Sound map.md · 2 links"
    );
    assert_eq!(
        page.omitted_targets[1].review_label(Language::Norwegian),
        "Missing · 2 lenker"
    );
    assert_eq!(
        page.omission_summary(Language::English),
        "4 links to 2 destinations omitted"
    );
    assert!(!page.html.contains("Sound%20map.md"));
    assert!(!page.html.contains("/vault"));
}

#[test]
fn publish_only_the_selected_body_and_reviewed_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let note = root.join("Private filename.md");
    let sibling = root.join("Secret.md");
    let image = root.join("hidden-name.png");
    let hidden = root.join(".rista/history");
    fs::create_dir_all(&hidden).unwrap();
    fs::write(&sibling, "SECRET BODY").unwrap();
    let mut png = crate::math::render("x", 14., 1., gpui_kit::rgb(0).into(), true)
        .unwrap()
        .image
        .bytes()
        .to_vec();
    png.extend_from_slice(b"SECRET GPS");
    fs::write(&image, &png).unwrap();
    fs::write(hidden.join("private.png"), &png).unwrap();
    let text = r#"---
title: SECRET title
aliases: [private-alias]
...
# Sea & **sky**

%% SECRET COMMENT ![[hidden-name.png]] %%
[[Secret]] [[folder/Secret *draft*|Alias]] [local](Secret.md#private)
[reference][priv] <file:///Users/SECRET/plan.md>
![[Secret]] ![[.rista/history/private.png]] ![remote](https://private.invalid/secret.png)
![Cloud](hidden-name.png) ![[missing.pdf]]

[priv]: folder/Secret.md

<iframe src="file:///Users/SECRET"></iframe>

```dataview
from "SECRET"
```

[Read](https://example.org/) [Sky](#Sea%20sky)
"#;
    let page = render(
        text,
        &note,
        Some(&root),
        &[sibling, image],
        &style(),
        &HashMap::new(),
    )
    .unwrap();
    assert_eq!(page.title, "Sea & sky");
    assert_eq!(page.assets.len(), 1);
    assert_eq!(page.assets[0].label, "Cloud");
    assert_eq!(page.assets[0].kind, AssetKind::Image);
    assert!(page.assets[0].bytes > 0);
    assert_eq!(page.omitted_links, 5);
    assert_eq!(page.omitted_embeds, 6);
    assert!(page.html.contains("<title>Sea &amp; sky</title>"));
    assert!(page.html.contains("href=\"https://example.org/\""));
    assert_eq!(page.html.matches("data:image/png;base64,").count(), 1);
    use base64::Engine as _;
    let encoded = page
        .html
        .split_once("data:image/png;base64,")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    assert_eq!(png.len(), page.assets[0].bytes);
    assert!(!png.windows(10).any(|part| part == b"SECRET GPS"));
    for secret in [
        "secret",
        "private",
        "folder/",
        ".rista",
        "hidden-name",
        "missing.pdf",
        "/users/",
        "file:",
        "iframe",
        "dataview",
    ] {
        assert!(!page.html.to_lowercase().contains(secret), "{secret}");
    }
    assert!(render(
        "---\nkey: SECRET",
        &note,
        None,
        &[],
        &style(),
        &HashMap::new()
    )
    .is_err());
}

#[test]
fn publish_maps_only_unambiguous_included_links_and_tracks_anchors() {
    let root = Path::new("/vault");
    let here = root.join("a/start.md");
    let next = root.join("b/Blå.md");
    let private = root.join("c/Blå.md");
    let pages = HashMap::from([(next.clone(), "blue.html".into())]);
    let page = render("# Åpent hav\n\n[[b/Blå#Siste år|Next]] [More](../b/Bl%C3%A5.md#Siste%20%C3%A5r) [[Blå]] [[#Åpent hav]]",
        &here, Some(root), &[next, private], &style(), &pages).unwrap();
    assert_eq!(page.anchors, ["åpent-hav"]);
    assert_eq!(
        page.links,
        ["blue.html#siste-år", "blue.html#siste-år", "#åpent-hav"]
    );
    assert_eq!(page.omitted_links, 1);
    assert_eq!(page.omitted_targets.len(), 1);
    assert_eq!(page.omitted_targets[0].target, "Blå");
    assert_eq!(page.omitted_targets[0].reason, Reason::Ambiguous);
    assert_eq!(page.html.matches(r#"href="blue.html#siste-år""#).count(), 2);
    assert!(!page.html.contains("/vault"));
}

/// The vault's own path is `\\?\D:\…` once Windows has opened it.
#[cfg(windows)]
#[test]
fn publish_rejects_the_vault_path_in_quotes_on_windows() {
    let root = Path::new(r"\\?\D:\Notes");
    let err = render(
        r"Kept in “D:\Notes\Plan.md”",
        &root.join("Story.md"),
        Some(root),
        &[],
        &style(),
        &HashMap::new(),
    )
    .err();
    assert_eq!(err, Some(ExportError::PrivatePath));
}

#[test]
fn publish_rejects_device_paths_in_visible_text_and_code() {
    for text in [
        "Draft at /Users/Writer/Documents/Private.md",
        "file:///home/writer/private.md",
        "# /vault/private.md",
        r"See C:\Users\writer\private.md",
    ] {
        let err = render(
            text,
            Path::new("/vault/story.md"),
            None,
            &[],
            &style(),
            &HashMap::new(),
        )
        .err();
        assert_eq!(err, Some(ExportError::PrivatePath), "{text}");
    }
}
