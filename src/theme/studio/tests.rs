use super::{pair, theme, Hsla, Pair, ROLES};
use gpui_kit::component::Colorize;

fn graphite() -> Pair {
    let json = theme::builtin_json();
    Pair(["Graphite Night", "Graphite Day"].map(|name| {
        json["themes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
            .clone()
    }))
}

#[test]
fn malformed_syntax_is_rejected_before_install() {
    let mut pack = theme::builtin_json();
    pack["themes"][0]["highlight"]["syntax"]["keyword"]["color"] = "#broken".into();
    assert!(theme::parse_custom(&pack.to_string()).is_err());
}

#[test]
fn malformed_custom_token_is_rejected() {
    assert!(
        theme::parse_custom(r#"{"themes":[{"name":"Mine","colors":{"rista.tag":42}}]}"#).is_err()
    );
}

#[test]
fn every_role_round_trips_independently_through_a_portable_pair() {
    let original = graphite();
    let mut draft = original.clone();
    draft.0[0]["vendor.extra"] = true.into();
    for (i, hex) in ["#8acce080", "#ab240b"].into_iter().enumerate() {
        for &(key, _, _) in ROLES {
            pair::set(&mut draft.0[i], key, Hsla::parse_hex(hex).unwrap());
        }
    }
    let pack = draft.pack("Skerries").unwrap();
    let (loaded, name) = original.with_import(&pack.to_string()).unwrap();
    assert_eq!(name, "Skerries");
    assert_eq!(loaded.0[0]["vendor.extra"], true);
    for (i, hex) in ["#8acce080", "#ab240b"].into_iter().enumerate() {
        for &(key, _, _) in ROLES {
            assert_eq!(
                pair::color(&loaded.0[i], key, &original.0[i]),
                Hsla::parse_hex(hex).unwrap(),
                "{key}"
            );
        }
    }
    assert_eq!(loaded.pack("Skerries").unwrap(), pack);
    assert_eq!(original.0, graphite().0);
}

#[test]
fn partial_pack_keeps_the_other_variant_and_failed_import_is_non_mutating() {
    let pair = graphite();
    let (mixed, _) = pair
        .with_import(
            r##"{"themes":[{"name":"Mine","mode":"light","colors":{"background":"#d0eebb"}}]}"##,
        )
        .unwrap();
    assert_eq!(mixed.0[0], pair.0[0]);
    assert_eq!(mixed.0[1]["name"], "Mine");
    let before = mixed.pack("Coast").unwrap();
    for bad in ["{", r#"{"themes":[]}"#, &theme::builtin_json().to_string()] {
        assert!(mixed.with_import(bad).is_err());
        assert_eq!(mixed.pack("Coast").unwrap(), before);
    }
    for bad in [" ", "Rísta", "a\nb"] {
        assert!(mixed.pack(bad).is_err());
    }
}

#[test]
fn contrast_uses_composited_srgb() {
    let white = Hsla::parse_hex("#ffffff").unwrap();
    let black = Hsla::parse_hex("#000000").unwrap();
    assert!((pair::contrast(white, black) - 21.).abs() < 0.0001);
    assert_eq!(pair::contrast(black.opacity(0.), white), 1.);
    assert!((pair::contrast(black.opacity(0.5), white) - 3.977).abs() < 0.01);
}

#[test]
fn exported_pair_loads_in_a_clean_directory_without_overwriting_an_existing_file() {
    let root = std::env::temp_dir().join(format!(
        "rista-pair-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("coast.json");
    let mut pair = graphite();
    pair::set(
        &mut pair.0[0],
        "rista.tag",
        Hsla::parse_hex("#229999").unwrap(),
    );
    pair::set(
        &mut pair.0[1],
        "syntax.string",
        Hsla::parse_hex("#dd7199").unwrap(),
    );
    let pack = pair.pack("Coast").unwrap();
    pair::write_new(&file, &pack).unwrap();
    assert!(pair::write_new(&file, &graphite().pack("Another").unwrap()).is_err());
    let data = std::fs::read_to_string(&file).unwrap();
    let (import, name) = graphite().with_import(&data).unwrap();
    let clean = root.join("themes");
    pair::install(&clean, &import.pack(&name).unwrap()).unwrap();
    let installed = std::fs::read_to_string(clean.join("palette-1.json")).unwrap();
    assert_eq!(data, installed);
    assert_eq!(theme::parse_custom(&installed).unwrap().themes.len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_page_swatch_controls_the_writing_surface_independently_of_the_sidebar() {
    let defaults = graphite();
    let mut draft = defaults.clone();
    for (i, variant) in draft.0.iter_mut().enumerate() {
        let page = ROLES
            .iter()
            .find(|(_, label, _)| *label == "Page")
            .unwrap()
            .0;
        let ink = Hsla::parse_hex("#253957").unwrap();
        pair::set(variant, page, ink);
        pair::set(
            variant,
            "sidebar.background",
            Hsla::parse_hex("#432121").unwrap(),
        );
        assert_eq!(variant["colors"]["group_box.background"], "#253957");
        assert_eq!(variant["highlight"]["editor.background"], "#253957");
        assert_eq!(pair::color(variant, page, &defaults.0[i]), ink);
        // Callouts follow the accent. A grey accent would hide them, so those
        // palettes fall back to blue.
        let callout =
            |variant: &serde_json::Value| pair::color(variant, "rista.callout", &defaults.0[i]);
        assert_eq!(
            callout(variant),
            pair::color(variant, "info.background", &defaults.0[i])
        );
        let grey = Hsla::parse_hex("#808080").unwrap();
        pair::set(variant, "info.background", grey);
        let blue = pair::color(variant, "base.blue", &defaults.0[i]);
        assert_eq!(callout(variant), blue);
    }
}
