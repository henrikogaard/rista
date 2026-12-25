//! Shared semantics for compact controls that don't display their full name.
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::actions::{SelectDown, SelectUp};
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::input::AnyInputState;
use gpui_kit::component::select::{SearchableVec, SelectItem, SelectState};
use gpui_kit::component::{
    button::Button, h_flex, live_region::LiveRegion, switch::Switch, tab::Tab, ActiveTheme as _,
    IndexPath, WindowExt as _,
};
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// Pair editable paths with their basename. Read-only summaries also keep
/// the parent directories, so two folders with the same name remain distinct.
pub(crate) fn folder_label(label: &'static str, path: &Path, editable: bool, cx: &App) -> Div {
    use gpui_kit::component::{tooltip::Tooltip, ActiveTheme};

    let row = h_flex()
        .w_full()
        .gap_2()
        .child(div().flex_none().child(label));
    if path.as_os_str().is_empty() {
        return row;
    }
    let full = crate::native_path::desktop(path).display().to_string();
    let visible = if editable {
        crate::native_path::name(path)
    } else {
        crate::dialogs::shown_path(path, None)
    };
    row.child(
        div()
            .id(format!("folder-label-{label}"))
            .role(Role::Label)
            .aria_value(format!("{label} · {full}"))
            .min_w_0()
            .text_caption()
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .text_ellipsis_start()
            .child(visible)
            .tooltip(move |window, cx| {
                // Constrain the text itself so even an unbroken path wraps.
                let full = full.clone();
                Tooltip::element(move |_, _| {
                    div()
                        .max_w(px(448.))
                        .whitespace_normal()
                        .child(full.clone())
                })
                .build(window, cx)
            }),
    )
}

/// A live text that takes no room, for a message that is not drawn or that
/// something else draws.
pub(crate) fn unseen(text: LiveRegion) -> LiveRegion {
    text.absolute().size_0().overflow_hidden()
}

/// How long a text stands still before it is said.
const SETTLED: Duration = Duration::from_millis(800);

/// Says a text once it has stood still, for a count or a result that changes
/// while someone types. The text is drawn somewhere beside it.
#[derive(IntoElement)]
pub(crate) struct Settled {
    id: ElementId,
    text: SharedString,
    problem: bool,
}

impl Settled {
    pub(crate) fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            problem: false,
        }
    }

    pub(crate) fn problem(mut self, problem: bool) -> Self {
        self.problem = problem;
        self
    }
}

#[derive(Default)]
struct Settling {
    text: SharedString,
    settled: bool,
    wait: Option<Task<()>>,
}

impl RenderOnce for Settled {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Settling::default());
        let settled = state.update(cx, |state, cx| {
            if state.text != self.text {
                state.text = self.text.clone();
                state.settled = false;
                state.wait = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLED).await;
                    let _ = this.update(cx, |state, cx| {
                        state.settled = true;
                        cx.notify();
                    });
                }));
            }
            state.settled
        });
        let text = LiveRegion::new(self.id, if settled { self.text } else { "".into() });
        unseen(if self.problem { text.assertive() } else { text })
    }
}

/// One choice in a segmented control. A screen reader gets no name for the
/// control itself, so each choice says which setting it belongs to.
pub(crate) fn choice(setting: &str, choice: impl Into<SharedString>) -> Tab {
    let choice = choice.into();
    let name = format!("{setting} · {choice}");
    Tab::new()
        .debug_selector(|| format!("choice:{name}"))
        .aria_label(name.clone())
        .label(choice)
}

/// The name of a list of values. A screen reader on Linux is not told which
/// value is chosen, so there the name says it.
pub(crate) fn select_name(
    name: &str,
    list: &Entity<SelectState<Values>>,
    cx: &App,
) -> SharedString {
    let chosen = list.read(cx).selected_value();
    name_with_value(name, chosen.filter(|_| cfg!(target_os = "linux")))
}

/// The name of what folds something. Only Windows is given the state itself, so
/// elsewhere the name says it.
pub(crate) fn fold_name(name: &str, open: bool, cx: &App) -> SharedString {
    if cfg!(windows) {
        return name.to_owned().into();
    }
    let windows = cx.try_global::<crate::windows::WindowManager>();
    let language = windows.map_or_else(Default::default, |all| all.settings.language);
    let state = match open {
        true => language.text("expanded", "utvidet"),
        false => language.text("collapsed", "sammenfoldet"),
    };
    format!("{name} · {state}").into()
}

/// GPUI gives the keyboard to a view inside the one AccessKit answers for, so
/// a window that is asked where the keyboard is names itself. To be called
/// once, before the first window opens.
#[cfg(target_os = "macos")]
pub(crate) fn forward_focus() {
    use objc2::ffi::class_addMethod;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::sel;
    type Answer = extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject;
    let class = AnyClass::get(c"GPUIWindow").expect("GPUI has a class for its windows");
    // SAFETY: GPUI registers this subclass of `NSWindow` before `main`. The
    // method is a part of the program, and takes and gives what AppKit's does.
    unsafe {
        let answer = std::mem::transmute::<Answer, Imp>(focused_element);
        class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(accessibilityFocusedUIElement),
            answer,
            c"@@:".as_ptr(),
        );
    }
}

/// Where the keyboard is in `window`: what its view answers, or the window
/// itself. The view knows of nothing until the frame after the first question.
#[cfg(target_os = "macos")]
extern "C-unwind" fn focused_element(
    window: &objc2::runtime::AnyObject,
    _: objc2::runtime::Sel,
) -> *mut objc2::runtime::AnyObject {
    use objc2::{msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: AppKit's windows have the first method, and its views the second.
    unsafe {
        let view: Option<Retained<AnyObject>> = msg_send![window, contentView];
        let element: Option<Retained<AnyObject>> =
            view.and_then(|view| msg_send![&*view, accessibilityFocusedUIElement]);
        match element {
            Some(element) => Retained::autorelease_ptr(element),
            None => std::ptr::from_ref(window).cast_mut(),
        }
    }
}

/// The values of a list, where each row can tell which one the list is on.
pub(crate) type Values = SearchableVec<Value>;

#[derive(Clone)]
pub(crate) struct Value {
    text: String,
    list: WeakEntity<SelectState<Values>>,
}

pub(crate) fn values(
    texts: impl IntoIterator<Item = String>,
    cx: &Context<SelectState<Values>>,
) -> Values {
    let list = cx.weak_entity();
    let value = |text| Value {
        text,
        list: list.clone(),
    };
    SearchableVec::new(texts.into_iter().map(value).collect::<Vec<_>>())
}

impl SelectItem for Value {
    type Value = String;

    fn title(&self) -> SharedString {
        self.text.clone().into()
    }

    fn value(&self) -> &String {
        &self.text
    }

    /// The open list has the keyboard, and a screen reader is told of the row
    /// the arrows came to only if the list names it.
    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let list = self.list.clone();
        div()
            .child(self.title())
            .child(gpui_kit::base::active_row(move |cx| {
                Some(value_row(list.upgrade()?.read(cx).selected_index(cx)?))
            }))
    }
}

/// What the library calls a row in a list of values.
fn value_row(row: IndexPath) -> ElementId {
    format!("list-item-{row}").into()
}

/// The same for a list of values with a field above it, which keeps the
/// keyboard.
pub(crate) fn searchable(list: &Entity<SelectState<Values>>, select: impl IntoElement) -> Div {
    let list = list.clone();
    div().child(select).after_arrows(move |window, cx| {
        if let Some(row) = list.read(cx).selected_index(cx) {
            let row = [
                "list-scroll-bounce".into(),
                "virtual-list".into(),
                value_row(row),
            ];
            arrows_came_to("list-state", row, window, cx);
        }
    })
}

/// The arrows chose a row of a list while the keyboard stays in the field. A
/// screen reader is told of it only if the field names the row, which it does
/// until somebody types. `around` is an element around both, and `row` the ids
/// from there to the row.
pub(crate) fn arrows_came_to<const N: usize>(
    around: impl Into<ElementId>,
    row: [ElementId; N],
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(AnyInputState::Input(field)) = window.focused_input(cx) {
        field.update(cx, |field, cx| {
            field.set_active_row(around, row, window, cx)
        });
    }
}

/// Something else than the arrows chose a row.
pub(crate) fn back_to_field(window: &mut Window, cx: &mut App) {
    if let Some(AnyInputState::Input(field)) = window.focused_input(cx) {
        field.update(cx, |field, cx| field.clear_active_row(cx));
    }
}

pub(crate) trait ArrowsExt: InteractiveElement {
    /// Run `then` after a list inside has moved its choice for an arrow.
    fn after_arrows(self, then: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let up = Rc::new(then);
        let down = up.clone();
        self.capture_action(move |_: &SelectUp, window, cx| {
            let then = up.clone();
            window.defer(cx, move |window, cx| then(window, cx));
        })
        .capture_action(move |_: &SelectDown, window, cx| {
            let then = down.clone();
            window.defer(cx, move |window, cx| then(window, cx));
        })
    }
}

impl<E: InteractiveElement> ArrowsExt for E {}

fn name_with_value(name: &str, value: Option<&String>) -> SharedString {
    match value {
        Some(value) => format!("{name} · {value}").into(),
        None => name.to_owned().into(),
    }
}

pub trait IconButtonExt {
    /// The tooltip is the name, and is given once. With a `label` that text
    /// would be the name, so a count beside the icon is a `child`.
    fn named_icon(self, name: impl Into<SharedString>) -> Self;
}

impl IconButtonExt for Button {
    fn named_icon(self, name: impl Into<SharedString>) -> Self {
        self.tooltip(name).min_w(px(24.)).min_h(px(24.))
    }
}

/// The style of [`ActionExt::ring_inside`], for what changes more than that
/// with the focus.
pub(crate) fn inner_ring(style: StyleRefinement, ring: Hsla) -> StyleRefinement {
    let line = BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(2.));
    style.border_color(ring).shadow(vec![line.inset()])
}

/// Keep custom click targets on the same Enter/Space and AXPress path as
/// their pointer action. Tab stops need a stable element id across frames.
pub trait ActionExt: StatefulInteractiveElement + Styled + Sized {
    fn named_action(self, label: impl Into<SharedString>, ring: Hsla) -> Self {
        self.role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            // A dialog takes the Return that nobody claims for its answer.
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                    window.prevent_default();
                }
            })
            .min_h(px(24.))
            .focus_visible(move |s| s.border_2().border_color(ring))
    }

    /// The same for what folds something.
    fn named_fold(self, name: &str, open: bool, cx: &App) -> Self {
        self.named_action(fold_name(name, open, cx), cx.theme().ring)
            .aria_expanded(open)
    }

    /// The ring of [`Self::named_action`] where it must not move anything. A
    /// border takes its width from what is inside it and the rows below.
    fn ring_inside(self, ring: Hsla) -> Self {
        self.focus_visible(move |s| inner_ring(s, ring))
    }

    /// Room between that ring and a text that begins at the edge. The text
    /// stays where it is.
    fn ring_room(self, beside: Pixels) -> Self {
        self.px(beside).mx(-beside)
    }
}

impl<T: StatefulInteractiveElement + Styled> ActionExt for T {}

/// Where a page is scrolled to, and what had the keyboard on it last.
#[derive(Clone, Default)]
pub(crate) struct KeyboardScroll {
    handle: ScrollHandle,
    last: Rc<RefCell<Option<WeakFocusHandle>>>,
    /// The offset of the last draw, if that control was in sight.
    seen: Rc<Cell<Option<Point<Pixels>>>>,
}

impl std::ops::Deref for KeyboardScroll {
    type Target = ScrollHandle;

    fn deref(&self) -> &ScrollHandle {
        &self.handle
    }
}

/// Something that says where it is while it has the keyboard.
pub(crate) struct KeyboardStop {
    child: AnyElement,
    scroll: Option<KeyboardScroll>,
    ring: bool,
}

pub(crate) trait KeyboardStopExt: IntoElement {
    /// A control or a row of them. A page scrolls to the smallest of its
    /// stops that has the keyboard.
    fn keyboard_stop(self) -> KeyboardStop {
        KeyboardStop {
            child: self.into_any_element(),
            scroll: None,
            ring: false,
        }
    }

    /// A page or a list that keeps the stop a key moves to in sight, also when
    /// a key changes the page. A click and scrolling by hand leave it where it
    /// is.
    fn follows_keyboard(self, scroll: &KeyboardScroll) -> KeyboardStop {
        KeyboardStop {
            child: self.into_any_element(),
            scroll: Some(scroll.clone()),
            ring: false,
        }
    }
}

impl<T: IntoElement> KeyboardStopExt for T {}

pub(crate) trait SwitchExt {
    /// The switch's own ring is its border, which has the colour of a switch
    /// that is on. This one is outside, so it needs three pixels that no
    /// container clips.
    fn ring_outside(self) -> KeyboardStop;
}

impl SwitchExt for Switch {
    fn ring_outside(self) -> KeyboardStop {
        KeyboardStop {
            ring: true,
            ..self.focus_ring(false).keyboard_stop()
        }
    }
}

impl Element for KeyboardStop {
    type RequestLayoutState = ();
    /// It has the keyboard.
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(focus) = self.child.prepaint(window, cx) else {
            if let Some(scroll) = &self.scroll {
                scroll.last.take();
            }
            return false;
        };
        // The smallest stop in here that has the keyboard has said so.
        let mut stop = window.take_autoscroll().unwrap_or(bounds);
        if let Some(scroll) = &self.scroll {
            let focus = Some(focus.downgrade());
            let moved = scroll.last.replace(focus.clone()) != focus;
            // Room for a ring outside the control.
            let (page, ring) = (scroll.bounds(), stop.dilate(px(4.)));
            let (top, bottom) = (page.top() - ring.top(), page.bottom() - ring.bottom());
            // To the nearest edge, or not at all when it is in sight or
            // fills the page.
            let by = px(0.).clamp(top.min(bottom), top.max(bottom));
            // What a key changes can also move the control out of sight, or
            // cover it. Scrolling by hand changes the offset.
            let at = Some(scroll.offset());
            let seen = scroll.seen.replace(at.filter(|_| by == px(0.)));
            if by != px(0.) && (moved || seen == at) && window.last_input_was_keyboard() {
                scroll.set_offset(scroll.offset() + point(px(0.), by));
                window.defer(cx, |window, _| window.refresh());
                stop.origin.y += by;
            }
        }
        window.request_autoscroll(stop);
        true
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        focused: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        if self.ring && *focused && window.last_input_was_keyboard() {
            let (ring, line) = (cx.theme().ring, BorderStyle::Solid);
            let bounds = bounds.dilate(px(3.));
            // As round as the track.
            let radius = match cx.theme().radius {
                corner if corner < px(4.) => corner + px(3.),
                _ => bounds.size.height / 2.,
            };
            let ring = quad(bounds, radius, transparent_black(), px(2.), ring, line);
            window.paint_quad(ring);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::name_with_value;

    #[test]
    fn a_list_says_its_value_in_its_name() {
        let value = "Fjord".to_owned();
        assert_eq!(name_with_value("Palette", Some(&value)), "Palette · Fjord");
        assert_eq!(name_with_value("Palette", None), "Palette");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_window_asks_accesskit_where_the_keyboard_is() {
        use objc2::{runtime::AnyClass, sel};
        let answer = || {
            let class = AnyClass::get(c"GPUIWindow").unwrap();
            let method = class.instance_method(sel!(accessibilityFocusedUIElement));
            method.unwrap().implementation() as usize
        };
        let of_appkit = answer();
        super::forward_focus();
        assert_ne!(answer(), of_appkit);
    }

    /// Stands for a window with its view, and for a view with its element.
    #[cfg(target_os = "macos")]
    mod asked {
        use objc2::{define_class, msg_send, rc::Retained, runtime::NSObject};
        use objc2::{AnyThread, DefinedClass};

        define_class!(
            #[unsafe(super(NSObject))]
            #[ivars = Option<Retained<Asked>>]
            pub(super) struct Asked;

            impl Asked {
                #[unsafe(method_id(contentView))]
                fn view(&self) -> Option<Retained<Asked>> {
                    self.ivars().clone()
                }

                #[unsafe(method_id(accessibilityFocusedUIElement))]
                fn element(&self) -> Option<Retained<Asked>> {
                    self.ivars().clone()
                }
            }
        );

        impl Asked {
            pub(super) fn with(inside: Option<Retained<Asked>>) -> Retained<Self> {
                let new = Self::alloc().set_ivars(inside);
                unsafe { msg_send![super(new), init] }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_window_has_the_keyboard_until_its_view_knows_better() {
        use asked::Asked;
        use objc2::{rc::autoreleasepool, runtime::AnyObject, sel};
        let answer = |window: &AnyObject| {
            let asked = sel!(accessibilityFocusedUIElement);
            autoreleasepool(|_| super::focused_element(window, asked).cast_const())
        };
        let element = Asked::with(None);
        let window = Asked::with(Some(Asked::with(Some(element.clone()))));
        assert!(std::ptr::eq(answer(&window), &**element as &AnyObject));
        for silent in [Some(Asked::with(None)), None] {
            let window: &AnyObject = &Asked::with(silent);
            assert!(std::ptr::eq(answer(window), window));
        }
    }
}
