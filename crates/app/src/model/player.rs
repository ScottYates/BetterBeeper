//! The video player: which files it plays, what its keys do, and how it
//! writes a time. The playing itself is mpv's (`platform::mpv`).

/// The file endings that are played in the app's own player.
const PLAYED: [&str; 6] = ["mp4", "mov", "m4v", "webm", "mkv", "avi"];

/// Whether a click on this file plays it in the app's player. The name
/// is read the way Windows reads it: trailing dots and spaces do not
/// count.
pub fn played_here(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.trim_end_matches(['.', ' '])
        .rsplit_once('.')
        .is_some_and(|(_, ending)| PLAYED.contains(&ending.to_ascii_lowercase().as_str()))
}

/// What a key does in the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Close,
    PlayPause,
    /// Forward or back by so many seconds.
    Seek(f64),
    /// Louder or quieter by so much, of a hundred.
    Volume(f64),
    Mute,
    FullScreen,
    /// Faster, or slower.
    Speed(bool),
}

/// The speeds the player offers. 1 is the usual one.
pub const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
pub const SPEED_TIP: &str = "Playback speed ([ and ])";

/// The next speed up or down the ladder from `now`. It stays at the
/// ends.
pub fn speed_step(now: f64, faster: bool) -> f64 {
    let found = if faster {
        SPEEDS.iter().copied().find(|speed| *speed > now + 0.001)
    } else {
        SPEEDS
            .iter()
            .rev()
            .copied()
            .find(|speed| *speed < now - 0.001)
    };
    found.unwrap_or(if faster {
        SPEEDS[SPEEDS.len() - 1]
    } else {
        SPEEDS[0]
    })
}

/// The speed a press of the button goes to: the next faster one, and
/// from the fastest back to the usual one.
pub fn speed_next(now: f64) -> f64 {
    if now + 0.001 >= SPEEDS[SPEEDS.len() - 1] {
        1.0
    } else {
        speed_step(now, true)
    }
}

/// What the button says: the speed and a times sign.
pub fn speed_label(speed: f64) -> String {
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}\u{00D7}")
}

pub const SEEK_STEP: f64 = 5.0;
pub const VOLUME_STEP: f64 = 10.0;

pub fn key(name: &str) -> Option<Key> {
    Some(match name {
        "escape" => Key::Close,
        "space" | "k" => Key::PlayPause,
        "left" => Key::Seek(-SEEK_STEP),
        "right" => Key::Seek(SEEK_STEP),
        "up" => Key::Volume(VOLUME_STEP),
        "down" => Key::Volume(-VOLUME_STEP),
        "m" => Key::Mute,
        "]" => Key::Speed(true),
        "[" => Key::Speed(false),
        "f" | "f11" => Key::FullScreen,
        _ => return None,
    })
}

/// A time as the player writes it: minutes and seconds, with hours when
/// there are any.
pub fn clock(seconds: f64) -> String {
    let whole = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    let (hours, minutes, seconds) = (whole / 3600, whole / 60 % 60, whole % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Where in the file it is and how long the file is, as the bar says it.
pub fn times(position: f64, duration: Option<f64>) -> String {
    match duration {
        Some(duration) => format!("{} / {}", clock(position.min(duration)), clock(duration)),
        None => clock(position),
    }
}

/// How much of the bar is filled, from 0 to 1.
pub fn played_share(position: f64, duration: Option<f64>) -> f32 {
    match duration {
        Some(duration) if duration > 0.0 => (position / duration).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

/// The place in the file a press on the bar asks for: `at` is how far
/// along the bar the press was, from 0 to 1.
pub fn place_at(at: f32, duration: Option<f64>) -> Option<f64> {
    duration.map(|duration| f64::from(at.clamp(0.0, 1.0)) * duration)
}

/// Where a picture of `picture` dots goes on a stage of `stage` dots: as
/// large as fits, in its own shape, in the middle. Left, top, width and
/// height.
pub fn fitted(picture: (u32, u32), stage: (f32, f32)) -> (f32, f32, f32, f32) {
    let (pw, ph) = (picture.0.max(1) as f32, picture.1.max(1) as f32);
    let scale = (stage.0 / pw).min(stage.1 / ph).max(0.0);
    let (w, h) = (pw * scale, ph * scale);
    ((stage.0 - w) / 2.0, (stage.1 - h) / 2.0, w, h)
}

pub const PLAY_GLYPH: &str = "\u{25B6}";
pub const PAUSE_GLYPH: &str = "\u{23F8}";
pub const AGAIN_GLYPH: &str = "\u{21BB}";
pub const SOUND_GLYPH: &str = "\u{1F50A}";
pub const MUTED_GLYPH: &str = "\u{1F507}";
pub const LOADING_TEXT: &str = "Opening\u{2026}";
/// The setting the player's place is kept under.
pub const PLACE_KEY: &str = "playerBounds";
/// The smallest the player's window gets.
pub const MIN_SIZE: (i32, i32) = (320, 220);

/// What stands where the picture would be when the file has none.
pub const SOUND_ONLY_TEXT: &str = "This file has sound and no picture.";

/// What is said when the file cannot be played here.
pub fn failed_text(why: &str) -> String {
    format!("This video cannot be played here: {why}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn videos_are_played_here_and_nothing_else_is() {
        for name in ["clip.mp4", "CLIP.MOV", "a.b.webm", "film.mkv.", "old.avi "] {
            assert!(played_here(Path::new(name)), "{name}");
        }
        for name in [
            "photo.png",
            "voice.ogg",
            "mp4",
            "clip.mp4.exe",
            "notes.txt",
            "",
        ] {
            assert!(!played_here(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn the_keys_of_the_player() {
        assert_eq!(key("space"), Some(Key::PlayPause));
        assert_eq!(key("left"), Some(Key::Seek(-5.0)));
        assert_eq!(key("right"), Some(Key::Seek(5.0)));
        assert_eq!(key("up"), Some(Key::Volume(10.0)));
        assert_eq!(key("m"), Some(Key::Mute));
        assert_eq!(key("f"), Some(Key::FullScreen));
        assert_eq!(key("escape"), Some(Key::Close));
        assert_eq!(key("x"), None);
        assert_eq!(key("]"), Some(Key::Speed(true)));
        assert_eq!(key("["), Some(Key::Speed(false)));
    }

    #[test]
    fn the_speeds_go_up_and_down_a_fixed_ladder() {
        assert_eq!(speed_step(1.0, true), 1.25);
        assert_eq!(speed_step(1.25, true), 1.5);
        assert_eq!(speed_step(2.0, true), 2.0);
        assert_eq!(speed_step(1.0, false), 0.75);
        assert_eq!(speed_step(0.5, false), 0.5);
        // A speed that is on no rung goes to the nearest one that way.
        assert_eq!(speed_step(1.1, true), 1.25);
        assert_eq!(speed_step(1.1, false), 1.0);
        // The button goes round: after the fastest comes the usual one.
        assert_eq!(speed_next(1.0), 1.25);
        assert_eq!(speed_next(2.0), 1.0);
        assert_eq!(speed_next(0.5), 0.75);
        assert_eq!(speed_label(1.0), "1\u{00D7}");
        assert_eq!(speed_label(1.25), "1.25\u{00D7}");
        assert_eq!(speed_label(0.5), "0.5\u{00D7}");
    }

    #[test]
    fn times_are_written_in_minutes_and_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(-4.0), "0:00");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(times(12.0, Some(90.0)), "0:12 / 1:30");
        // A place past the end is written as the end.
        assert_eq!(times(95.0, Some(90.0)), "1:30 / 1:30");
        assert_eq!(times(12.0, None), "0:12");
    }

    #[test]
    fn the_bar_fills_with_the_time_and_a_press_on_it_is_a_place() {
        assert_eq!(played_share(45.0, Some(90.0)), 0.5);
        assert_eq!(played_share(100.0, Some(90.0)), 1.0);
        assert_eq!(played_share(5.0, None), 0.0);
        assert_eq!(place_at(0.25, Some(80.0)), Some(20.0));
        assert_eq!(place_at(1.7, Some(80.0)), Some(80.0));
        assert_eq!(place_at(0.5, None), None);
    }

    #[test]
    fn the_picture_fits_the_stage_in_its_own_shape() {
        assert_eq!(fitted((160, 120), (800.0, 600.0)), (0.0, 0.0, 800.0, 600.0));
        // Bars at the sides of a wide stage, above and below on a tall one.
        assert_eq!(
            fitted((100, 100), (300.0, 200.0)),
            (50.0, 0.0, 200.0, 200.0)
        );
        assert_eq!(
            fitted((200, 100), (200.0, 300.0)),
            (0.0, 100.0, 200.0, 100.0)
        );
    }
}
