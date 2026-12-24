//! Shared semantics for compact controls that don't display their full name.
use crate::workspace_design::TypeScale as _;
use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::{button::Button, h_flex, switch::Switch, ActiveTheme as _};
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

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
            .aria_label(format!("{label} · {full}"))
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

pub trait IconButtonExt {
    fn named_icon(self, name: impl Into<SharedString>) -> Self;
}

impl IconButtonExt for Button {
    fn named_icon(self, name: impl Into<SharedString>) -> Self {
        let name = name.into();
        self.accessibility_label(name.clone())
            .tooltip(name)
            .min_w(px(24.))
            .min_h(px(24.))
    }
}

/// Keep custom click targets on the same Enter/Space and AXPress path as
/// their pointer action. Tab stops need a stable element id across frames.
pub trait ActionExt: StatefulInteractiveElement + Styled + Sized {
    fn named_action(self, label: impl Into<SharedString>, ring: Hsla) -> Self {
        self.role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .min_h(px(24.))
            .focus_visible(move |s| s.border_2().border_color(ring))
    }

    /// The ring of [`Self::named_action`] where it must not move anything. A
    /// border takes its width from what is inside it and the rows below.
    fn ring_inside(self, ring: Hsla) -> Self {
        self.focus_visible(move |s| {
            let line = BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(2.));
            s.border_color(ring).shadow(vec![line.inset()])
        })
    }
}

impl<T: StatefulInteractiveElement + Styled> ActionExt for T {}

/// The ring of the choice that has the keyboard, in a segmented control. A
/// border takes room of its own, and the choices beside it would move. The
/// padding, none otherwise, gives the same room back.
pub(crate) fn segment_ring(ring: Hsla) -> impl Fn(StyleRefinement) -> StyleRefinement {
    move |style| style.border_2().border_color(ring).p(px(-2.))
}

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

impl IntoElement for KeyboardStop {
    type Element = Self;

    fn into_element(self) -> Self {
        self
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
