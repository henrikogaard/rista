use super::*;
use crate::settings::Appearance;

const EXAMPLE: &[u8] = include_bytes!("../../docs/fixtures/personal-profile.json");

fn snapshot(settings: &Settings, keys: &Bindings) -> Value {
    current(
        settings,
        Some(Path::new("/second")),
        keys,
        &Default::default(),
        &Default::default(),
    )
}

#[test]
fn phone_round_trip_preserves_scope_and_undo_across_restart() {
    let root = Some(Path::new("/second"));
    let mut settings = Settings::default();
    let mut keys = Bindings::new();
    let original = snapshot(&settings, &keys);
    let profile = decode(EXAMPLE).unwrap();
    let mut rows = review(&profile, &original, true, &[], Language::English, false);
    assert!(rows
        .iter()
        .any(|r| r.status == Status::Conflict && !r.selected));
    assert_eq!(snapshot(&settings, &keys), original);
    // The phone emits only supported controls, leaving line numbers local.
    for row in &mut rows {
        row.selected = row.name != "show_line_numbers" && row.enabled();
    }
    let mut phone = selection(&rows);
    phone["platform"] = json!("ios");
    let transfer = Receipt::new(&original, phone.clone(), root);
    transfer.patch(&mut settings, &mut keys, false).unwrap();
    let mut restarted: Settings =
        serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    assert_eq!(restarted.appearance, Appearance::Light);
    assert_eq!(restarted.editor_font_size, 18.);
    assert_eq!(
        restarted.show_line_numbers,
        Settings::default().show_line_numbers
    );
    let effective = restarted.clone().for_vault(root);
    assert_eq!(effective.appearance, Appearance::Dark);
    assert_eq!(effective.editor_font_size, 20.);
    assert_eq!(
        restarted
            .clone()
            .for_vault(Some(Path::new("/other")))
            .editor_font_size,
        18.
    );
    let after = snapshot(&restarted, &keys);
    assert!(review(&phone, &after, true, &[], Language::English, false)
        .iter()
        .all(|r| r.status == Status::Same));
    assert!(transfer.matches(&after, root));
    assert!(!transfer.matches(&after, None));
    restarted.terminal_shell = "preserved".into();
    transfer.patch(&mut restarted, &mut keys, true).unwrap();
    assert_eq!(snapshot(&restarted, &keys), original);
    assert!(restarted.vault_preferences.is_empty());
    assert_eq!(restarted.terminal_shell, "preserved");
}

#[test]
fn export_is_an_allowlist_even_for_nested_content() {
    let settings: Settings = serde_json::from_value(json!({
        "recent_vaults":["/private"], "open_tabs":["private.md"], "terminal_shell":"private-command",
        "last_vault":"/private", "editor_font_family":"/private/font", "starred":["private"],
        "templates_dir":"private", "vault_preferences":{"/second":{"attachments_dir":"private",
        "daily_format":"private","secret":"private","soft_wrap":false}},
        "typography":{"body_font":"C:\\private\\Font"}
    })).unwrap();
    let keys = Bindings::from([
        ("toggle_terminal".into(), Some("cmd-p".into())),
        ("open_tools".into(), None),
        ("quick_open".into(), Some("secondary-alt-9".into())),
    ]);
    let mut local = snapshot(&settings, &keys);
    local["themes"]["Coast"] = json!({"name":"Coast","mode":"dark","author":"private",
        "colors":{"foreground":"#123456","private":"#abcdef"},"highlight":{"syntax":{"comment":{"color":"#223344","url":"private"}}}});
    let mut rows = review(&local, &local, true, &[], Language::English, true);
    for row in &mut rows {
        row.selected = row.enabled();
    }
    let profile = selection(&rows);
    assert_eq!(profile["vault"], json!({"soft_wrap":false}));
    assert_eq!(
        profile["shortcuts"],
        json!({"quick_open":"secondary-alt-9"})
    );
    assert_eq!(
        profile["themes"]["Coast"]["colors"]["foreground"],
        "#123456"
    );
    assert!(!profile.to_string().contains("private"));
    assert!(!profile.to_string().contains("/second"));
}

#[test]
fn unsupported_values_keep_local_choices_and_warn() {
    let profile = json!({"format":"rista-preferences","version":1,"platform":"android",
        "app":{"editor_font_family":"Unknown Family","editor_font_size":300,"soft_wrap":"true","new_control":true,"terminal_shell":"sh"},
        "vault":{"appearance":"light"},
        "shortcuts":{"open_project_search":"win-alt-g","toggle_terminal":"ctrl-9"},
        "snippets":{"../escape":{},"wide":{},"unsafe":{"script":true}}});
    let rows = review(
        &profile,
        &snapshot(&Settings::default(), &Bindings::new()),
        false,
        &[],
        Language::English,
        false,
    );
    assert!(rows.iter().all(|r| !r.enabled()));
    assert!(rows.iter().any(|r| r.note.contains("font")));
    assert!(rows.iter().any(|r| r.note.contains("platform")));
    assert!(decode(br#"{"format":"rista-preferences","version":2}"#).is_err());
    assert!(decode(b"{}").is_err());
    assert!(decode(&vec![b' '; MAX_BYTES + 1]).is_err());
}

#[test]
fn customized_desktop_round_trip_restores_files_and_explicit_unbinds() {
    let dir = std::env::temp_dir().join(format!(
        "rista-personal-profile-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    std::fs::create_dir(&dir).unwrap();
    let root = Some(Path::new("/second"));
    let mut keys = Bindings::from([
        ("quick_open".into(), None),
        ("open_settings".into(), Some("secondary-9".into())),
    ]);
    let mut settings = Settings::default();
    let original = snapshot(&settings, &keys);
    let mut source = envelope();
    source["app"] =
        json!({"dark_theme":"Coast Night","enabled_style_snippets":["ferry"],"soft_wrap":false});
    source["vault"] = json!({"editor_font_size":21,"focus_mode":true});
    source["themes"]["Coast Night"] =
        json!({"name":"Coast Night","mode":"dark","colors":{"foreground":"#ebefe6"}});
    source["snippets"]["ferry"] = json!({"typography":{"body_size":19}});
    source["shortcuts"] = json!({"quick_open":"secondary-alt-9"});
    source["vault_shortcuts"] = json!({"open_daily_note":null});
    let mut rows = review(&source, &original, true, &[], Language::English, false);
    for row in &mut rows {
        assert!(row.enabled(), "{}", row.name);
        row.selected = true;
    }
    let profile = selection(&rows);
    let path = dir.join("transfer.json");
    files::export(&path, &profile).unwrap();
    assert!(files::export(&path, &original).is_err());
    let loaded = files::import(&path).unwrap();
    assert_eq!(loaded, profile);
    assert_eq!(missing_asset(&loaded, &original), None);
    let transfer = Receipt::new(&original, loaded, root);
    transfer.patch(&mut settings, &mut keys, false).unwrap();
    assert!(
        files::commit(&dir, &transfer, false, &keys, || anyhow::bail!(
            "save failed"
        ))
        .is_err()
    );
    assert!(!dir.join("snippets/ferry.json").exists());
    assert!(!dir.join("keymap.json").exists());
    assert!(files::restore(&dir).is_err());
    files::commit(&dir, &transfer, false, &keys, || Ok(())).unwrap();
    let disk: Value =
        serde_json::from_slice(&std::fs::read(dir.join("keymap.json")).unwrap()).unwrap();
    assert_eq!(disk["bindings"]["quick_open"], "secondary-alt-9");
    assert_eq!(disk["bindings"]["open_settings"], "secondary-9");
    let themes = theme::load_catalog(&dir.join("themes"));
    let snippets = style_snippets::scan(&dir.join("snippets"));
    let mut restarted: Settings =
        serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    let effective = restarted.clone().for_vault(root);
    assert!(effective.focus_mode);
    assert!(!effective.soft_wrap);
    assert_eq!(effective.dark_theme, "Coast Night");
    assert_eq!(effective.editor_font_size, 21.);
    assert_eq!(effective.enabled_style_snippets, ["ferry"]);
    let after = current(&restarted, root, &keys, &themes.sources, &snippets);
    let receipt = files::restore(&dir).unwrap();
    assert!(receipt.matches(&after, root));
    assert!(
        review(&profile, &after, true, &[], Language::English, false)
            .iter()
            .all(|r| r.status == Status::Same)
    );
    let mut newer = after.clone();
    newer["vault"]["editor_font_size"] = json!(22);
    assert!(!receipt.matches(&newer, root));
    receipt.patch(&mut restarted, &mut keys, true).unwrap();
    let snippet = dir.join("snippets/ferry.json");
    let bytes = std::fs::read(&snippet).unwrap();
    std::fs::write(&snippet, b"{}").unwrap();
    assert!(files::commit(&dir, &receipt, true, &keys, || Ok(())).is_err());
    assert_eq!(std::fs::read(&snippet).unwrap(), b"{}");
    assert!(theme::load_catalog(&dir.join("themes"))
        .sources
        .contains_key("Coast Night"));
    std::fs::write(&snippet, bytes).unwrap();
    files::commit(&dir, &receipt, true, &keys, || Ok(())).unwrap();
    assert_eq!(snapshot(&restarted, &keys), original);
    assert!(!snippet.exists());
    assert!(!theme::load_catalog(&dir.join("themes"))
        .sources
        .contains_key("Coast Night"));
    assert!(files::restore(&dir).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_name_different_content_never_replaces_local_styles() {
    let mut local = envelope();
    local["themes"]["Sea"] = json!({"name":"Sea","mode":"light","colors":{"foreground":"#333333"}});
    local["snippets"]["ink"] = json!({"readable_width":680});
    let mut other = local.clone();
    other["themes"]["Sea"]["colors"]["foreground"] = json!("#111111");
    other["snippets"]["ink"]["readable_width"] = json!(700);
    assert!(
        review(&other, &local, true, &[], Language::Norwegian, false)
            .iter()
            .all(|r| r.status == Status::Skip && !r.selected && r.note.contains("konflikt"))
    );
    let mut selected = envelope();
    selected["app"]["light_theme"] = json!("Sea");
    assert_eq!(missing_asset(&selected, &envelope()), Some("Sea"));
    assert_eq!(missing_asset(&selected, &local), None);
    selected["vault"]["enabled_style_snippets"] = json!(["new"]);
    assert_eq!(missing_asset(&selected, &local), Some("new"));
}

#[test]
fn sparse_and_numeric_input_stays_idempotent_after_serialization() {
    let root = Some(Path::new("/second"));
    let mut settings = Settings::default();
    let mut keys = Bindings::new();
    let local = snapshot(&settings, &keys);
    let profile = json!({"format":"rista-preferences","version":1,"platform":"ios",
        "app":{"typography":{"body_size":20,"line_height":1.5},"column_width":680},
        "vault":{"typography":{"align_left":true}}});
    let mut rows = review(&profile, &local, true, &[], Language::English, false);
    for row in &mut rows {
        assert!(row.enabled());
        row.selected = true;
    }
    let receipt = Receipt::new(&local, selection(&rows), root);
    receipt.patch(&mut settings, &mut keys, false).unwrap();
    let restarted: Settings =
        serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    assert_eq!(
        restarted.clone().for_vault(root).typography.body_size,
        Some(20.)
    );
    let now = snapshot(&restarted, &keys);
    assert_eq!(now["vault"]["typography"], json!({"align_left":true}));
    assert!(receipt.matches(&now, root));
    assert!(review(&profile, &now, true, &[], Language::English, false)
        .iter()
        .all(|r| r.status == Status::Same));
}

#[test]
fn unrecognized_forms_cannot_hide_paths_or_override_the_destination() {
    let mut input = envelope();
    input["vault"]["typography"] = json!(["/private/font"]);
    input["snippets"]["safe"] = json!({"typography":["/private/font"]});
    input["shortcuts"]["quick_open"] = json!("secondary--/private/note--");
    input["vault"]["language"] = json!("norwegian");
    input["vault"]["root"] = json!("/private/vault");
    input["app"]["permissions"] = json!({"tools":"allow"});
    let rows = review(&input, &envelope(), true, &[], Language::English, false);
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| !r.enabled()));
    assert_eq!(selection(&rows), envelope());
}

#[test]
fn export_names_the_resolved_source_font_without_repeating_the_requested_family() {
    let mut local = envelope();
    local["app"] = json!({"editor_font_family": "SF Mono"});
    let fonts = ["Menlo".to_owned(), "Courier".to_owned()];
    for expected in ["Menlo", "Courier"] {
        let rows = review(&local, &local, true, &fonts, Language::English, true);
        let row = rows
            .iter()
            .find(|row| row.name == "editor_font_family")
            .unwrap();
        assert_eq!(row.value, "SF Mono");
        assert_eq!(row.note, format!("Unavailable here. Using {expected}"));
        local["app"]["typography"] = json!({"editor_fallback": "Courier"});
    }
}
