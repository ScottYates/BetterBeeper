//! Putting a downloaded update in place.
//!
//! The app cannot replace its own program while it runs. It starts a copy
//! of itself as a helper, hands it a `Handover`, and quits. The helper
//! waits until the program's file is free, runs the installer (installed
//! copy) or swaps the program file (portable copy), writes down how it
//! went, and starts the app again. The app reads that note when it starts.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::update::Copy;

/// The first argument of a helper run.
pub const FLAG: &str = "--apply-update";
/// The argument the helper starts the app with afterwards. The app
/// then knows that the copy it may still find running is the one that
/// is ending for the update, and waits for it to go.
pub const AFTER_FLAG: &str = "--after-update";
/// How long the helper waits for the app to be gone.
pub const WAIT: Duration = Duration::from_secs(60);

/// What the helper is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handover {
    pub copy: Copy,
    /// The downloaded installer or program.
    pub file: PathBuf,
    /// The program to replace and to start again.
    pub target: PathBuf,
    /// Where to write how it went.
    pub result: PathBuf,
}

impl Handover {
    pub fn to_args(&self) -> Vec<OsString> {
        let copy = match self.copy {
            Copy::Installed => "installed",
            Copy::Portable => "portable",
        };
        vec![
            FLAG.into(),
            copy.into(),
            self.file.clone().into(),
            self.target.clone().into(),
            self.result.clone().into(),
        ]
    }

    /// Reads the arguments of a helper run, without the program's name.
    /// Anything that is not exactly a handover is not one.
    pub fn from_args(args: &[OsString]) -> Option<Handover> {
        let [flag, copy, file, target, result] = args else {
            return None;
        };
        if flag != FLAG {
            return None;
        }
        let copy = match copy.to_str()? {
            "installed" => Copy::Installed,
            "portable" => Copy::Portable,
            _ => return None,
        };
        let path = |arg: &OsString| {
            let path = PathBuf::from(arg);
            path.is_absolute().then_some(path)
        };
        Some(Handover {
            copy,
            file: path(file)?,
            target: path(target)?,
            result: path(result)?,
        })
    }
}

/// What the helper does to the machine. Tests put their own in its place.
pub trait Machine {
    /// Waits until the program's file can be written.
    fn wait_until_free(&self, target: &Path) -> Wait;
    /// Runs the installer without showing it, to install into `dir`, and
    /// gives its exit code.
    fn run_installer(&self, file: &Path, dir: &Path) -> io::Result<Option<i32>>;
    fn start(&self, target: &Path) -> io::Result<()>;
}

/// What waiting for the program's file came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    Free,
    /// The app was still running when the wait was over.
    Running,
    /// The file cannot be written for another reason, such as a folder
    /// this user may not change.
    Blocked(String),
}

/// How an update went. The codes are written to the result file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub detail: String,
}

pub const INSTALLED: i32 = 0;
pub const NOT_INSTALLED: i32 = 1;
pub const STILL_RUNNING: i32 = 2;
pub const NOT_INSTALLED_NOT_STARTED: i32 = 3;
pub const NOT_STARTED: i32 = 4;

impl Outcome {
    pub fn ok(&self) -> bool {
        self.code == INSTALLED
    }

    /// What to tell the user.
    pub fn message(&self) -> String {
        let said = match self.code {
            INSTALLED => "The update is installed.",
            NOT_INSTALLED => "The update was not installed.",
            STILL_RUNNING => "The update was not installed: Better Beeper Rust was still running.",
            NOT_INSTALLED_NOT_STARTED => {
                "The update was not installed and Better Beeper Rust could not be started again."
            }
            NOT_STARTED => {
                "The update is installed, but Better Beeper Rust could not be started again."
            }
            _ => "The last update did not install.",
        };
        if self.detail.is_empty() {
            said.to_owned()
        } else {
            format!("{said} {}", self.detail)
        }
    }
}

fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

fn beside(target: &Path, ending: &str) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(ending);
    target.with_file_name(name)
}

/// Swaps the program file for the new one. The old one is put back when
/// the new one cannot be written.
fn swap(file: &Path, target: &Path) -> Result<(), String> {
    // The new program is written beside the old one first, so that the
    // old one is only moved once the new one is whole.
    let new = beside(target, ".new");
    let old = beside(target, ".old");
    let _ = std::fs::remove_file(&new);
    let _ = std::fs::remove_file(&old);
    if let Err(err) = std::fs::copy(file, &new) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("The new program could not be written: {err}."));
    }
    let had = target.exists();
    if had && let Err(err) = std::fs::rename(target, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("The program could not be moved aside: {err}."));
    }
    if let Err(err) = std::fs::rename(&new, target) {
        if had {
            let _ = std::fs::rename(&old, target);
        }
        let _ = std::fs::remove_file(&new);
        return Err(format!("The new program could not be put in place: {err}."));
    }
    let _ = std::fs::remove_file(&old);
    Ok(())
}

fn install(handover: &Handover, machine: &dyn Machine) -> Result<(), String> {
    match handover.copy {
        Copy::Portable => swap(&handover.file, &handover.target),
        Copy::Installed => {
            let before = stamp(&handover.target);
            let dir = handover.target.parent().unwrap_or(Path::new(""));
            match machine.run_installer(&handover.file, dir) {
                Err(err) => Err(format!("The installer could not be started: {err}.")),
                Ok(Some(0)) if stamp(&handover.target) != before => Ok(()),
                Ok(Some(0)) => Err("The installer ended without replacing the program.".to_owned()),
                Ok(Some(code)) => Err(format!("The installer ended with code {code}.")),
                Ok(None) => Err("The installer was stopped.".to_owned()),
            }
        }
    }
}

/// Does the update, writes the result file and starts the app again.
pub fn apply(handover: &Handover, machine: &dyn Machine) -> Outcome {
    let note = |outcome: &Outcome| {
        let _ = std::fs::write(
            &handover.result,
            format!("{}\t{}", outcome.code, outcome.detail),
        );
    };
    let installed = match machine.wait_until_free(&handover.target) {
        Wait::Running => {
            // The app is still there, so there is nothing to start.
            let outcome = Outcome {
                code: STILL_RUNNING,
                detail: String::new(),
            };
            let _ = std::fs::remove_file(&handover.file);
            note(&outcome);
            return outcome;
        }
        Wait::Blocked(why) => Err(format!(
            "The program cannot be replaced where it is: {why}."
        )),
        Wait::Free => install(handover, machine),
    };
    let _ = std::fs::remove_file(&handover.file);
    // The note is written before the app starts, which reads it at once.
    let mut outcome = match installed {
        Ok(()) => Outcome {
            code: INSTALLED,
            detail: String::new(),
        },
        Err(why) => Outcome {
            code: NOT_INSTALLED,
            detail: why,
        },
    };
    note(&outcome);
    if let Err(err) = machine.start(&handover.target) {
        outcome = if outcome.ok() {
            Outcome {
                code: NOT_STARTED,
                detail: format!("{err}."),
            }
        } else {
            Outcome {
                code: NOT_INSTALLED_NOT_STARTED,
                detail: outcome.detail,
            }
        };
        note(&outcome);
    }
    outcome
}

/// Reads how the last update went and removes the note. `None` when no
/// update ran since the last start.
pub fn take_result(path: &Path) -> Option<Outcome> {
    let raw = std::fs::read_to_string(path).ok()?;
    let _ = std::fs::remove_file(path);
    let (code, detail) = raw.trim().split_once('\t').unwrap_or((raw.trim(), ""));
    Some(Outcome {
        // A note that cannot be read still says an update was tried.
        code: code.trim().parse().unwrap_or(-1),
        detail: detail.trim().to_owned(),
    })
}

/// The machine the helper really runs on.
pub struct ThisMachine;

impl Machine for ThisMachine {
    fn wait_until_free(&self, target: &Path) -> Wait {
        /// What Windows answers while another program has the file open,
        /// as it has while the app runs.
        const IN_USE: i32 = 32;
        let until = Instant::now() + WAIT;
        loop {
            if !target.exists() {
                return Wait::Free;
            }
            match std::fs::OpenOptions::new().write(true).open(target) {
                Ok(_) => return Wait::Free,
                Err(err) if cfg!(windows) && err.raw_os_error() == Some(IN_USE) => {}
                Err(err) => return Wait::Blocked(err.to_string()),
            }
            if Instant::now() >= until {
                return Wait::Running;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn run_installer(&self, file: &Path, dir: &Path) -> io::Result<Option<i32>> {
        let mut installer = std::process::Command::new(file);
        installer.arg("/S");
        // Into the folder this copy is in, wherever the last install
        // went. NSIS wants the folder last and without quotes.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            installer.raw_arg(format!("/D={}", dir.display()));
        }
        #[cfg(not(windows))]
        let _ = dir;
        Ok(installer.status()?.code())
    }

    fn start(&self, target: &Path) -> io::Result<()> {
        std::process::Command::new(target)
            .arg(AFTER_FLAG)
            .spawn()
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A machine that does what the test says and notes what was asked.
    struct Fake {
        free: Wait,
        /// Where the note is expected to be when the app is started.
        note: PathBuf,
        note_at_start: RefCell<Option<String>>,
        /// What the installer exits with, and whether it replaces the
        /// program.
        installer: io::Result<Option<i32>>,
        replaces: bool,
        starts: bool,
        target: PathBuf,
        did: RefCell<Vec<String>>,
    }

    impl Machine for Fake {
        fn wait_until_free(&self, _: &Path) -> Wait {
            self.did.borrow_mut().push("wait".to_owned());
            self.free.clone()
        }
        fn run_installer(&self, file: &Path, dir: &Path) -> io::Result<Option<i32>> {
            assert_eq!(Some(dir), self.target.parent());
            self.did.borrow_mut().push(format!(
                "install {}",
                file.file_name().unwrap().to_string_lossy()
            ));
            if self.replaces {
                std::fs::write(&self.target, b"new program from the installer").unwrap();
            }
            match &self.installer {
                Ok(code) => Ok(*code),
                Err(err) => Err(io::Error::new(err.kind(), err.to_string())),
            }
        }
        fn start(&self, target: &Path) -> io::Result<()> {
            self.did.borrow_mut().push(format!(
                "start {}",
                target.file_name().unwrap().to_string_lossy()
            ));
            *self.note_at_start.borrow_mut() = std::fs::read_to_string(&self.note).ok();
            if self.starts {
                Ok(())
            } else {
                Err(io::Error::other("no such program"))
            }
        }
    }

    struct Set {
        _dir: tempfile::TempDir,
        handover: Handover,
    }

    fn set(copy: Copy) -> Set {
        let dir = tempfile::tempdir().unwrap();
        let handover = Handover {
            copy,
            file: dir.path().join("download.exe"),
            target: dir.path().join("app.exe"),
            result: dir.path().join("update-result.txt"),
        };
        std::fs::write(&handover.file, b"new").unwrap();
        std::fs::write(&handover.target, b"old").unwrap();
        Set {
            _dir: dir,
            handover,
        }
    }

    fn machine(set: &Set) -> Fake {
        Fake {
            free: Wait::Free,
            note: set.handover.result.clone(),
            note_at_start: RefCell::new(None),
            installer: Ok(Some(0)),
            replaces: true,
            starts: true,
            target: set.handover.target.clone(),
            did: RefCell::new(Vec::new()),
        }
    }

    #[test]
    fn a_handover_survives_the_command_line() {
        let dir = tempfile::tempdir().unwrap();
        let handover = Handover {
            copy: Copy::Portable,
            file: dir.path().join("a file.exe"),
            target: dir.path().join("Better Beeper Rust.exe"),
            result: dir.path().join("r.txt"),
        };
        let args = handover.to_args();
        assert_eq!(args[0], FLAG);
        assert_eq!(Handover::from_args(&args), Some(handover.clone()));
        // Too few, too many, another flag, a path that is not whole.
        assert_eq!(Handover::from_args(&args[..4]), None);
        let mut more = args.clone();
        more.push("x".into());
        assert_eq!(Handover::from_args(&more), None);
        let mut other = args.clone();
        other[0] = "--other".into();
        assert_eq!(Handover::from_args(&other), None);
        let mut kind = args.clone();
        kind[1] = "weird".into();
        assert_eq!(Handover::from_args(&kind), None);
        let mut relative = args.clone();
        relative[3] = "app.exe".into();
        assert_eq!(Handover::from_args(&relative), None);
        assert_eq!(Handover::from_args(&[]), None);
    }

    #[test]
    fn a_portable_copy_gets_the_new_program_and_is_started() {
        let set = set(Copy::Portable);
        let machine = machine(&set);
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, INSTALLED);
        assert_eq!(std::fs::read(&set.handover.target).unwrap(), b"new");
        assert_eq!(*machine.did.borrow(), ["wait", "start app.exe"]);
        // The download and the old program are gone; the note is there.
        assert!(!set.handover.file.exists());
        assert!(!beside(&set.handover.target, ".old").exists());
        let noted = take_result(&set.handover.result).unwrap();
        assert!(noted.ok());
        assert_eq!(noted.message(), "The update is installed.");
        // The note is read once.
        assert_eq!(take_result(&set.handover.result), None);
    }

    #[test]
    fn a_portable_copy_keeps_its_program_when_the_new_one_cannot_be_written() {
        let set = set(Copy::Portable);
        std::fs::remove_file(&set.handover.file).unwrap();
        let machine = machine(&set);
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, NOT_INSTALLED);
        assert_eq!(std::fs::read(&set.handover.target).unwrap(), b"old");
        // The old program is started again.
        assert_eq!(*machine.did.borrow(), ["wait", "start app.exe"]);
        let noted = take_result(&set.handover.result).unwrap();
        assert!(!noted.ok());
        assert!(
            noted
                .message()
                .starts_with("The update was not installed. The new program could not be written:"),
            "{}",
            noted.message()
        );
    }

    #[test]
    fn an_installed_copy_is_updated_by_the_installer() {
        let set = set(Copy::Installed);
        let machine = machine(&set);
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, INSTALLED);
        assert_eq!(
            *machine.did.borrow(),
            ["wait", "install download.exe", "start app.exe"]
        );
        assert!(!set.handover.file.exists());
    }

    #[test]
    fn an_installer_that_fails_or_replaces_nothing_is_reported() {
        for (installer, replaces, said) in [
            (Ok(Some(2)), false, "The installer ended with code 2."),
            (
                Ok(Some(0)),
                false,
                "The installer ended without replacing the program.",
            ),
            (Ok(None), false, "The installer was stopped."),
            (
                Err(io::Error::other("blocked")),
                false,
                "The installer could not be started: blocked.",
            ),
        ] {
            let set = set(Copy::Installed);
            let mut machine = machine(&set);
            machine.installer = installer;
            machine.replaces = replaces;
            let outcome = apply(&set.handover, &machine);
            assert_eq!(outcome.code, NOT_INSTALLED, "{said}");
            assert_eq!(outcome.detail, said);
            assert_eq!(machine.did.borrow().last().unwrap(), "start app.exe");
            assert_eq!(
                take_result(&set.handover.result).unwrap().message(),
                format!("The update was not installed. {said}")
            );
        }
    }

    #[test]
    fn an_app_that_never_goes_away_is_left_alone() {
        let set = set(Copy::Portable);
        let mut machine = machine(&set);
        machine.free = Wait::Running;
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, STILL_RUNNING);
        assert_eq!(*machine.did.borrow(), ["wait"]);
        assert_eq!(std::fs::read(&set.handover.target).unwrap(), b"old");
        assert!(
            take_result(&set.handover.result)
                .unwrap()
                .message()
                .contains("still running")
        );
    }

    #[test]
    fn a_program_that_cannot_be_written_is_said_so_and_the_app_comes_back() {
        let set = set(Copy::Portable);
        let mut machine = machine(&set);
        machine.free = Wait::Blocked("Access is denied".to_owned());
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, NOT_INSTALLED);
        assert_eq!(*machine.did.borrow(), ["wait", "start app.exe"]);
        assert_eq!(std::fs::read(&set.handover.target).unwrap(), b"old");
        assert_eq!(
            outcome.message(),
            "The update was not installed. The program cannot be replaced where it is: Access is denied."
        );
    }

    #[test]
    fn the_note_is_there_before_the_app_is_started_again() {
        let first = set(Copy::Portable);
        let ok = machine(&first);
        apply(&first.handover, &ok);
        assert_eq!(ok.note_at_start.borrow().as_deref(), Some("0\t"));
        // A start that fails is still written down afterwards.
        let second = set(Copy::Portable);
        let mut stuck = machine(&second);
        stuck.starts = false;
        apply(&second.handover, &stuck);
        assert_eq!(
            take_result(&second.handover.result).unwrap().code,
            NOT_STARTED
        );
    }

    #[test]
    fn a_new_program_that_cannot_be_moved_in_leaves_the_old_one() {
        let set = set(Copy::Portable);
        // Something in the way of the file the new program is first
        // written to.
        std::fs::create_dir(beside(&set.handover.target, ".new")).unwrap();
        let machine = machine(&set);
        let outcome = apply(&set.handover, &machine);
        assert_eq!(outcome.code, NOT_INSTALLED);
        assert_eq!(std::fs::read(&set.handover.target).unwrap(), b"old");
        assert!(!beside(&set.handover.target, ".old").exists());
    }

    #[test]
    fn an_app_that_cannot_be_started_again_is_reported() {
        let set_a = set(Copy::Portable);
        let mut machine_a = machine(&set_a);
        machine_a.starts = false;
        assert_eq!(apply(&set_a.handover, &machine_a).code, NOT_STARTED);

        let set_b = set(Copy::Installed);
        let mut machine_b = machine(&set_b);
        machine_b.starts = false;
        machine_b.installer = Ok(Some(1));
        machine_b.replaces = false;
        let outcome = apply(&set_b.handover, &machine_b);
        assert_eq!(outcome.code, NOT_INSTALLED_NOT_STARTED);
        assert!(outcome.message().contains("could not be started again"));
    }

    #[test]
    fn a_note_that_cannot_be_read_still_tells_of_a_failed_update() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("r.txt");
        std::fs::write(&note, "garbage").unwrap();
        let outcome = take_result(&note).unwrap();
        assert!(!outcome.ok());
        assert_eq!(outcome.message(), "The last update did not install.");
    }
}
