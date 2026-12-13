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
