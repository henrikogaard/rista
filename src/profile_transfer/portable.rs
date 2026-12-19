use super::*;
use gpui_kit::{component::theme::ThemeConfigColors, Keystroke};

fn label(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name == name.trim()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()+".contains(c))
        && !name.contains("..")
}

fn snippet_name(name: &str) -> bool {
    label(name)
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !matches!(name, "wide" | "narrow" | "readable")
}

fn safe_families(value: &Value) -> bool {
    value.as_object().into_iter().flatten().all(|(k, v)| {
        !(k.ends_with("_font") || k.ends_with("_fallback"))
            || v.is_null()
            || v.as_str().is_some_and(label)
    })
}

pub(super) fn preference(key: &str, v: &Value) -> Option<Value> {
    let choice = |opts: &[&str]| v.as_str().is_some_and(|s| opts.contains(&s));
    let valid = match key {
        "language" => choice(&["english", "norwegian"]),
        "appearance" => choice(&["light", "dark", "system"]),
        "dark_theme" | "light_theme" | "editor_font_family" => v.as_str().is_some_and(label),
        "density" => choice(&["compact", "comfortable", "spacious"]),
        "focus_dimming" => choice(&["balanced", "gentle", "strong"]),
        "tree_sort" => choice(&["name", "modified", "size", "type"]),
        "graph_colors" => choice(&["off", "folder", "tag"]),
        "link_format" => choice(&["shortest", "relative", "absolute"]),
        "local_graph_depth" => matches!(v.as_u64(), Some(1..=3)),
        "graph_hidden" => v.as_object().is_some_and(|parts| {
            parts.iter().all(|(part, hidden)| {
                matches!(part.as_str(), "orphans" | "unresolved" | "attachments")
                    && hidden.is_boolean()
            })
        }),
        "tab_size" => matches!(v.as_u64(), Some(2 | 4 | 8)),
        "editor_font_size" | "ui_font_size" => {
            let size = v.as_f64()?;
            let range = if key == "ui_font_size" {
                11.0..=16.0
            } else {
                10.0..=28.0
            };
            return (range.contains(&size) && size.fract() == 0.).then(|| json!(size as u32));
        }
        "column_width" if !v.is_null() => {
            let width = v.as_f64()?;
            return (240.0..=2000.0)
                .contains(&width)
                .then(|| json!(width as f32));
        }
        "column_width" => true,
        "readable_width"
        | "soft_wrap"
        | "show_line_numbers"
        | "focus_mode"
        | "typewriter_mode"
        | "preview_follows_source"
        | "folder_file_list"
        | "show_other_files" => v.is_boolean(),
        "typography" if v.is_object() => {
            let t: style_snippets::Typography = serde_json::from_value(v.clone()).ok()?;
            t.valid() && safe_families(v)
        }
        "enabled_style_snippets" => {
            let names = v.as_array()?;
            names.len() <= style_snippets::MAX_ENTRIES
                && names
                    .iter()
                    .enumerate()
                    .all(|(i, n)| n.as_str().is_some_and(snippet_name) && !names[..i].contains(n))
        }
        _ => false,
    };
    valid.then(|| v.clone())
}

pub(super) fn builtin(name: &str) -> bool {
    BUILTINS["themes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["name"] == name)
}

static COLORS: LazyLock<Value> = LazyLock::new(|| json!(ThemeConfigColors::default()));

// Theme Studio retains arbitrary source extensions. Only copy known colour
// roles, syntax colours and radii. Do not forward URLs or author metadata.
pub(super) fn palette(name: &str, v: &Value) -> Option<Value> {
    if !label(name) || v["name"] != name || !matches!(v["mode"].as_str(), Some("light" | "dark")) {
        return None;
    }
    let mut result = json!({"name":name,"mode":v["mode"],"colors":{}});
    for radius in ["radius", "radius.lg"] {
        if let Some(n) = v[radius].as_u64().filter(|n| *n <= 32) {
            result[radius] = json!(n);
        }
    }
    for (role, hex) in v["colors"].as_object()? {
        if COLORS.get(role).is_some()
            || matches!(role.as_str(), "rista.tag" | "rista.code" | "rista.callout")
        {
            if !theme::valid_hex(hex.as_str()?) {
                return None;
            }
            result["colors"][role] = hex.clone();
        }
    }
    let sample = &BUILTINS["themes"][0]["highlight"];
    for (key, entry) in v["highlight"].as_object().into_iter().flatten() {
        if key == "syntax" {
            for (token, style) in entry.as_object()? {
                if sample[key].get(token).is_some() && theme::valid_hex(style["color"].as_str()?) {
                    result["highlight"][key][token]["color"] = style["color"].clone();
                }
            }
        } else if sample.get(key).is_some() && theme::valid_hex(entry.as_str()?) {
            result["highlight"][key] = entry.clone();
        }
    }
    theme::parse_custom(&json!({"themes":[result]}).to_string()).ok()?;
    Some(result)
}

// Deliberately exclude tools, launchers, app lifecycle and unknown future actions.
fn command(name: &str) -> bool {
    matches!(
        name,
        "new_file"
            | "new_folder"
            | "open_file"
            | "open_folder"
            | "save"
            | "save_as"
            | "open_daily_note"
            | "open_weekly_note"
            | "quick_capture"
            | "open_inbox"
            | "task_agenda"
            | "quick_open"
            | "find_in_note"
            | "open_project_search"
            | "open_command_palette"
            | "open_settings"
            | "open_graph"
            | "open_local_graph"
            | "open_outline"
            | "open_backlinks"
            | "open_link_health"
            | "navigate_back"
            | "navigate_forward"
            | "follow_link"
            | "next_tab"
            | "previous_tab"
            | "reopen_tab"
            | "toggle_sidebar"
            | "toggle_theme"
            | "toggle_zen"
            | "toggle_readable_width"
            | "toggle_focus_mode"
            | "toggle_typewriter_mode"
            | "view_live"
            | "view_source"
            | "view_split"
            | "view_preview"
            | "zoom_in"
            | "zoom_out"
            | "zoom_reset"
            | "writing_focus"
            | "prose_assistance"
            | "writing_goals"
            | "toggle_checkbox"
            | "toggle_bold"
            | "toggle_italic"
            | "toggle_highlight"
            | "toggle_quote"
            | "toggle_code"
            | "insert_link"
            | "insert_template"
            | "insert_table"
            | "move_line_up"
            | "move_line_down"
    ) && hotkeys::command(name).is_some()
}

fn shortcut(text: &str) -> bool {
    text.len() <= 64
        && !text.contains(char::is_whitespace)
        && !text.trim_end_matches('-').contains("--")
        && !text.contains("->")
        && Keystroke::parse(text).is_ok_and(|k| {
            let key = k.key.as_str();
            (k.modifiers.platform || k.modifiers.control || k.modifiers.alt)
                && k.key_char.is_none()
                && (key.chars().count() == 1 && !key.contains(char::is_control)
                    || matches!(
                        key,
                        "up" | "down"
                            | "left"
                            | "right"
                            | "enter"
                            | "space"
                            | "tab"
                            | "backspace"
                            | "delete"
                            | "home"
                            | "end"
                    )
                    || key
                        .strip_prefix('f')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=24).contains(&n)))
        })
}

pub(super) fn checked(
    group: &str,
    name: &str,
    v: &Value,
    platform: &str,
    l: Language,
) -> std::result::Result<Value, &'static str> {
    let invalid = l.text(
        "Unsupported. Keep local choice.",
        "Støttes ikke. Beholder lokalt valg.",
    );
    match group {
        // App typography is a full typed value on disk. Vault typography is
        // sparse, so leave omitted properties absent to preserve inheritance.
        "app" if name == "typography" => {
            let t: style_snippets::Typography =
                serde_json::from_value(preference(name, v).ok_or(invalid)?).map_err(|_| invalid)?;
            Ok(json!(t))
        }
        "app" | "vault" if group == "app" || name != "language" => {
            preference(name, v).ok_or(invalid)
        }
        "shortcuts" | "vault_shortcuts" if command(name) => {
            if v.is_null() {
                return Ok(Value::Null);
            }
            let text = v.as_str().filter(|s| shortcut(s)).ok_or(invalid)?;
            let parts = text.to_ascii_lowercase();
            if platform != OS && !parts.split('-').any(|part| part == "secondary")
                || parts.split('-').any(|part| match part {
                    "cmd" => platform != "macos" || OS != "macos",
                    "win" => platform != "windows" || OS != "windows",
                    "super" => platform != OS,
                    _ => false,
                })
            {
                return Err(l.text(
                    "Different platform. Keep local shortcut.",
                    "Annen plattform. Beholder lokal snarvei.",
                ));
            }
            Ok(v.clone())
        }
        "themes" => palette(name, v).ok_or(invalid),
        "snippets" if snippet_name(name) && v.is_object() => {
            let snippet =
                style_snippets::parse(v.to_string().as_bytes(), name, format!("{name}.json"))
                    .map_err(|_| invalid)?;
            let canonical = json!(snippet.file);
            if !safe_families(&canonical["typography"])
                || canonical.to_string().len() as u64 > style_snippets::MAX_FILE_BYTES
            {
                return Err(invalid);
            }
            Ok(canonical)
        }
        _ => Err(invalid),
    }
}

pub(super) fn missing_fonts(key: &str, value: &Value, fonts: &[String]) -> Option<String> {
    let typography = if key == "typography" {
        value
    } else {
        &value["typography"]
    };
    let missing = typography
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.ends_with("_font") || k.ends_with("_fallback"))
        .filter_map(|(_, v)| v.as_str())
        .chain(
            (key == "editor_font_family")
                .then(|| value.as_str())
                .flatten(),
        )
        .filter(|name| !fonts.iter().any(|f| f == name))
        .collect::<Vec<_>>();
    (!missing.is_empty()).then(|| missing.join(", "))
}
