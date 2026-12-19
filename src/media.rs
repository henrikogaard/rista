//! Sound and film from a note. `![[tide.mp3]]` plays where it is written,
//! and a film opens in the system's player.
use crate::accessibility::IconButtonExt as _;
use crate::settings::Language;
use crate::workspace_design::TypeScale as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Audio,
    Video,
}

/// What a file name says the file holds, by its extension.
pub(crate) fn kind(name: &str) -> Option<Kind> {
    let (_, extension) = name.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "mp3" | "m4a" | "wav" | "aac" | "aiff" | "aif" | "flac" | "ogg" | "oga" | "opus"
        | "3gp" | "caf" => Some(Kind::Audio),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "ogv" | "avi" => Some(Kind::Video),
        _ => None,
    }
}

/// `83.4` seconds as `1:23`.
fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

#[cfg(target_os = "macos")]
mod sound {
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSString;
    use std::path::Path;

    /// AppKit's own player. It reads what Core Audio reads, and belongs to
    /// the main thread like every view.
    pub(super) struct Sound(Retained<AnyObject>);

    impl Sound {
        pub(super) fn open(path: &Path) -> Option<Self> {
            let path = NSString::from_str(path.to_str()?);
            let url: Option<Retained<AnyObject>> =
                unsafe { msg_send![AnyClass::get(c"NSURL")?, fileURLWithPath: &*path] };
            let url = url?;
            let allocated: *mut AnyObject = unsafe { msg_send![AnyClass::get(c"NSSound")?, alloc] };
            if allocated.is_null() {
                return None;
            }
            let sound: *mut AnyObject =
                unsafe { msg_send![allocated, initWithContentsOfURL: &*url, byReference: true] };
            unsafe { Retained::from_raw(sound) }.map(Self)
        }

        /// Go on from where the sound was paused, or start it.
        pub(super) fn play(&self) -> bool {
            let resumed: bool = unsafe { msg_send![&*self.0, resume] };
            resumed || unsafe { msg_send![&*self.0, play] }
        }

        pub(super) fn pause(&self) {
            let _: bool = unsafe { msg_send![&*self.0, pause] };
        }

        pub(super) fn sounding(&self) -> bool {
            unsafe { msg_send![&*self.0, isPlaying] }
        }

        pub(super) fn length(&self) -> f64 {
            unsafe { msg_send![&*self.0, duration] }
        }

        pub(super) fn at(&self) -> f64 {
            unsafe { msg_send![&*self.0, currentTime] }
        }
    }

    impl Drop for Sound {
        fn drop(&mut self) {
            let _: bool = unsafe { msg_send![&*self.0, stop] };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sound {
    use std::path::Path;

    /// No player is built in on this system. The file opens in its own app.
    pub(super) struct Sound;

    impl Sound {
        pub(super) fn open(_: &Path) -> Option<Self> {
            None
        }

        pub(super) fn play(&self) -> bool {
            false
        }

        pub(super) fn pause(&self) {}

        pub(super) fn sounding(&self) -> bool {
            false
        }

        pub(super) fn length(&self) -> f64 {
            0.
        }

        pub(super) fn at(&self) -> f64 {
            0.
        }
    }
}

/// One sound file and how far it has played.
pub(crate) struct Player {
    path: PathBuf,
    language: Language,
    /// Opened when it is first played.
    sound: Option<sound::Sound>,
    /// The file could not be opened as sound here.
    failed: bool,
    playing: bool,
    at: f64,
    length: f64,
    watch: Option<Task<()>>,
}

/// The players of the sounds notes have shown, by file. A sound written in
/// two notes is one sound, so it never plays over itself.
#[derive(Default)]
struct Players(HashMap<PathBuf, Entity<Player>>);

impl Global for Players {}

/// The player for the sound at `path`.
pub(crate) fn player(path: &Path, language: Language, cx: &mut App) -> Entity<Player> {
    if let Some(player) = cx.default_global::<Players>().0.get(path).cloned() {
        if player.read(cx).language != language {
            player.update(cx, |player, cx| {
                player.language = language;
                cx.notify();
            });
        }
        return player;
    }
    let player = cx.new(|_| Player {
        path: path.to_owned(),
        language,
        sound: None,
        failed: false,
        playing: false,
        at: 0.,
        length: 0.,
        watch: None,
    });
    if cx.default_global::<Players>().0.len() >= 64 {
        // Sounds that are not playing are opened again when asked for.
        let mut players = std::mem::take(&mut cx.default_global::<Players>().0);
        players.retain(|_, player| player.read(cx).playing);
        cx.default_global::<Players>().0 = players;
    }
    cx.default_global::<Players>()
        .0
        .insert(path.to_owned(), player.clone());
    player
}

impl Player {
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.sound.is_none() && !self.failed {
            self.sound = sound::Sound::open(&self.path);
            self.failed = self.sound.is_none();
        }
        let Some(sound) = &self.sound else {
            cx.notify();
            return;
        };
        if self.playing {
            sound.pause();
            self.playing = false;
            self.watch = None;
        } else if sound.play() {
            self.playing = true;
            self.length = sound.length();
            self.watch = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| loop {
                smol::Timer::after(Duration::from_millis(250)).await;
                let playing = this.update(&mut *cx, |player, cx| {
                    player.follow();
                    cx.notify();
                    player.playing
                });
                if !matches!(playing, Ok(true)) {
                    break;
                }
            }));
        } else {
            self.failed = true;
        }
        cx.notify();
    }

    /// Read how far the sound has come, and notice that it has ended.
    fn follow(&mut self) {
        let Some(sound) = &self.sound else {
            return;
        };
        if sound.sounding() {
            self.at = sound.at();
        } else {
            self.playing = false;
            self.at = 0.;
        }
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.language;
        let theme = cx.theme();
        let (muted, border, track, fill) = (
            theme.muted_foreground,
            theme.border,
            theme.muted,
            theme.primary,
        );
        let name = self
            .path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let played = if self.length > 0. {
            (self.at / self.length).clamp(0., 1.) as f32
        } else {
            0.
        };
        let time = match (self.failed, self.length > 0.) {
            (true, _) => l
                .text(
                    "Cannot be played here. Open it in its own app.",
                    "Kan ikke spilles her. Åpne den i sin egen app.",
                )
                .to_owned(),
            (false, true) => format!("{} / {}", clock(self.at), clock(self.length)),
            (false, false) => String::new(),
        };
        let action = match (self.failed, self.playing) {
            (true, _) => l.text("Open in default app", "Åpne i standardappen"),
            (false, true) => l.text("Pause", "Pause"),
            (false, false) => l.text("Play", "Spill av"),
        };
        let icon = match (self.failed, self.playing) {
            (true, _) => assets::IconName::ExternalLink,
            (false, true) => assets::IconName::Pause,
            (false, false) => assets::IconName::Play,
        };
        h_flex()
            .w_full()
            .max_w(px(520.))
            .my_2()
            .px_2()
            .py_1p5()
            .gap_2()
            .items_center()
            .border_1()
            .border_color(border)
            .rounded(theme.radius)
            .bg(theme.group_box)
            .child(
                Button::new("play")
                    .xsmall()
                    .ghost()
                    .icon(icon)
                    .named_icon(format!("{action} · {name}"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        // In Live the row would take the click to edit the line.
                        cx.stop_propagation();
                        if this.failed {
                            cx.open_with_system(crate::native_path::desktop(&this.path));
                        } else {
                            this.toggle(cx);
                        }
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .justify_between()
                            .child(div().min_w_0().truncate().text_label().child(name))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_caption()
                                    .text_color(muted)
                                    .child(time),
                            ),
                    )
                    .when(!self.failed, |column| {
                        column.child(
                            div().w_full().h(px(3.)).rounded(px(1.5)).bg(track).child(
                                div().h_full().w(relative(played)).rounded(px(1.5)).bg(fill),
                            ),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    // Named, not `*`: the GPUI glob brings a `test` macro of its own.
    use super::{clock, kind, Kind};

    #[test]
    fn a_file_name_says_whether_it_is_sound_or_film() {
        for (name, expected) in [
            ("tide.mp3", Some(Kind::Audio)),
            ("Logbook/Harbour.M4A", Some(Kind::Audio)),
            ("gulls.flac", Some(Kind::Audio)),
            ("crossing.mov", Some(Kind::Video)),
            ("crossing.final.MP4", Some(Kind::Video)),
            ("chart.png", None),
            ("Board.canvas", None),
            ("mp3", None),
        ] {
            assert_eq!(kind(name), expected, "{name}");
        }
        assert_eq!(clock(0.4), "0:00");
        assert_eq!(clock(83.9), "1:23");
        assert_eq!(clock(3723.), "1:02:03");
    }

    /// The player is reached by name at run time, so a wrong name or a wrong
    /// type would only show when a sound is played.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_player_reads_a_sound_and_tells_its_length() {
        use super::sound;
        // One second of silence: 8 kHz, one channel, eight bits.
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + 8000).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.resize(wav.len() + 8000, 128);
        let dir = std::env::temp_dir().join(format!("rista-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("silence.wav");
        std::fs::write(&path, wav).unwrap();

        let sound = sound::Sound::open(&path).expect("a WAV file opens");
        assert!((sound.length() - 1.).abs() < 0.05, "{}", sound.length());
        assert!(!sound.sounding());
        assert_eq!(sound.at(), 0.);
        sound.pause();
        drop(sound);
        assert!(sound::Sound::open(&dir.join("missing.wav")).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
