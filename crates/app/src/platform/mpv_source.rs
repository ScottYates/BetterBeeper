//! Where libmpv is loaded from, in this order:
//!
//! 1. A `libmpv-2.dll` beside the program. Whoever puts one there has
//!    chosen their own build of mpv, which its licence lets them do.
//! 2. The copy the program carries, on builds that carry one. It is
//!    packed, and is unpacked to the app's data folder the first time a
//!    video is opened.
//! 3. The system's own libmpv.
//!
//! The library is loaded once and stays loaded.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::platform::mpv::{Library, system_library};

/// The copy of libmpv the program carries, packed with gzip, and a name
/// for this very copy. Both are empty on a build that carries none.
#[cfg(bb_mpv_embedded)]
const CARRIED: (&[u8], &str) = (
    include_bytes!(concat!(env!("OUT_DIR"), "/libmpv.gz")),
    env!("BB_MPV_ID"),
);
#[cfg(not(bb_mpv_embedded))]
const CARRIED: (&[u8], &str) = (&[], "");

/// Whether this build carries its own libmpv.
pub fn carried() -> bool {
    !CARRIED.0.is_empty()
}

/// The file name of the library on this system.
fn file_name() -> &'static str {
    system_library().to_str().unwrap_or("libmpv-2.dll")
}

/// Unpacks a packed library into `folder/<id>/<name>` and gives the
/// file. A copy that is already there, whole, is left as it is.
pub fn unpack(packed: &[u8], id: &str, name: &str, folder: &Path) -> Result<PathBuf, String> {
    use std::io::Read as _;
    let said = |what: &str, error: std::io::Error| format!("{what}: {error}");
    let home = folder.join(id);
    let file = home.join(name);
    let mut library = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut library)
        .map_err(|error| said("the video library could not be unpacked", error))?;
    // The size is the check: a copy cut short by a full disk or a crash
    // is written again.
    if std::fs::metadata(&file).is_ok_and(|about| about.len() == library.len() as u64) {
        return Ok(file);
    }
    std::fs::create_dir_all(&home)
        .map_err(|error| said("the folder for the video library could not be made", error))?;
    // Written under another name first, so that a half-written file is
    // never taken for the library.
    let part = home.join(format!("{name}.{}.part", std::process::id()));
    std::fs::write(&part, &library)
        .and_then(|()| std::fs::rename(&part, &file))
        .map_err(|error| {
            let _ = std::fs::remove_file(&part);
            said("the video library could not be written", error)
        })?;
    Ok(file)
}

/// Finds and loads libmpv. `data` is the app's data folder.
fn find(data: &Path) -> Result<Arc<Library>, String> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.join(file_name())));
    if let Some(beside) = beside.filter(|file| file.is_file()) {
        return Library::load(&beside);
    }
    if carried() {
        let file = unpack(CARRIED.0, CARRIED.1, file_name(), &data.join("mpv"))?;
        return Library::load(&file);
    }
    Library::load(system_library())
}

/// libmpv, loaded at the first call. A failure is remembered: the same
/// answer comes back without another try.
pub fn library(data: &Path) -> Result<Arc<Library>, String> {
    static LOADED: OnceLock<Result<Arc<Library>, String>> = OnceLock::new();
    LOADED.get_or_init(|| find(data)).clone()
}

/// The flag that has the program play a clip and say how it went, with
/// no window: `--video-selftest <clip> <folder>`. The release build is
/// run with it before it is published.
pub const SELF_TEST_FLAG: &str = "--video-selftest";

/// What the self test is asked to do, when the program was started for
/// it: the clip, and the folder for the unpacked library and the report.
pub fn self_test_from_args(args: &[std::ffi::OsString]) -> Option<(PathBuf, PathBuf)> {
    match args {
        [flag, clip, folder] if flag == SELF_TEST_FLAG => {
            Some((PathBuf::from(clip), PathBuf::from(folder)))
        }
        _ => None,
    }
}

/// Loads libmpv as the app would, plays the clip without sound until a
/// few pictures have come, and writes what happened to
/// `video-selftest.txt` in the folder. True when it played.
pub fn self_test(clip: &Path, folder: &Path) -> bool {
    use crate::platform::mpv::{Options, Player};
    let played = (|| -> Result<String, String> {
        let library = find(folder)?;
        let (told, fresh) = std::sync::mpsc::channel::<()>();
        let player = Player::open(
            library,
            clip,
            Options {
                largest: (320, 240),
                silent: true,
                paused: false,
            },
            move || {
                let _ = told.send(());
            },
        )?;
        let mut seen = 0;
        let mut size = (0, 0);
        let started = std::time::Instant::now();
        while seen < 3 {
            if started.elapsed() > std::time::Duration::from_secs(60)
                || fresh
                    .recv_timeout(std::time::Duration::from_secs(30))
                    .is_err()
            {
                return Err(format!("only {seen} pictures came"));
            }
            if let Some(frame) = player.take_frame() {
                size = (frame.width, frame.height);
                seen += 1;
            }
        }
        let length = player.duration().unwrap_or(0.0);
        Ok(format!(
            "pictures: {seen} of {} by {}\nlength: {length:.1} s",
            size.0, size.1
        ))
    })();
    let report = format!(
        "carried: {}\n{}\n",
        if carried() { "yes" } else { "no" },
        match &played {
            Ok(what) => format!("played: yes\n{what}"),
            Err(why) => format!("played: no\nwhy: {why}"),
        }
    );
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(folder.join("video-selftest.txt"), &report);
    eprint!("{report}");
    played.is_ok()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn packed(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn the_carried_library_is_unpacked_once_and_repaired_when_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let library = vec![7u8; 50_000];
        let file = unpack(&packed(&library), "abc123", "libmpv-2.dll", dir.path()).unwrap();
        assert_eq!(file, dir.path().join("abc123").join("libmpv-2.dll"));
        assert_eq!(std::fs::read(&file).unwrap(), library);
        // No half-written file is left beside it.
        assert_eq!(
            std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
            1
        );
        // There already: left as it is.
        let written = std::fs::metadata(&file).unwrap().modified().unwrap();
        unpack(&packed(&library), "abc123", "libmpv-2.dll", dir.path()).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            written
        );
        // Cut short: written again.
        std::fs::write(&file, [1, 2, 3]).unwrap();
        unpack(&packed(&library), "abc123", "libmpv-2.dll", dir.path()).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), library);
        // Another copy of the library goes into a folder of its own.
        let other = unpack(&packed(&[9; 10]), "def456", "libmpv-2.dll", dir.path()).unwrap();
        assert_ne!(other, file);
        assert!(file.exists());
    }

    #[test]
    fn bytes_that_are_not_packed_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let refused = unpack(b"not gzip at all", "x", "libmpv-2.dll", dir.path());
        assert!(refused.is_err_and(|why| why.contains("could not be unpacked")));
        assert!(!dir.path().join("x").exists());
    }

    #[test]
    fn the_self_test_is_asked_for_by_its_flag_and_reports_to_a_file() {
        let args = |list: &[&str]| -> Vec<std::ffi::OsString> {
            list.iter().map(std::ffi::OsString::from).collect()
        };
        assert_eq!(
            self_test_from_args(&args(&["--video-selftest", "clip.mp4", "out"])),
            Some((PathBuf::from("clip.mp4"), PathBuf::from("out")))
        );
        assert_eq!(
            self_test_from_args(&args(&["--video-selftest", "clip.mp4"])),
            None
        );
        assert_eq!(self_test_from_args(&args(&["clip.mp4"])), None);
        assert_eq!(self_test_from_args(&[]), None);
        // Run for real: it plays where libmpv is installed, and says why
        // not where it is not. Either way the report is written.
        let dir = tempfile::tempdir().unwrap();
        let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/testdata/clip.mp4");
        let played = self_test(&clip, dir.path());
        let report = std::fs::read_to_string(dir.path().join("video-selftest.txt")).unwrap();
        assert!(report.starts_with("carried: no\n"), "{report}");
        if played {
            assert!(
                report.contains("played: yes\npictures: 3 of 160 by 120"),
                "{report}"
            );
        } else {
            assert!(report.contains("played: no\nwhy: "), "{report}");
        }
    }

    #[test]
    fn a_build_without_its_own_library_says_so() {
        // The test build carries none.
        assert!(!carried());
    }
}
