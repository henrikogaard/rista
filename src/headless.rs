//! Windows for tests: what `main` installs, on GPUI's headless platform.
//! Nothing opens on screen, and settings go to the test's own folder.
use crate::settings::Settings;
use crate::windows::{self, WindowManager, WindowRecord};
use gpui_kit::accesskit::{self, NodeId, Tree, TreeId, TreeUpdate};
use gpui_kit::component::input::AnyInputState;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    div, AnyWindowHandle, App, AppContext, AsyncApp, Context, IntoElement, KeyDownEvent,
    KeyUpEvent, Keystroke, Render, Role, Task, TestAppContext, VisualTestContext, Window,
    WindowOptions,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use unicode_segmentation::UnicodeSegmentation as _;

/// The app before its first window, with `settings` as the saved ones.
pub(crate) fn start(settings: &Settings, cx: &mut TestAppContext) {
    // Timers and scans wake the app from their own threads.
    cx.executor().allow_parking();
    settings.save();
    cx.update(crate::install);
    // A dialog that slides in moves away from a click on a slow machine.
    cx.update(|cx| cx.set_reduce_motion(true));
}

/// Do what opens windows, and wait until it has.
pub(crate) fn in_turn<R: 'static>(
    cx: &mut TestAppContext,
    job: impl AsyncFnOnce(&mut AsyncApp) -> R + 'static,
) -> R {
    let task = cx.update(|cx| windows::in_turn(cx, job));
    finish(task, cx)
}

fn finish<R: 'static>(task: Task<R>, cx: &mut TestAppContext) -> R {
    cx.foreground_executor().clone().block_test(task)
}

/// A workspace window on `paths`.
pub(crate) fn open_window(paths: Vec<PathBuf>, cx: &mut TestAppContext) -> WindowRecord {
    let task = cx.update(|cx| windows::open_new_window(paths, cx));
    finish(task, cx).expect("the workspace opens headlessly")
}

/// A workspace window on `vault` with `note` in front.
pub(crate) fn open_note(vault: &Path, note: &str, cx: &mut TestAppContext) -> WindowRecord {
    let record = open_window(vec![vault.to_path_buf(), vault.join(note)], cx);
    cx.run_until_parked();
    record
}

/// The Settings window of a workspace, in front of it.
pub(crate) fn open_settings(id: u64, cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| windows::open_settings(id, None, cx));
    cx.run_until_parked();
    cx.read(|cx| {
        let manager = cx.global::<WindowManager>();
        manager.settings_window(id).map(|settings| settings.window)
    })
    .expect("Settings open headlessly")
}

struct Reader(Box<dyn Fn(&App)>);

impl Render for Reader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(cx);
        div()
    }
}

/// A second window whose content reads other entities as it draws, as a page
/// of preferences reads its workspace.
pub(crate) fn open_reader(
    read: impl Fn(&App) + 'static,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    let task = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| Reader(Box::new(read)))
        })
    });
    let (window, _) = finish(task, cx).expect("the second window opens headlessly");
    cx.run_until_parked();
    window
}

/// Close a window the way its own close routine does.
pub(crate) fn close(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, _| window.remove_window())
        .expect("the window was open");
    cx.run_until_parked();
}

/// Press and let go of keys, as a control that has the keyboard needs.
pub(crate) fn press(window: AnyWindowHandle, keys: &'static str, cx: &TestAppContext) {
    let mut drawn = VisualTestContext::from_window(window, cx);
    for key in keys.split(' ') {
        let keystroke = Keystroke::parse(key).unwrap();
        drawn.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        drawn.simulate_event(KeyUpEvent { keystroke });
    }
}

/// What a window gives a screen reader: the accessibility tree of its last
/// frame. It says what is in the tree, not how Orca, Narrator or VoiceOver
/// reads it.
pub(crate) struct ScreenReader {
    window: AnyWindowHandle,
    /// The live texts of the last look, by their place in the tree.
    heard: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Node {
    pub(crate) role: String,
    /// The name each platform reads. Plain text is named by its value.
    pub(crate) name: String,
    pub(crate) value: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) level: Option<u64>,
    pub(crate) selected: Option<bool>,
    pub(crate) expanded: Option<bool>,
    id: String,
    label: Option<String>,
}

impl Node {
    fn read(node: &serde_json::Value) -> Self {
        let aria = &node["aria"];
        let text = |key: &str| aria[key].as_str().map(str::to_owned);
        let role = aria["role"].as_str().unwrap_or_default().to_owned();
        let (label, value) = (text("label"), text("value"));
        let name = if role == "Label" { &value } else { &label };
        Self {
            name: name.clone().unwrap_or_default(),
            description: text("description"),
            level: aria["level"].as_u64(),
            selected: aria["selected"].as_bool(),
            expanded: aria["expanded"].as_bool(),
            id: node["accesskit_id"].as_str().unwrap_or_default().to_owned(),
            role,
            label,
            value,
        }
    }

    pub(crate) fn is(&self, role: Role) -> bool {
        self.role == format!("{role:?}")
    }

    /// The tree a test can read has no mark for a live text. A live one has
    /// its text both as name and as value, and no other text has.
    fn live(&self) -> Option<&String> {
        let speaks = self.is(Role::Status) || self.is(Role::Dialog);
        self.value
            .as_ref()
            .filter(|_| speaks && self.value == self.label)
    }
}

/// A node with its role, name and text, and what is worked out from the text.
fn whole_node(node: &serde_json::Value) -> accesskit::Node {
    let aria = &node["aria"];
    let role = (0..=u8::MAX)
        .filter_map(Role::n)
        .find(|role| Some(&*format!("{role:?}")) == aria["role"].as_str())
        .unwrap();
    let mut whole = accesskit::Node::new(role);
    if let Some(label) = aria["label"].as_str() {
        whole.set_label(label);
    }
    let Some(text) = aria["value"].as_str() else {
        return whole;
    };
    whole.set_value(text);
    if role == Role::TextRun {
        let characters: Vec<&str> = text.graphemes(true).collect();
        let blank = |character: &str| character.trim().is_empty();
        let words: Vec<u8> = (0..characters.len())
            .filter(|ix| !blank(characters[*ix]) && (*ix == 0 || blank(characters[ix - 1])))
            .map(|ix| ix as u8)
            .collect();
        whole.set_word_starts(words);
        let lengths = characters.iter().map(|character| character.len() as u8);
        whole.set_character_lengths(lengths.collect::<Vec<_>>());
    }
    whole
}

impl ScreenReader {
    pub(crate) fn start(window: AnyWindowHandle, cx: &mut TestAppContext) -> Self {
        VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
        let mut reader = Self {
            window,
            heard: HashMap::new(),
        };
        reader.said(cx);
        reader
    }

    fn tree(&self, cx: &mut TestAppContext) -> serde_json::Value {
        cx.run_until_parked();
        let mut window = VisualTestContext::from_window(self.window, cx);
        let tree = window.update(|window, _| window.debug_a11y_tree_json());
        serde_json::from_str(&tree.expect("a screen reader is on")).unwrap()
    }

    /// The tree as the platforms get it. A test can only read it as JSON, which
    /// leaves out how the text runs are divided.
    pub(crate) fn update(&self, cx: &mut TestAppContext) -> TreeUpdate {
        let tree = self.tree(cx);
        let nodes = tree["nodes"].as_object().unwrap();
        let id = |key: &str| {
            let id = nodes[key]["accesskit_id"].as_str().unwrap();
            NodeId(id.parse().unwrap())
        };
        let mut read: HashMap<&str, accesskit::Node> = nodes
            .iter()
            .map(|(key, node)| (key.as_str(), whole_node(node)))
            .collect();
        for (key, node) in nodes {
            let children: Vec<&str> = node["children"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|child| child.as_str())
                .collect();
            read.get_mut(key.as_str())
                .unwrap()
                .set_children(children.iter().map(|key| id(key)).collect::<Vec<_>>());
            // A line that is too long for one run goes on in the next.
            for pair in children.windows(2) {
                let long = read[pair[0]].role() == Role::TextRun
                    && read[pair[0]].character_lengths().len() == usize::from(u8::MAX)
                    && !read[pair[0]].value().unwrap().ends_with('\n');
                if long {
                    read.get_mut(pair[0]).unwrap().set_next_on_line(id(pair[1]));
                    read.get_mut(pair[1])
                        .unwrap()
                        .set_previous_on_line(id(pair[0]));
                }
            }
        }
        let root = id(tree["root"].as_str().unwrap());
        let focus = tree["active_descendant_focus"].as_str();
        TreeUpdate {
            nodes: read
                .into_iter()
                .map(|(key, node)| (id(key), node))
                .collect(),
            tree: Some(Tree::new(root)),
            tree_id: TreeId::ROOT,
            focus: focus.or(tree["gpui_focus"].as_str()).map_or(root, id),
        }
    }

    /// Every node, from the top of the window down.
    pub(crate) fn nodes(&self, cx: &mut TestAppContext) -> Vec<Node> {
        let tree = self.tree(cx);
        let mut waiting = vec![&tree["root"]];
        let mut found = vec![];
        while let Some(key) = waiting.pop().and_then(|key| key.as_str()) {
            let node = &tree["nodes"][key];
            found.push(Node::read(node));
            waiting.extend(node["children"].as_array().into_iter().flatten().rev());
        }
        found
    }

    /// Every node with this role and name.
    pub(crate) fn all(&self, role: Role, name: &str, cx: &mut TestAppContext) -> Vec<Node> {
        let mut nodes = self.nodes(cx);
        nodes.retain(|node| node.is(role) && node.name == name);
        nodes
    }

    /// The only node with this role and name.
    pub(crate) fn one(&self, role: Role, name: &str, cx: &mut TestAppContext) -> Node {
        let mut found = self.all(role, name, cx);
        if found.len() == 1 {
            return found.remove(0);
        }
        let names = self.names(role, cx);
        panic!("{} of {role:?} “{name}” among {names:#?}", found.len());
    }

    pub(crate) fn names(&self, role: Role, cx: &mut TestAppContext) -> Vec<String> {
        let nodes = self.nodes(cx).into_iter();
        nodes.filter(|n| n.is(role)).map(|n| n.name).collect()
    }

    /// The texts and controls that say nothing about themselves, or say their
    /// name twice.
    pub(crate) fn ill_named(&self, cx: &mut TestAppContext) -> Vec<Node> {
        let mut nodes = self.nodes(cx);
        nodes.retain(|node| {
            let reads = [
                Role::Label,
                Role::Heading,
                Role::Button,
                Role::CheckBox,
                Role::ComboBox,
                Role::Link,
                Role::Menu,
                Role::MultilineTextInput,
                Role::Switch,
                Role::Tab,
                Role::TextInput,
            ];
            let empty = node.name.trim().is_empty();
            node.description
                .as_ref()
                .is_some_and(|text| *text == node.name)
                || empty && reads.iter().any(|role| node.is(*role))
        });
        nodes
    }

    /// What can be read of the notes on show, and of the fields.
    pub(crate) fn text(&self, cx: &mut TestAppContext) -> String {
        let nodes = self.nodes(cx).into_iter();
        let runs = nodes.filter(|node| node.is(Role::TextRun));
        runs.filter_map(|run| run.value)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Presses a key until the keyboard is at what has this name, or has it
    /// before a value or a state.
    pub(crate) fn press_until(&self, key: &str, name: &str, cx: &mut TestAppContext) -> Node {
        let mut passed = vec![];
        while passed.len() < 200 {
            let place = self.focus(cx);
            let rest = place.name.strip_prefix(name);
            if rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(" · ")) {
                return place;
            }
            passed.push(place.name);
            cx.simulate_keystrokes(self.window, key);
        }
        panic!("“{name}” is not among {passed:#?}");
    }

    /// What is told as having the keyboard: the row a list is at, before the
    /// list itself or the field above it.
    pub(crate) fn focus(&self, cx: &mut TestAppContext) -> Node {
        let tree = self.tree(cx);
        let row = tree["active_descendant_focus"].as_str();
        let named =
            VisualTestContext::from_window(self.window, cx).update(|window, cx| {
                match window.focused_input(cx)? {
                    AnyInputState::Input(field) => field.read(cx).active_row(),
                    AnyInputState::Editor(note) => note.read(cx).active_row(),
                    _ => None,
                }
            });
        if let Some(id) = named.map(|id| id.0.to_string()) {
            assert_eq!(row, None);
            let mut nodes = self.nodes(cx).into_iter();
            return nodes
                .find(|node| node.id == id)
                .expect("the row a field names is in the tree");
        }
        let focus = row.or(tree["gpui_focus"].as_str()).unwrap_or_default();
        Node::read(&tree["nodes"][focus])
    }

    /// How many stops Tab makes in the window.
    pub(crate) fn stops(&self, cx: &mut TestAppContext) -> u64 {
        self.tree(cx)["frame"]["tab_stop_count"].as_u64().unwrap()
    }

    /// The live texts that have turned up or changed since the last look, which
    /// is what gets announced.
    pub(crate) fn said(&mut self, cx: &mut TestAppContext) -> Vec<String> {
        let nodes = self.nodes(cx);
        let now: HashMap<String, String> = nodes
            .iter()
            .filter_map(|node| Some((node.id.clone(), node.live()?.clone())))
            .collect();
        let mut said: Vec<String> = now
            .iter()
            .filter(|(id, text)| self.heard.get(*id) != Some(*text))
            .map(|(_, text)| text.clone())
            .collect();
        said.sort();
        self.heard = now;
        said
    }

    /// Draw the whole window again, as any small change may.
    pub(crate) fn redraw(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
    }
}
