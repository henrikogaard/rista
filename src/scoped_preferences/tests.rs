use super::*;
use crate::settings::{Appearance, LinkFormat};
fn merge(
    baseline: &Settings,
    updated: &Settings,
    app: &Settings,
    root: Option<&Path>,
) -> (Settings, bool) {
    crate::windows::merge_preferences(baseline, updated, app, root.map(Change::Edit))
}

#[test]
fn editing_a_vault_never_writes_effective_preferences_to_app_defaults() {
    let app = Settings::default();
    let mut edited = app.clone();
    edited.appearance = Appearance::Light;
    edited.templates_dir = "Work".into();
    edited.attachments_dir = "./files".into();
    edited.focus_mode = true;
    let (saved, changed) = merge(&app, &edited, &app, Some(Path::new("/work")));
    assert!(changed);
    assert_eq!(saved.appearance, app.appearance);
    assert_eq!(saved.templates_dir, app.templates_dir);
    assert_eq!(saved.attachments_dir, app.attachments_dir);
    assert!(!saved.focus_mode);
}

#[test]
fn old_settings_survive_conflicting_windows_restart_and_reset() {
    let app: Settings = serde_json::from_str(
        r#"{"editor_font_size":15,"daily_dir":"Journal","dark_theme":"Fjord Night","terminal_shell":"/private/shell","last_vault":"/other"}"#,
    ).unwrap();
    let work = Path::new("/work");
    let home = Path::new("/home");
    let mut first = app.clone();
    first.daily_dir = "Work log".into();
    first.editor_font_size = 18.;
    first.dark_theme = "Slate Night".into();
    first.enabled_style_snippets = vec!["paper".into()];
    let mut second = app.clone();
    second.daily_dir = "Diary".into();
    second.appearance = Appearance::Light;
    let (latest, _) = merge(&app, &first, &app, Some(work));
    let (latest, _) = merge(&app, &second, &latest, Some(home));
    let raw = serde_json::to_string(&latest).unwrap();
    let mut restored: Settings = serde_json::from_str(&raw).unwrap();
    let prefs = serde_json::to_value(&restored.vault_preferences).unwrap();
    assert_eq!(
        prefs["/home"],
        serde_json::json!({"daily_dir":"Diary","appearance":"light"})
    );
    assert!(!prefs.to_string().contains("/private"));
    assert_eq!(restored.daily_dir, "Journal");
    assert_eq!(restored.editor_font_size, 15.);
    let mut local = restored.clone().for_vault(Some(work));
    assert_eq!(local.daily_dir, "Work log");
    assert_eq!(local.dark_theme, "Slate Night");
    assert_eq!(local.enabled_style_snippets, ["paper"]);
    assert!(local.vault_preferences.is_empty());
    assert_eq!(local.last_vault.as_deref(), Some(Path::new("/other")));
    let baseline = local.clone();
    local.sidebar_width = Some(345.);
    local.language = Language::Norwegian;
    let (saved, _) = merge(&baseline, &local, &restored, Some(work));
    assert_eq!(saved.vault_preferences, restored.vault_preferences);
    assert_eq!(saved.language, Language::Norwegian);
    assert_eq!(saved.sidebar_width, app.sidebar_width);
    let home_view = restored.clone().for_vault(Some(home));
    assert_eq!(home_view.appearance, Appearance::Light);
    assert_eq!(home_view.daily_dir, "Diary");
    assert_eq!(home_view.editor_font_size, 15.);
    reset(&mut restored, Some(work), "editor_font_size");
    assert_eq!(restored.clone().for_vault(Some(work)).editor_font_size, 15.);
    reset(&mut restored, None, "editor_font_size");
    assert_eq!(restored.clone().for_vault(Some(work)).editor_font_size, 16.);
    assert_eq!(restored.clone().for_vault(Some(home)).daily_dir, "Diary");
    assert_eq!(restored.for_vault(None).dark_theme, "Fjord Night");
}

#[test]
fn a_stale_window_only_publishes_its_own_edits() {
    let app = Settings::default();
    let root = Some(Path::new("/work"));
    let mut first = app.clone();
    first.soft_wrap = false;
    let (newer, _) = merge(&app, &first, &app, root);
    let mut second = app.clone();
    second.templates_dir = "Specs".into();
    let (latest, _) = merge(&app, &second, &newer, root);
    let effective = latest.clone().for_vault(root);
    assert!(!effective.soft_wrap);
    assert_eq!(effective.templates_dir, "Specs");
    let mut edited_app = app.clone();
    edited_app.editor_font_size = 19.;
    let (latest, _) = merge(&app, &edited_app, &latest, None);
    assert_eq!(latest.clone().for_vault(root).editor_font_size, 19.);
    assert_eq!(latest.for_vault(root).templates_dir, "Specs");
}

#[test]
fn only_explicitly_allowed_fields_can_override_defaults() {
    let app: Settings = serde_json::from_str(
        r#"{"vault_preferences":{"/work":{
        "appearance":"light","terminal_shell":"/tmp/unsafe","language":"norwegian",
        "window_sessions":[{"id":7}],"open_tabs":["secret.md"],"last_vault":"/elsewhere",
        "bindings":{"save":null}
    }}}"#,
    )
    .unwrap();
    let root = Path::new("/work");
    assert_eq!(app.vault_preferences[root].bindings["save"], None);
    let local = app.for_vault(Some(root));
    assert_eq!(local.appearance, Appearance::Light);
    assert_eq!(local.language, Language::English);
    assert!(local.terminal_shell.is_empty() && local.open_tabs.is_empty());
    assert!(local.window_sessions.is_empty() && local.last_vault.is_none());
}

fn patch(text: &str, names: &[&str]) -> String {
    let expected: Vec<_> = names.iter().map(|s| s.to_string()).collect();
    let (range, replacement) = classes::edit(text, &expected).unwrap();
    let mut result = text.to_string();
    result.replace_range(range, &replacement);
    assert_eq!(crate::properties::frontmatter_cssclasses(&result), expected);
    result
}

#[test]
fn class_edits_preserve_unrelated_yaml_comments_and_crlf() {
    let raw = "---\r\n# header\r\ntitle: 'Å'   # keep\r\ncssclass: [wide, alien]  # local\r\ninfo: |\r\n  body\r\n...\r\n\r\n# Content\r\n";
    assert_eq!(
        patch(raw, &["alien", "paper"]),
        raw.replace("[wide, alien]", r#"["alien","paper"]"#)
    );
    let raw = "---\ncssclasses: 'odd#name wide' # test\n---\nbody";
    assert_eq!(
        patch(raw, &["odd#name"]),
        raw.replace("'odd#name wide'", r#"["odd#name"]"#)
    );
    let raw = "---\r\ncssclasses: # keep\r\n  - 'alien'  # first\r\n  - wide # old\r\n  # extra\r\nother: [a,b]\r\n---\r\nbody";
    assert_eq!(
        patch(raw, &["alien", "narrow"]),
        raw.replace("- wide #", "#")
            .replace("other:", "  - \"narrow\"\r\nother:")
    );
    assert_eq!(
        patch("---\ncssclasses:\n- wide\n---\n", &[]),
        "---\ncssclasses:\n---\n"
    );
}

#[test]
fn note_style_choices_are_exclusive_and_preserve_unknown_classes() {
    let mut names = vec!["legacy".to_string(), "readable".to_string()];
    classes::toggle(&mut names, "wide");
    classes::toggle(&mut names, "paper");
    assert_eq!(names, ["legacy", "wide", "paper"]);
    classes::toggle(&mut names, "paper");
    assert_eq!(names, ["legacy", "wide"]);
    assert_eq!(
        patch("Line\r\n", &["wide"]),
        "---\r\ncssclasses: [\"wide\"]\r\n---\r\n\r\nLine\r\n"
    );
    assert_eq!(
        patch("---\n# keep\n---\nText", &["wide"]),
        "---\ncssclasses: [\"wide\"]\n# keep\n---\nText"
    );
}

#[test]
fn staged_choices_carry_over_to_classes_written_since() {
    let list = |classes: &[&str]| classes.iter().map(|c| c.to_string()).collect::<Vec<_>>();
    let rebase = |from: &[&str], chosen: &[&str], written: &[&str]| {
        classes::rebase(&list(from), &list(chosen), &list(written))
    };
    assert_eq!(rebase(&["wide"], &[], &["wide", "ink"]), ["ink"]);
    assert_eq!(rebase(&[], &["paper"], &["ink"]), ["ink", "paper"]);
    assert_eq!(rebase(&["wide"], &["narrow"], &["readable"]), ["narrow"]);
    assert_eq!(rebase(&["wide"], &["wide", "ink"], &["ink"]), ["ink"]);
}

#[test]
fn malformed_ambiguous_or_structured_metadata_is_never_replaced() {
    for text in [
        "---\ninvalid: [\n---\n",
        "---\ncssclasses: [first]\ncssclass: other\n---\n",
        "---\ncssclasses: [first]\n",
        "---\ncssclasses: {nested: x}\n---\n",
        "---\ncssclasses: &values [first]\nother: *values\n---\n",
        "---\ncssclasses: [wide,\n  paper]\n---\n",
        "---\ncssclasses:\n  - name: example\n---\n",
    ] {
        assert!(classes::edit(text, &["narrow".into()]).is_none(), "{text}");
    }
}

#[test]
fn import_stays_in_its_canonical_vault_and_cli_uses_the_same_destination() {
    use crate::{cli, vault_settings_import};
    use std::fs;
    let path = std::env::temp_dir().join(format!("rista-preferences-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let root = path.canonicalize().unwrap();
    fs::create_dir(root.join(".obsidian")).unwrap();
    fs::create_dir(root.join("Weekly")).unwrap();
    fs::write(root.join("Weekly/daily.md"), "{{title}} — {{date}}").unwrap();
    let source = root.join(".obsidian/daily-notes.json");
    let raw = br#"{"folder":"Desk","format":"YYYY-MM-DD"}"#;
    fs::write(&source, raw).unwrap();
    fs::write(
        root.join(".obsidian/templates.json"),
        br#"{"folder":"Weekly"}"#,
    )
    .unwrap();
    fs::write(root.join(".obsidian/app.json"), br#"{"newLinkFormat":"relative","attachmentFolderPath":"./media","userIgnoreFilters":["Archive"]}"#).unwrap();
    let app = Settings {
        daily_dir: "Diary".into(),
        ..Default::default()
    };
    let mut baseline = app.clone();
    baseline.daily_dir = "Earlier".into();
    let (saved, _) = merge(&app, &baseline, &app, Some(&root));
    let plan = vault_settings_import::plan_import(&root, &baseline).unwrap();
    assert_eq!(saved.clone().for_vault(Some(&root)).daily_dir, "Earlier");
    assert!(plan.apply_settings(&mut app.clone()).is_err());
    let mut edited = baseline.clone();
    plan.apply_settings(&mut edited).unwrap();
    let (saved, _) =
        crate::windows::merge_preferences(&baseline, &edited, &saved, Some(Change::Import(&root)));
    assert_eq!(saved.daily_dir, "Diary");
    assert_eq!(
        saved
            .clone()
            .for_vault(Some(Path::new("/elsewhere")))
            .link_format,
        LinkFormat::Shortest
    );
    let local = saved.clone().for_vault(Some(&root));
    assert_eq!(local.link_format, LinkFormat::Relative);
    assert_eq!(local.user_ignore_filters, ["Archive"]);
    assert_eq!(local.attachments_dir, "./media");
    let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 4)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    let command = cli::Command::Daily {
        vault: path.join("."),
    };
    let (_, destination) = cli::write_destination(&command, &saved, now).unwrap();
    assert_eq!(destination, root.join("Desk/2026-03-04.md"));
    let written = cli::execute_write(&command, &saved, now, &mut std::io::empty()).unwrap();
    assert_eq!(written, destination);
    assert_eq!(
        fs::read_to_string(written).unwrap(),
        "2026-03-04 — 2026-03-04"
    );
    assert_eq!(fs::read(source).unwrap(), raw);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn optional_display_fields_follow_the_current_schema_and_preserve_null_resets() {
    let baseline = serde_json::json!({"density":"compact","column_width":680,"focus_dimming":0.5,
        "typography":{"size":14,"family":"System"},"terminal_shell":"/private/shell"});
    let mut next = serde_json::json!({"density":"comfortable","column_width":null,"focus_dimming":0.6,
        "typography":{"size":18,"family":"System"},"terminal_shell":"/private/new"});
    let mut app = serde_json::json!({"vault_preferences":{}});
    assert!(capture(
        Change::Edit(Path::new("/work")),
        &baseline,
        &mut next,
        &mut app
    ));
    let values = &app["vault_preferences"]["/work"];
    assert_eq!(
        *values,
        serde_json::json!({"density":"comfortable","column_width":null,"focus_dimming":0.6,
        "typography":{"size":18}})
    );
    assert_eq!(next["terminal_shell"], "/private/new");
    let mut current = baseline;
    current["typography"]["family"] = "New default".into();
    let overrides: Overrides = serde_json::from_value(values.clone()).unwrap();
    overrides.project(&mut current);
    assert_eq!(
        current["typography"],
        serde_json::json!({"size":18,"family":"New default"})
    );
    assert_eq!(current["density"], "comfortable");
    assert!(current["column_width"].is_null());
    let mut old = serde_json::json!({"terminal_shell":"old"});
    overrides.project(&mut old);
    assert_eq!(old, serde_json::json!({"terminal_shell":"old"}));
}

#[test]
fn folder_template_edits_leave_unrelated_rules_inherited() {
    let root = Some(Path::new("/work"));
    let mut app = Settings::default();
    app.folder_templates.insert("Work".into(), "A.md".into());
    app.folder_templates.insert("Other".into(), "B.md".into());
    let mut updated = app.clone();
    updated.folder_templates.remove("Work");
    updated.folder_templates.insert("New".into(), "C.md".into());
    let (mut saved, _) = merge(&app, &updated, &app, root);
    saved.folder_templates.insert("Other".into(), "D.md".into());
    let projected = saved.for_vault(root);
    assert_eq!(
        projected.folder_templates,
        BTreeMap::from([
            ("Other".into(), "D.md".into()),
            ("New".into(), "C.md".into())
        ])
    );
}

#[test]
fn cancelling_a_preview_restores_inheritance_without_pinning_the_current_default() {
    let app = Settings::default();
    let root = Some(Path::new("/work"));
    let mut preview = app.clone();
    preview.appearance = Appearance::Light;
    let (saved, _) = merge(&app, &preview, &app, root);
    assert_eq!(saved.clone().for_vault(root).appearance, Appearance::Light);
    let (mut saved, changed) = merge(&preview, &app, &saved, root);
    assert!(changed);
    assert!(saved.vault_preferences.is_empty());
    saved.appearance = Appearance::System;
    assert_eq!(saved.for_vault(root).appearance, Appearance::System);
}

#[test]
fn explicit_import_matching_an_app_value_is_distinct_from_reset() {
    let root = Path::new("/work");
    let app = Settings::default();
    let mut local = app.clone();
    local.daily_dir = "Previous".into();
    let (saved, _) = merge(&app, &local, &app, Some(root));
    let (mut saved, _) =
        crate::windows::merge_preferences(&local, &app, &saved, Some(Change::Import(root)));
    let rows = saved.vault_preferences[root].rows(&app, Language::English);
    assert_eq!(
        rows.iter()
            .filter(|row| row.overridden)
            .map(|row| row.key)
            .collect::<Vec<_>>(),
        ["daily_dir"]
    );
    saved.daily_dir = "New default".into();
    assert_eq!(saved.clone().for_vault(Some(root)).daily_dir, app.daily_dir);
    reset(&mut saved, Some(root), "daily_dir");
    assert_eq!(saved.for_vault(Some(root)).daily_dir, "New default");
}

#[test]
fn preview_roundtrip_unpins_optional_fields_but_keeps_unrelated_overrides() {
    let root = Path::new("/work");
    let mut app = serde_json::json!({"density":"compact","column_width":null,"focus_dimming":0.5,
        "typography":{"size":14,"family":"System"},
        "vault_preferences":{"/work":{"typography":{"family":"Paper"},"bindings":{"save":null}}}});
    let inherited = serde_json::json!({"density":"compact","column_width":null,"focus_dimming":0.5,
        "typography":{"size":14,"family":"Paper"}});
    let preview = serde_json::json!({"density":"normal","column_width":540,"focus_dimming":0.8,
        "typography":{"size":16,"family":"Paper"}});
    let original = app.clone();
    assert!(capture(
        Change::Edit(root),
        &inherited,
        &mut preview.clone(),
        &mut app
    ));
    assert_ne!(app, original);
    assert!(capture(
        Change::Edit(root),
        &preview,
        &mut inherited.clone(),
        &mut app
    ));
    assert_eq!(app, original);
}
