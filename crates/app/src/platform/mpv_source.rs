//! Where libmpv is loaded from, in this order:
//!
//! 1. A `libmpv-2.dll` beside the program. Whoever puts one there has
//!    chosen their own build of mpv, which its licence lets them do.
//! 2. The copy the program carries, on builds that carry one. It is
//!    packed, and is unpacked to the app's data folder the first time a
//!    video is opened.
//! 3. The system's own libmpv.
//!
//! The library is loaded once and stays loaded. Loading it reads the
//! whole file, and the first time unpacks it, so it is done away from
//! the app's own thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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

/// What the end of a gzip file says of what is packed in it: its
/// checksum and its length (the low 32 bits of it).
fn trailer(packed: &[u8]) -> Option<(u32, u32)> {
    let end = packed.len().checked_sub(8)?;
    let word = |at: usize| Some(u32::from_le_bytes(packed.get(at..at + 4)?.try_into().ok()?));
    Some((word(end)?, word(end + 4)?))
}

/// Whether a file is the unpacked library: of its length, and with its
/// checksum. A copy cut short by a full disk or a crash is not, and
/// neither is one that was changed.
fn whole(file: &Path, sum: u32, length: u32) -> bool {
    use std::io::Read as _;
    if !std::fs::metadata(file).is_ok_and(|about| about.len() as u32 == length) {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(file) else {
        return false;
    };
    let mut hasher = crc32fast::Hasher::new();
    let mut piece = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut piece) {
            Ok(0) => return hasher.finalize() == sum,
            Ok(read) => hasher.update(&piece[..read]),
            Err(_) => return false,
        }
    }
}

/// Unpacks a packed library into `folder/<id>/<name>` and gives the
/// file. A copy that is already there, whole, is left as it is, and is
/// known by its checksum without anything being unpacked.
pub fn unpack(packed: &[u8], id: &str, name: &str, folder: &Path) -> Result<PathBuf, String> {
    use std::io::Read as _;
    let said = |what: &str, error: std::io::Error| format!("{what}: {error}");
    let home = folder.join(id);
    let file = home.join(name);
    if trailer(packed).is_some_and(|(sum, length)| whole(&file, sum, length)) {
        return Ok(file);
    }
    let mut library = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut library)
        .map_err(|error| said("the video library could not be unpacked", error))?;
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

/// Why something could not be had, and whether asking again in this run
/// of the program could go differently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub why: String,
    pub lasting: bool,
}

/// Something that is fetched once and kept. A failure that will last is
/// kept too. One that may pass (a full disk, say) is not: the next
/// asking tries again. Only one fetch runs at a time.
pub struct Kept<T> {
    had: OnceLock<T>,
    missing: OnceLock<String>,
    fetching: Mutex<()>,
}

impl<T: Clone> Kept<T> {
    pub const fn new() -> Self {
        Kept {
            had: OnceLock::new(),
            missing: OnceLock::new(),
            fetching: Mutex::new(()),
        }
    }

    /// What is known without fetching: the thing, or the lasting reason
    /// there is none. Nothing when it has yet to be fetched.
    pub fn known(&self) -> Option<Result<T, String>> {
        if let Some(had) = self.had.get() {
            return Some(Ok(had.clone()));
        }
        self.missing.get().map(|why| Err(why.clone()))
    }

    pub fn get(&self, fetch: impl FnOnce() -> Result<T, Failure>) -> Result<T, String> {
        if let Some(known) = self.known() {
            return known;
        }
        let _one = self.fetching.lock();
        // Another caller may have fetched it while this one waited.
        if let Some(known) = self.known() {
            return known;
        }
        match fetch() {
            Ok(had) => Ok(self.had.get_or_init(|| had).clone()),
            Err(failure) => {
                if failure.lasting {
                    let _ = self.missing.set(failure.why.clone());
                }
                Err(failure.why)
            }
        }
    }
}

impl<T: Clone> Default for Kept<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Finds and loads libmpv. `data` is the app's data folder.
fn find(data: &Path) -> Result<Arc<Library>, Failure> {
    // A library that is there and does not load will not load later.
    let load = |file: &Path| Library::load(file).map_err(|why| Failure { why, lasting: true });
    let beside = std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.join(file_name())));
    if let Some(beside) = beside.filter(|file| file.is_file()) {
        return load(&beside);
    }
    if carried() {
        // Unpacking can fail for want of room, which may pass.
        let file = unpack(CARRIED.0, CARRIED.1, file_name(), &data.join("mpv")).map_err(|why| {
            Failure {
                why,
                lasting: false,
            }
        })?;
        return Library::load(&file).map_err(|why| Failure {
            why,
            lasting: false,
        });
    }
    load(system_library())
}

static LIBRARY: Kept<Arc<Library>> = Kept::new();

/// libmpv, loaded at the first call. This can take a moment, and is not
/// for the app's own thread.
pub fn library(data: &Path) -> Result<Arc<Library>, String> {
    LIBRARY.get(|| find(data))
}

/// libmpv if it is loaded already, or the reason it never will be in
/// this run. Nothing when it has yet to be loaded. Takes no time.
pub fn known() -> Option<Result<Arc<Library>, String>> {
    LIBRARY.known()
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
    use crate::platform::mpv::{Options, Player, State};
    let played = (|| -> Result<String, String> {
        let library = find(folder).map_err(|failure| failure.why)?;
        let (told, fresh) = std::sync::mpsc::channel::<()>();
        let player = Player::open(
            library,
            clip,
            Options {
                largest: (320, 240),
                silent: true,
                paused: false,
                crop: None,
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
            match player.state() {
                State::Failed(why) => return Err(why),
                State::NoPicture => return Err("the clip has no video in it".to_owned()),
                State::Opening | State::Playing => {}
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

/// The flag that has the program read a still picture through the
/// library it carries and say how it went, with no window:
/// `--still-selftest <picture> <folder>`.
pub const STILL_TEST_FLAG: &str = "--still-selftest";

/// The picture and the folder of a still self test, when the program
/// was started for one.
pub fn still_test_from_args(args: &[std::ffi::OsString]) -> Option<(PathBuf, PathBuf)> {
    match args {
        [flag, picture, folder] if flag == STILL_TEST_FLAG => {
            Some((PathBuf::from(picture), PathBuf::from(folder)))
        }
        _ => None,
    }
}

/// Loads libmpv as the app would, reads the picture as the chat does,
/// and writes what happened to `still-selftest.txt` in the folder. True
/// when it was read.
pub fn still_test(picture: &Path, folder: &Path) -> bool {
    let read = find(folder)
        .map_err(|failure| failure.why)
        .and_then(|library| {
            crate::platform::mpv::still(
                library,
                picture,
                (640, 640),
                std::time::Duration::from_secs(30),
            )
        });
    let report = format!(
        "carried: {}
{}
",
        if carried() { "yes" } else { "no" },
        match &read {
            Ok(frame) => format!(
                "read: yes
size: {} by {}",
                frame.width, frame.height
            ),
            Err(why) => format!(
                "read: no
why: {why}"
            ),
        }
    );
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(folder.join("still-selftest.txt"), &report);
    eprint!("{report}");
    read.is_ok()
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
        // Of the right length and with other bytes in it: written again.
        std::fs::write(&file, vec![8u8; 50_000]).unwrap();
        unpack(&packed(&library), "abc123", "libmpv-2.dll", dir.path()).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), library);
        // Another copy of the library goes into a folder of its own.
        let other = unpack(&packed(&[9; 10]), "def456", "libmpv-2.dll", dir.path()).unwrap();
        assert_ne!(other, file);
        assert!(file.exists());
    }

    #[test]
    fn a_whole_copy_is_known_without_unpacking() {
        let dir = tempfile::tempdir().unwrap();
        let library = vec![7u8; 50_000];
        let mut packed = packed(&library);
        let file = unpack(&packed, "abc123", "libmpv-2.dll", dir.path()).unwrap();
        // What is packed is spoiled, all but its end. With the copy
        // there and whole, that is never looked at.
        let end = packed.len() - 8;
        packed[10..end].fill(0);
        assert_eq!(
            unpack(&packed, "abc123", "libmpv-2.dll", dir.path()),
            Ok(file.clone())
        );
        // Without the copy it has to be unpacked, and cannot be.
        std::fs::remove_file(&file).unwrap();
        assert!(unpack(&packed, "abc123", "libmpv-2.dll", dir.path()).is_err());
    }

    #[test]
    fn a_failure_that_may_pass_is_tried_again_and_a_lasting_one_is_not() {
        let fails = |lasting| {
            move || {
                Err(Failure {
                    why: "no".to_owned(),
                    lasting,
                })
            }
        };
        let kept = Kept::<u32>::new();
        assert_eq!(kept.known(), None);
        assert_eq!(kept.get(fails(false)), Err("no".to_owned()));
        assert_eq!(kept.known(), None);
        // Tried again, and had this time. From then on it is kept.
        assert_eq!(kept.get(|| Ok(5)), Ok(5));
        assert_eq!(kept.known(), Some(Ok(5)));
        assert_eq!(kept.get(|| panic!("fetched again")), Ok(5));
        // A lasting failure is the answer from then on.
        let kept = Kept::<u32>::new();
        assert_eq!(kept.get(fails(true)), Err("no".to_owned()));
        assert_eq!(kept.known(), Some(Err("no".to_owned())));
        assert_eq!(kept.get(|| panic!("fetched again")), Err("no".to_owned()));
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
