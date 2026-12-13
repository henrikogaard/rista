use super::*;
use crate::workspace_presets::{apply_preset_panels, Catalog};
use serde_json::json;

const SAMPLE: &str = include_str!("../../../docs/fixtures/workspace-setup/research.json");

#[test]
fn exact_export_from_private_vault_has_only_public_layout_data() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/fixtures/workspace-setup/Private Archive");
    let registry = crate::extensions::Registry::load(&fixture.join("empty"), Some(&fixture));
    let action = &registry.plugins[0].commands[0];
    let note = fixture.join("Confidential draft.md");
    let text = std::fs::read_to_string(&note).unwrap();
    let mut settings = Settings {
        last_vault: Some(fixture.clone()),
        recent_vaults: vec![fixture.clone()],
        active_tab: Some(note.display().to_string()),
        open_tabs: vec![note.display().to_string()],
        terminal_shell: action.program.clone(),
        editor_font_family: "Private Font".into(),
        dark_theme: "Private Theme".into(),
        ..Settings::default()
    };
    settings.panel_layout.select(Panel::Agent);
    settings
        .dock_heights
        .insert("PRIVATE-MACHINE-413".into(), 401.);
    settings.dock_heights.insert("outline".into(), 142.);
    settings
        .expanded_folders
        .insert("PRIVATE-HISTORY-413".into(), vec![text]);
    settings
        .enabled_style_snippets
        .push("PRIVATE-GRANT-413".into());
    let draft = Preset::capture(Kind::Developer, &settings);
    let setup = Setup::export("Public", &draft, None).unwrap();
    let bytes = setup.json();
    for private in [
        "Private",
        "PRIVATE-",
        "Confidential",
        &action.program,
        &action.args[0],
        "agent",
        "terminal",
        "tools",
        "themes",
        "workspace_layouts",
        "credentials",
    ] {
        assert!(!bytes.contains(private), "leaked {private}");
    }
    let scratch = std::env::temp_dir().join(format!(
        "rista-setup-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    write_new(&scratch, &bytes).unwrap();
    assert!(write_new(&scratch, "replacement").is_err());
    assert_eq!(std::fs::read(&scratch).unwrap(), bytes.as_bytes());
    let imported = read(&scratch).unwrap();
    std::fs::remove_file(scratch).unwrap();
    let (copy, _) = imported.for_screen(1400., 900., Language::English);
    assert_eq!(copy.panels.dock_heights["outline"], 142.);
    assert!(!copy.panels.layout.shown(Panel::Agent));
    assert!(!copy.toolbar.show_developer_tools);
    assert!(!copy.toolbar.pinned(Tool::Terminal));
    assert!(!copy.toolbar.pinned(Tool::Agent));
    assert!(!copy.toolbar.pinned(Tool::Tools));
}

#[test]
fn layouts_round_trip_including_hidden_tabs_order_and_presentation() {
    for kind in Kind::ALL {
        let mut draft = Preset::original(kind);
        draft.panels.layout.tab(Panel::Graph, Panel::Outline);
        draft.panels.layout.hide(Panel::Graph);
        draft.panels.layout.set_visible(Section::Pinned, false);
        draft.panels.panes.backlinks = false;
        draft.toolbar.move_by(Bar::Document, Tool::Width, -1);
        draft.toolbar.set_zen(Tool::Words, true);
        let setup = Setup::export("Øya", &draft, None).unwrap();
        let json = setup.json();
        let loaded = Setup::parse(json.as_bytes()).unwrap();
        let (copy, warnings) = loaded.for_screen(1400., 1040., Language::English);
        assert!(warnings.is_empty());
        assert_eq!(copy.mode, draft.mode);
        assert_eq!(copy.panels.panes, draft.panels.panes);
        assert_eq!(
            copy.panels.layout.displayed(true, false),
            draft.panels.layout.displayed(true, false)
        );
        assert_eq!(Setup::export("Øya", &copy, None).unwrap().json(), json);
    }
}

#[test]
fn preview_adapts_missing_tabs_widths_and_heights_before_apply() {
    let setup = Setup::parse(SAMPLE.as_bytes()).unwrap();
    let (copy, warnings) = setup.for_screen(800., 600., Language::Norwegian);
    assert!(warnings.iter().any(|w| w.contains("missing.references")));
    assert!(warnings.iter().any(|w| w.contains("vindu")));
    let panels = copy.panels;
    assert_eq!(
        panels.layout.displayed(true, false)[0].active,
        Panel::Outline
    );
    assert!(!panels.layout.shown(Panel::Tasks));
    assert_eq!(
        panels.sidebar_width.unwrap() + panels.dock_width.unwrap(),
        500.
    );
    assert!(panels.dock_heights["outline"] < 600.);
    assert!(!panels.layout.visible(Section::Calendar));
    let (small, _) = setup.for_screen(440., 590., Language::English);
    assert!(small.panels.sidebar_collapsed && !small.panels.inspector_open);
    assert!(small.panels.layout.displayed(false, false).is_empty());
    let (wide, _) = setup.for_screen(1400., 1050., Language::English);
    assert_eq!(wide.panels.sidebar_width, Some(400.));
    assert_eq!(wide.panels.dock_width, Some(480.));
    assert_eq!(wide.panels.dock_heights["outline"], 800.);
    assert_eq!(wide.toolbar.zen_figures(), &[Tool::Words]);
}

#[test]
fn preview_cancel_repeat_copy_and_undo_survive_restart() {
    let mut settings = Settings::default();
    settings
        .workspace_layouts
        .insert("Research".into(), Default::default());
    settings
        .open_tabs
        .push("/Private Archive/Confidential draft.md".into());
    let mut catalog = Catalog::default();
    let before = serde_json::to_value(&settings).unwrap();
    let setup = Setup::parse(SAMPLE.as_bytes()).unwrap();
    let (copy, _) = setup.for_screen(1024., 768., Language::English);
    let name = setup.copy_name(&catalog, &settings);
    assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    assert_eq!(catalog, Catalog::default());
    let previous = Preset::capture(Kind::Journal, &settings);
    assert_ne!(name, "Research");
    catalog.apply(name.clone(), copy.clone(), previous.clone());
    apply_preset_panels(copy.panels.clone(), &mut settings);
    assert_eq!(
        settings.open_tabs[0],
        "/Private Archive/Confidential draft.md"
    );
    let first: Catalog = serde_json::from_str(&serde_json::to_string(&catalog).unwrap()).unwrap();
    let second = setup.copy_name(&first, &settings);
    assert_ne!(second, name);
    catalog.apply(second.clone(), copy.clone(), copy.clone());
    assert_eq!(catalog.restore(), Some(copy.clone()));
    assert_eq!(catalog.get(&name), Some(copy));
    assert_eq!(catalog.get(&second), None);
    let mut restarted = first;
    assert_eq!(restarted.restore(), Some(previous));
    assert!(restarted.saved.is_empty());
}

#[test]
fn incompatible_fields_commands_and_malformed_shapes_are_rejected() {
    let sample: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
    for (key, value) in [
        ("format", json!("rista-workspace-2")),
        ("density", json!("future")),
        ("name", json!("/Private/note.md")),
        ("name", json!("C:\\private")),
        ("name", json!("hidden\u{202e}value")),
        ("themes", json!({"dark":"file:///private", "light":"Day"})),
        ("toolbar", json!(["terminal"])),
        ("toolbar", json!(["agent"])),
        ("toolbar", json!(["tools"])),
        ("toolbar", json!(["unknown_command"])),
        ("zen_figures", json!(["layouts"])),
        ("show_developer_tools", json!(true)),
        ("credentials", json!({})),
        ("commands", json!([])),
        ("permissions", json!(["all"])),
        ("plugins", json!([])),
        ("open_tabs", json!(["private"])),
        ("sections", json!([])),
        ("expanded", json!({"program":"custom-action"})),
    ] {
        let mut bad = sample.clone();
        bad[key] = value;
        assert!(Setup::parse(bad.to_string().as_bytes()).is_none(), "{key}");
    }
    let mut nested = sample.clone();
    nested["groups"][0]["tabs"][0]["command"] = json!("open");
    assert!(Setup::parse(nested.to_string().as_bytes()).is_none());
    assert!(Setup::parse(&vec![b' '; MAX_BYTES + 1]).is_none());
    assert!(Setup::parse(br#"{"format":"rista-workspace-1","format":"again"}"#).is_none());
    assert!(Setup::export("private/note.md", &Preset::original(Kind::Journal), None).is_none());
}

#[test]
fn theme_references_require_both_modes_and_fonts_and_undo_only_when_applied() {
    let mut settings = Settings::default();
    let original = Themes::current(&settings);
    let theme = Themes {
        dark: "Ink Night".into(),
        light: "Ink Day".into(),
    };
    let mut catalog = Catalog::default();
    let package = Setup::export(
        "Journal 2",
        &Preset::original(Kind::Journal),
        Some(theme.clone()),
    )
    .unwrap();
    let parsed = Setup::parse(package.json().as_bytes()).unwrap();
    let (mut draft, _) = parsed.for_screen(1200., 900., Language::English);
    assert_eq!(draft.before_apply(&settings).themes, None);
    let refs = parsed.themes.unwrap();
    assert_eq!(refs.missing(&[], &[], Language::English).len(), 2);
    let installed = vec![
        Rc::new(ThemeConfig {
            name: "Ink Night".into(),
            mode: ThemeMode::Dark,
            font_family: Some("Rare Sans".into()),
            ..Default::default()
        }),
        Rc::new(ThemeConfig {
            name: "Ink Day".into(),
            mode: ThemeMode::Light,
            ..Default::default()
        }),
    ];
    let missing = refs.missing(&installed, &[], Language::Norwegian);
    assert_eq!(missing, ["Mangler skrift · Rare Sans"]);
    assert!(refs
        .missing(&installed, &["Rare Sans".into()], Language::English)
        .is_empty());
    let reversed = Themes {
        dark: refs.light.clone(),
        light: refs.dark.clone(),
    };
    assert_eq!(
        reversed.missing(&installed, &[], Language::English).len(),
        2
    );
    draft.themes = Some(refs.clone());
    catalog.apply(parsed.name, draft.clone(), draft.before_apply(&settings));
    refs.apply(&mut settings);
    assert_eq!(Themes::current(&settings), theme);
    let mut catalog: Catalog =
        serde_json::from_str(&serde_json::to_string(&catalog).unwrap()).unwrap();
    assert_eq!(catalog.get("Journal 2").unwrap().themes, Some(theme));
    catalog
        .restore()
        .unwrap()
        .themes
        .unwrap()
        .apply(&mut settings);
    assert_eq!(Themes::current(&settings), original);
}
