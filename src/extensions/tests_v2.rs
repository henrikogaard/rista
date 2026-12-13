use super::*;
use serde_json::json;

const SAMPLE: &[u8] = include_bytes!("../../docs/fixtures/writing-kit.json");

#[test]
fn writing_kit_uses_only_declared_native_actions() {
    let plugin = parse(SAMPLE).unwrap();
    assert_eq!(plugin.id, "writing-kit");
    assert_eq!(plugin.commands.len(), 3);
    for command in &plugin.commands {
        let permission = command.action.capability();
        assert!(plugin.permissions.contains(&permission));
        assert_ne!(
            permission.description(Language::English),
            permission.description(Language::Norwegian)
        );
    }
    assert_eq!(plugin.views[0].settings, ["show-task"]);
}

#[test]
fn rejects_unsupported_versions_executables_and_ambiguous_or_unbound_actions() {
    let good: serde_json::Value = serde_json::from_slice(SAMPLE).unwrap();
    for (pointer, value) in [
        ("/api_version", json!(1)),
        ("/api_version", json!(3)),
        ("/version", json!("")),
        ("/id", json!("../outside")),
        ("/name/en", json!(" ")),
        ("/commands/0/action", json!({"program": "tool"})),
        (
            "/commands/0/action",
            json!({"panel":"revision", "insert":{"en":"a","nb":"b"}}),
        ),
        ("/commands/1/id", json!("prompt")),
        ("/commands/1/when", json!("missing")),
        ("/commands/2/action/panel", json!("missing")),
        ("/views/0/settings", json!(["missing"])),
        ("/permissions", json!(["message", "insert", "settings"])),
        (
            "/permissions",
            json!(["message", "insert", "settings", "panel", "insert"]),
        ),
        ("/permissions", json!(["process"])),
    ] {
        let mut edited = good.clone();
        *edited.pointer_mut(pointer).unwrap() = value;
        assert!(
            parse(&serde_json::to_vec(&edited).unwrap()).is_err(),
            "{pointer}"
        );
    }
    let mut extra = good;
    extra["agents"] = json!([]);
    assert!(parse(&serde_json::to_vec(&extra).unwrap()).is_err());
    assert!(parse(&vec![b' '; MAX_MANIFEST_BYTES as usize + 1]).is_err());
}

#[test]
fn grants_require_the_same_vault_source_and_manifest_even_without_a_version_bump() {
    let root = std::path::Path::new("/notes");
    let item = Installed {
        path: root.join(".rista/plugins/kit.json"),
        plugin: parse(SAMPLE).unwrap(),
    };
    let mut state = Access::default();
    let mut choices = state.choices(root, &item);
    let task = &item.plugin.commands[1];
    assert!(!choices.allows(&item.plugin, task));
    choices.permissions.insert(Capability::Message);
    assert!(choices.allows(&item.plugin, &item.plugin.commands[0]));
    assert!(!choices.allows(&item.plugin, task));
    choices
        .permissions
        .extend([Capability::Insert, Capability::Settings]);
    assert!(choices.allows(&item.plugin, task));
    choices.values.insert("show-task".to_owned(), false);
    assert!(!choices.allows(&item.plugin, task));
    state.set(root, &item, choices.clone());
    assert_eq!(state.choices(root, &item), choices);
    assert!(!state.choices(&root.join("other"), &item).enabled());
    let mut changed = item.clone();
    changed.path = root.join("other.json");
    assert!(!state.choices(root, &changed).enabled());
    changed = item.clone();
    changed.plugin.commands[1].action = Action::Insert(Localized {
        en: "different".into(),
        nb: "annet".into(),
    });
    assert!(state.changed(root, &changed));
    assert!(!state.choices(root, &changed).enabled());
    choices.permissions.clear();
    state.set(root, &item, choices);
    assert!(!state.choices(root, &item).enabled());
}

#[test]
fn documented_examples_use_separate_compatible_apis() {
    let example = |doc: &'static str| {
        doc.split_once("```json\n")
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0
            .as_bytes()
    };
    let minimal = parse(example(include_str!("../../docs/plugin-api.md"))).unwrap();
    assert_eq!(minimal.permissions, [Capability::Message]);
    assert!(minimal.settings.is_empty() && minimal.views.is_empty());
    let legacy = example(include_str!("../../docs/extensions.md"));
    assert!(parse(legacy).is_err());
    let super::super::Package::Legacy(tool) = super::super::parse_package(legacy).unwrap() else {
        panic!("legacy tool changed API")
    };
    assert_eq!(tool.commands[0].program, "/usr/bin/stat");
    assert_eq!(tool.agents.len(), 1);
}
