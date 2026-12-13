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
