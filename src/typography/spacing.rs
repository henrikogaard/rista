//! GPUI has no letter-spacing style. Carry the distance through its font and
//! layout cache keys, then adjust the shaped line once, before wrapping,
//! hit-testing or painting. No spacer characters enter the editor or clipboard.
use futures_channel::oneshot;
use gpui_kit::*;
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};
use unicode_segmentation::GraphemeCursor;

const TAG: &str = "RSTA";
const SHIFT: u32 = usize::BITS - 5;

pub(crate) fn features(gap: f32) -> FontFeatures {
    FontFeatures(Arc::new(vec![(TAG.into(), (gap * 10.).round() as u32)]))
}

pub(crate) fn application() -> Application {
    Application::with_platform(Rc::new(WritingPlatform(platform::current_platform(false))))
}

// The platform is GPUI's only public injection point for the text system.
// Forward everything else, including native window and accessibility behavior.
macro_rules! forward {
    ($($(#[$attr:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $out:ty)?;)+) => {
        $($(#[$attr])* fn $name(&self, $($arg: $ty),*) $(-> $out)? {
            self.0.$name($($arg),*)
        })+
    }
}

struct WritingPlatform(Rc<dyn Platform>);
impl Platform for WritingPlatform {
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        Arc::new(SpacedText(self.0.text_system()))
    }

    forward! {
        fn platform_info() -> PlatformInfo;
        fn background_executor() -> BackgroundExecutor;
        fn foreground_executor() -> ForegroundExecutor;
        fn run(callback: Box<dyn FnOnce()>);
        fn quit();
        fn set_initial_windowing(request: WindowingRequest);
        fn request_windowing(request: WindowingRequest) -> Task<Result<()>>;
        fn restart(path: Option<PathBuf>, arguments: Vec<OsString>);
        fn activate(ignore: bool);
        fn set_activation_policy(policy: ActivationPolicy);
        fn hide();
        fn hide_other_apps();
        fn unhide_other_apps();
        fn displays() -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display() -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(callback: Box<dyn FnMut()>);
        fn active_window() -> Option<AnyWindowHandle>;
        fn window_stack() -> Option<Vec<AnyWindowHandle>>;
        fn is_screen_capture_supported() -> bool;
        fn screen_capture_sources() -> oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        fn open_window(handle: AnyWindowHandle, options: WindowParams) -> Result<Box<dyn PlatformWindow>>;
        fn window_appearance() -> WindowAppearance;
        fn set_window_appearance(appearance: Option<WindowAppearance>);
        fn button_layout() -> Option<WindowButtonLayout>;
        fn text_scale_factor() -> f32;
        fn on_text_scale_factor_change(callback: Box<dyn FnMut()>);
        fn open_url(url: &str);
        fn on_open_urls(callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(options: PathPromptOptions) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(directory: &Path, name: Option<&str>) -> oneshot::Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs() -> bool;
        fn reveal_path(path: &Path);
        fn open_with_system(path: &Path);
        fn on_quit(callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(callback: Box<dyn FnMut()>);
        fn on_system_sleep(callback: Box<dyn FnMut()>);
        fn on_system_wake(callback: Box<dyn FnMut()>);
        fn on_app_lifecycle(callback: Box<dyn FnMut(AppLifecyclePhase)>);
        fn on_memory_warning(callback: Box<dyn FnMut()>);
        fn gestures() -> Option<Rc<dyn PlatformGestures>>;
        fn set_menus(menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus() -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(menu: Vec<MenuItem>, keymap: &Keymap);
        fn perform_dock_menu_action(action: usize);
        fn add_recent_document(path: &Path);
        fn update_jump_list(menus: Vec<MenuItem>, entries: Vec<SmallVec<[PathBuf; 2]>>) -> Task<Vec<SmallVec<[PathBuf; 2]>>>;
        fn on_app_menu_action(callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn debug_state() -> serde_json::Value;
        fn thermal_state() -> ThermalState;
        fn on_thermal_state_change(callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(reason: &str) -> Task<Result<ActivityGuard>>;
        fn power_mode() -> PowerMode;
        fn on_power_mode_change(callback: Box<dyn FnMut()>);
        fn set_app_identity(identifier: &str, name: &str);
        fn show_system_notification(notification: SystemNotification);
        fn dismiss_system_notification(tag: &str) -> Task<()>;
        fn on_system_notification_response(callback: Box<dyn FnMut(SystemNotificationResponse)>);
        fn compositor_name() -> &'static str;
        fn graphical_environment() -> Option<GraphicalEnvironment>;
        fn app_path() -> Result<PathBuf>;
        fn path_for_auxiliary_executable(name: &str) -> Result<PathBuf>;
        fn set_cursor_style(style: CursorStyle);
        fn hide_cursor_until_mouse_moves();
        fn is_cursor_visible() -> bool;
        fn should_auto_hide_scrollbars() -> bool;
        fn read_from_clipboard() -> Option<ClipboardItem>;
        fn write_to_clipboard(item: ClipboardItem);
        fn read_from_clipboard_async() -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(any(target_os="linux",target_os="freebsd"))]
        fn read_from_primary() -> Option<ClipboardItem>;
        #[cfg(any(target_os="linux",target_os="freebsd"))]
        fn write_to_primary(item: ClipboardItem);
        #[cfg(target_os="macos")]
        fn read_from_find_pasteboard() -> Option<ClipboardItem>;
        #[cfg(target_os="macos")]
        fn write_to_find_pasteboard(item: ClipboardItem);
        fn write_credentials(url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        #[cfg(target_os="macos")]
        fn write_credentials_if_not_exists(url: &str, username: &str, password: &[u8]) -> Task<Result<bool>>;
        fn read_credentials(url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(url: &str) -> Task<Result<()>>;
        fn keyboard_layout() -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper() -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(callback: Box<dyn FnMut()>);
    }
}

struct SpacedText(Arc<dyn PlatformTextSystem>);

// Desktop backends allocate sequential font indices. Reserve the high five
// bits for tenths of a pixel in GPUI's cache only. Shaped runs (including
// fallback glyphs) always come back from the OS with native IDs.
fn native(id: FontId) -> FontId {
    FontId(id.0 & ((1 << SHIFT) - 1))
}

impl PlatformTextSystem for SpacedText {
    forward! {
        fn add_fonts(fonts: Vec<Cow<'static, [u8]>>) -> Result<()>;
        fn all_font_names() -> Vec<String>;
        fn set_missing_glyph_sink(sink: Option<Arc<dyn MissingGlyphSink>>);
        fn glyph_dilation_for_color(color: Hsla) -> u8;
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let Some((_, gap)) = font
            .features
            .tag_value_list()
            .iter()
            .find(|(tag, _)| tag == TAG)
        else {
            return self.0.font_id(font);
        };
        let mut font = font.clone();
        Arc::make_mut(&mut font.features.0).retain(|(tag, _)| tag != TAG);
        let id = self.0.font_id(&font)?;
        anyhow::ensure!(id == native(id) && *gap <= 30, "Invalid spaced font");
        Ok(FontId(id.0 | ((*gap as usize) << SHIFT)))
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some((shown, runs)) = without_line_end(text, runs) {
            let mut line = self.layout_line(shown, size, &runs);
            line.len = text.len();
            return line;
        }
        let Some(gap) = runs
            .iter()
            .map(|r| r.font_id.0 >> SHIFT)
            .find(|gap| *gap != 0)
        else {
            return self.0.layout_line(text, size, runs);
        };
        let runs: SmallVec<[_; 4]> = runs
            .iter()
            .map(|r| FontRun {
                len: r.len,
                font_id: native(r.font_id),
            })
            .collect();
        let mut line = self.0.layout_line(text, size, &runs);
        space_clusters(&mut line, text, px(gap as f32 / 10.));
        line
    }

    fn prewarm_fonts(&self, ids: &[FontId]) {
        self.0
            .prewarm_fonts(&ids.iter().copied().map(native).collect::<Vec<_>>());
    }
    fn font_metrics(&self, id: FontId) -> FontMetrics {
        self.0.font_metrics(native(id))
    }
    fn typographic_bounds(&self, id: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.0.typographic_bounds(native(id), glyph)
    }
    fn advance(&self, id: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        self.0.advance(native(id), glyph)
    }
    fn glyph_for_char(&self, id: FontId, ch: char) -> Option<GlyphId> {
        self.0.glyph_for_char(native(id), ch)
    }
    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.glyph_raster_bounds(&RenderGlyphParams {
            font_id: native(params.font_id),
            ..*params
        })
    }
    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.rasterize_glyph(
            &RenderGlyphParams {
                font_id: native(params.font_id),
                ..*params
            },
            bounds,
        )
    }
    fn recommended_rendering_mode(&self, id: FontId, size: Pixels) -> TextRenderingMode {
        self.0.recommended_rendering_mode(native(id), size)
    }
}

/// A line of a CRLF note keeps its carriage return. CoreText and DirectWrite
/// draw nothing for it. The shaper on Linux takes it for a letter, and shows
/// the box for a missing one when the font has no glyph for it.
#[cfg(any(target_os = "linux", target_os = "freebsd", test))]
fn without_line_end<'a>(
    text: &'a str,
    runs: &[FontRun],
) -> Option<(&'a str, SmallVec<[FontRun; 4]>)> {
    let shown = text.strip_suffix('\r')?;
    let mut left = shown.len();
    let runs = runs
        .iter()
        .map(|run| {
            let len = run.len.min(left);
            left -= len;
            FontRun { len, ..*run }
        })
        .filter(|run| run.len > 0)
        .collect();
    Some((shown, runs))
}

fn space_clusters(line: &mut LineLayout, text: &str, gap: Pixels) {
    let mut previous = None;
    let mut offset = px(0.);
    let bytes = text.as_bytes();
    for run in &mut line.runs {
        let mut glyphs = std::mem::take(&mut run.glyphs).into_vec();
        for glyph in &mut glyphs {
            // Avoid allocating a boundary table and searching it for every glyph
            // when most of a line is plain text with an occasional accent.
            let i = glyph.index;
            let cluster =
                if i == 0 || i >= bytes.len() || (bytes[i].is_ascii() && bytes[i - 1].is_ascii()) {
                    i
                } else {
                    let mut cursor = GraphemeCursor::new(i, bytes.len(), true);
                    if cursor.is_boundary(text, 0) == Ok(false) {
                        cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(i)
                    } else {
                        i
                    }
                };
            if previous.is_some_and(|last| last != cluster) {
                offset += gap;
            }
            glyph.position.x += offset;
            previous = Some(cluster);
        }
        run.glyphs = ShapedGlyphs::from_vec(glyphs);
    }
    // The editor measures a prefix in isolation. TextView uses the next
    // glyph's x in the full line. Include the final cluster's advance so
    // the two break at the same word, even at a fractional pixel boundary.
    if previous.is_some() {
        line.width += offset + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        point, px, space_clusters, without_line_end, FontId, FontRun, GlyphId, LineLayout,
        ShapedGlyph, ShapedRun,
    };

    #[test]
    fn a_carriage_return_is_not_shaped_as_a_letter() {
        let run = |len, id| FontRun {
            len,
            font_id: FontId(id),
        };
        let shown = |text, runs: &[FontRun]| {
            without_line_end(text, runs).map(|(text, runs)| (text, runs.to_vec()))
        };
        // The return can end a run of its own or the run of the last word.
        assert_eq!(
            shown("Blåbær\r", &[run(5, 1), run(4, 2)]),
            Some(("Blåbær", vec![run(5, 1), run(3, 2)]))
        );
        assert_eq!(
            shown("Blåbær\r", &[run(8, 1), run(1, 2)]),
            Some(("Blåbær", vec![run(8, 1)]))
        );
        assert_eq!(shown("\r", &[run(1, 1)]), Some(("", vec![])));
        assert_eq!(shown("Blåbær", &[run(8, 1)]), None);
    }

    #[test]
    fn writing_typography_wraps_measured_prefixes_at_the_same_x_as_rendered_words() {
        let line = |text: &str| {
            let mut line = LineLayout {
                font_size: px(22.),
                ascent: px(16.),
                descent: px(6.),
                width: px(10. * text.len() as f32),
                len: text.len(),
                runs: vec![ShapedRun {
                    font_id: FontId(1),
                    glyphs: (0..text.len())
                        .map(|index| ShapedGlyph {
                            id: GlyphId(0),
                            position: point(px(index as f32 * 10.), px(0.)),
                            index,
                            is_emoji: false,
                        })
                        .collect(),
                }],
            };
            space_clusters(&mut line, text, px(0.5));
            line
        };
        assert_eq!(line("bay. ").width, line("bay. The").x_for_index(5));
        assert_eq!(line("").width, px(0.));
    }

    #[test]
    fn writing_typography_keeps_combining_marks_and_byte_indices_intact() {
        let mut line = LineLayout {
            font_size: px(17.),
            ascent: px(12.),
            descent: px(5.),
            width: px(20.),
            len: 4,
            runs: vec![ShapedRun {
                font_id: FontId(1),
                glyphs: [0, 1, 3]
                    .into_iter()
                    .map(|index| ShapedGlyph {
                        id: GlyphId(0),
                        position: point(px(if index == 3 { 10. } else { 0. }), px(0.)),
                        index,
                        is_emoji: false,
                    })
                    .collect(),
            }],
        };
        space_clusters(&mut line, "e\u{301}x", px(1.5));
        assert_eq!(line.width, px(23.));
        assert_eq!(line.runs[0].glyphs[1].position.x, px(0.));
        assert_eq!(line.x_for_index(3), px(11.5));
        assert_eq!(line.index_for_x(px(12.)), Some(3));
    }
}
