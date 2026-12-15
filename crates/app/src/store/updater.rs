//! Installing a newer build from inside the app. The session decides when;
//! what is done to this machine is behind `Updater`.

use std::path::{Path, PathBuf};

use bb_core::update::Copy;
use bb_core::update_apply::Handover;

/// The note the helper leaves about how the update went, in the app's
/// data folder.
pub const RESULT_FILE: &str = "update-result.txt";
/// The folder for a download and the helper, in the app's data folder.
pub const UPDATE_DIR: &str = "update";
/// The copy of the app that does the update.
pub const HELPER: &str = "update-helper.exe";

/// How old a file in the update folder has to be before a starting app
/// removes it. A younger one may be the download of another running copy.
pub const LEFTOVER_AFTER: std::time::Duration = std::time::Duration::from_secs(3600);

/// Removes what earlier updates left in `dir`: files not touched for
/// `after`. The folder goes too when nothing is left in it.
pub fn clean_leftovers(dir: &Path, after: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age >= after);
        if old {
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    // Fails while anything is left, which is what is wanted.
    let _ = std::fs::remove_dir(dir);
}

pub trait Updater {
    /// What kind of copy this is. `None` when it cannot update itself.
    fn copy(&self) -> Option<Copy>;
    /// Starts the helper that puts `file` in place once the app has quit.
    /// The app quits when this succeeds.
    fn hand_over(&self, copy: Copy, file: &Path, result: &Path) -> Result<(), String>;
}

/// Updates the program this process runs from.
pub struct SelfUpdater {
    /// The running program.
    pub exe: PathBuf,
    /// Where the helper is copied to.
    pub dir: PathBuf,
    /// Whether this system's builds can update themselves.
    pub supported: bool,
}

impl SelfUpdater {
    /// For this process. Only the Windows builds are published.
    pub fn here(data: &Path) -> Option<SelfUpdater> {
        Some(SelfUpdater {
            exe: std::env::current_exe().ok()?,
            dir: data.join(UPDATE_DIR),
            supported: cfg!(windows),
        })
    }
}

impl Updater for SelfUpdater {
    fn copy(&self) -> Option<Copy> {
        self.supported.then(|| Copy::of(&self.exe))
    }

    fn hand_over(&self, copy: Copy, file: &Path, result: &Path) -> Result<(), String> {
        let failed = |err: std::io::Error| format!("The update could not be started: {err}.");
        std::fs::create_dir_all(&self.dir).map_err(failed)?;
        // The helper is a copy of the app, because the app's own file is
        // what gets replaced.
        let helper = self.dir.join(HELPER);
        std::fs::copy(&self.exe, &helper).map_err(failed)?;
        let handover = Handover {
            copy,
            file: file.to_owned(),
            target: self.exe.clone(),
            result: result.to_owned(),
        };
        std::process::Command::new(&helper)
            .args(handover.to_args())
            .spawn()
            .map(|_| ())
            .map_err(failed)
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext as _, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::store::session::{Session, UpdateState};
    use crate::store::testing::{Fixture, until};

    /// An updater that notes what it was handed.
    pub struct FakeUpdater {
        pub copy: Option<Copy>,
        pub fails: bool,
        pub handed: RefCell<Vec<(Copy, PathBuf, PathBuf)>>,
    }

    impl FakeUpdater {
        pub fn new(copy: Option<Copy>) -> Rc<FakeUpdater> {
            Rc::new(FakeUpdater {
                copy,
                fails: false,
                handed: RefCell::new(Vec::new()),
            })
        }
    }

    impl Updater for FakeUpdater {
        fn copy(&self) -> Option<Copy> {
            self.copy
        }
        fn hand_over(&self, copy: Copy, file: &Path, result: &Path) -> Result<(), String> {
            if self.fails {
                return Err("The update could not be started: no.".to_owned());
            }
            self.handed
                .borrow_mut()
                .push((copy, file.to_owned(), result.to_owned()));
            Ok(())
        }
    }

    fn sum(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Serves a release 99.0.0 with an installer and a program, and points
    /// the session at it. `published` is what the checksums are made from.
    fn publish(
        f: &Fixture,
        session: &gpui::Entity<Session>,
        cx: &mut TestAppContext,
        published: &[u8],
    ) {
        let base = format!("{}/dl/", f.fake.base_url());
        let asset =
            |name: &str| json!({"name": name, "browser_download_url": format!("{base}{name}")});
        f.fake.serve_json(
            "/releases",
            json!([{"tag_name": "rust-v99.0.0", "assets": [
                asset("App-99.0.0-x64-setup.exe"), asset("App-99.0.0-x64-setup.exe.sha256"),
                asset("App-99.0.0-x64.exe"), asset("App-99.0.0-x64.exe.sha256")]}]),
        );
        for name in ["App-99.0.0-x64-setup.exe", "App-99.0.0-x64.exe"] {
            f.fake
                .serve_bytes(&format!("/dl/{name}"), format!("the {name}").into_bytes());
            let of = if published.is_empty() {
                format!("the {name}").into_bytes()
            } else {
                published.to_vec()
            };
            f.fake.serve_bytes(
                &format!("/dl/{name}.sha256"),
                format!("{} *{name}\n", sum(&of)).into_bytes(),
            );
        }
        session.update(cx, |s, cx| {
            s.set_update_source(format!("{}/releases", f.fake.base_url()), base.clone());
            s.check_for_updates(cx);
        });
        until(cx, session, |s| s.update() != &UpdateState::Checking);
    }

    #[gpui::test]
    fn an_update_is_downloaded_checked_and_handed_to_the_helper(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let updater = FakeUpdater::new(Some(Copy::Portable));
        session.update(cx, |s, _| s.set_updater(updater.clone()));
        publish(&f, &session, cx, b"");
        session.update(cx, |s, cx| {
            assert!(s.can_install_update());
            // Nothing is installed before it is downloaded.
            s.install_update(cx);
            assert!(!s.take_quit());
            s.download_update(cx);
            assert!(matches!(s.update(), UpdateState::Downloading(_)));
            assert!(!s.can_install_update());
            assert_eq!(
                s.update_banner().as_deref(),
                Some("Downloading Better Beeper Rust 99.0.0...")
            );
        });
        until(cx, &session, |s| {
            !matches!(s.update(), UpdateState::Downloading(_))
        });
        let data = f.backend.service().dirs().data.clone();
        let file = data.join(UPDATE_DIR).join("App-99.0.0-x64.exe");
        session.update(cx, |s, cx| {
            let UpdateState::Ready(release, at, copy) = s.update().clone() else {
                panic!("{:?}", s.update())
            };
            assert_eq!(copy, Copy::Portable);
            assert_eq!(release.version, "99.0.0");
            assert_eq!(at, file);
            assert_eq!(
                s.update_banner().as_deref(),
                Some("Better Beeper Rust 99.0.0 is downloaded. Restart to install it.")
            );
            // A check that comes now leaves the download alone.
            s.check_for_updates(cx);
            assert!(matches!(s.update(), UpdateState::Ready(..)));
            assert!(updater.handed.borrow().is_empty());
            s.install_update(cx);
            assert!(s.take_quit());
            assert!(!s.take_quit());
        });
        assert_eq!(std::fs::read(&file).unwrap(), b"the App-99.0.0-x64.exe");
        assert_eq!(
            *updater.handed.borrow(),
            [(Copy::Portable, file, data.join(RESULT_FILE))]
        );
    }

    #[gpui::test]
    fn an_installed_copy_downloads_the_installer(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, _| {
            s.set_updater(FakeUpdater::new(Some(Copy::Installed)))
        });
        publish(&f, &session, cx, b"");
        session.update(cx, |s, cx| s.download_update(cx));
        until(cx, &session, |s| {
            !matches!(s.update(), UpdateState::Downloading(_))
        });
        session.read_with(cx, |s, _| {
            let UpdateState::Ready(_, at, Copy::Installed) = s.update() else {
                panic!("{:?}", s.update())
            };
            assert!(at.ends_with("App-99.0.0-x64-setup.exe"));
        });
    }

    #[gpui::test]
    fn a_download_that_fails_its_checksum_is_reported_and_not_installed(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let updater = FakeUpdater::new(Some(Copy::Portable));
        session.update(cx, |s, _| s.set_updater(updater.clone()));
        publish(&f, &session, cx, b"something else was published");
        session.update(cx, |s, cx| s.download_update(cx));
        until(cx, &session, |s| {
            !matches!(s.update(), UpdateState::Downloading(_))
        });
        session.update(cx, |s, cx| {
            let toast = s.toast().expect("a toast");
            assert_eq!(
                toast.text,
                "The update was not installed: the download does not match its checksum."
            );
            assert!(toast.error);
            s.install_update(cx);
            assert!(!s.take_quit());
            // The newer build is still offered, to be tried again.
            assert!(s.can_install_update());
            assert_eq!(
                s.update_banner().as_deref(),
                Some("Better Beeper Rust 99.0.0 is available.")
            );
        });
        assert!(updater.handed.borrow().is_empty());
    }

    #[gpui::test]
    fn a_helper_that_cannot_be_started_is_reported_and_the_app_stays(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let updater = Rc::new(FakeUpdater {
            copy: Some(Copy::Portable),
            fails: true,
            handed: RefCell::new(Vec::new()),
        });
        session.update(cx, |s, _| s.set_updater(updater));
        publish(&f, &session, cx, b"");
        session.update(cx, |s, cx| s.download_update(cx));
        until(cx, &session, |s| {
            !matches!(s.update(), UpdateState::Downloading(_))
        });
        session.update(cx, |s, cx| {
            s.install_update(cx);
            assert!(!s.take_quit());
            assert_eq!(
                s.update_banner().as_deref(),
                Some("The update could not be started: no.")
            );
        });
    }

    #[gpui::test]
    fn a_copy_that_cannot_update_itself_is_only_shown_the_page(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        publish(&f, &session, cx, b"");
        session.update(cx, |s, cx| {
            // No updater at all.
            assert!(!s.can_install_update());
            s.download_update(cx);
            assert!(matches!(s.update(), UpdateState::Available(_)));
            // One that says this copy cannot.
            s.set_updater(FakeUpdater::new(None));
            assert!(!s.can_install_update());
        });
    }

    #[gpui::test]
    fn a_dismissed_download_is_not_brought_back_when_it_ends(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, _| {
            s.set_updater(FakeUpdater::new(Some(Copy::Portable)))
        });
        publish(&f, &session, cx, b"");
        session.update(cx, |s, cx| {
            s.download_update(cx);
            s.dismiss_update(cx);
        });
        let fake = &f.fake;
        crate::store::testing::until_true(cx, "the download is asked for", || {
            !fake.requests_to("/dl/App-99.0.0-x64.exe").is_empty()
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(300));
        assert_eq!(
            session.read_with(cx, |s, _| s.update().clone()),
            UpdateState::Idle
        );
    }

    #[gpui::test]
    fn how_the_last_update_went_is_told_at_the_next_start(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let data = f.backend.service().dirs().data.clone();
        std::fs::create_dir_all(data.join(UPDATE_DIR)).unwrap();
        // What an update left behind some time ago, and a download that
        // another running copy of the app is in the middle of.
        let old = data.join(UPDATE_DIR).join("left.exe.part");
        let fresh = data.join(UPDATE_DIR).join("App-x64.exe.123-0.part");
        std::fs::write(&old, b"x").unwrap();
        std::fs::write(&fresh, b"y").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600))
            .unwrap();
        std::fs::write(
            data.join(RESULT_FILE),
            "1\tThe installer ended with code 2.",
        )
        .unwrap();
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        session.read_with(cx, |s, _| {
            let toast = s.toast().expect("a toast");
            assert_eq!(
                toast.text,
                "The update was not installed. The installer ended with code 2."
            );
            assert!(toast.error);
        });
        // The note is read once and what an update left behind is removed.
        // The other copy's download is left alone.
        assert!(!data.join(RESULT_FILE).exists());
        assert!(!old.exists());
        assert_eq!(std::fs::read(&fresh).unwrap(), b"y");
    }

    #[cfg(unix)]
    #[test]
    fn the_helper_is_a_copy_of_the_app_started_with_the_handover() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("app");
        let seen = dir.path().join("seen.txt");
        std::fs::write(
            &exe,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$0\" \"$@\" > '{}'\n",
                seen.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let updater = SelfUpdater {
            exe: exe.clone(),
            dir: dir.path().join("update"),
            supported: true,
        };
        assert_eq!(updater.copy(), Some(Copy::Portable));
        let file = dir.path().join("update").join("new.exe");
        let result = dir.path().join("update-result.txt");
        updater.hand_over(Copy::Portable, &file, &result).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !seen.exists() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let lines: Vec<String> = std::fs::read_to_string(&seen)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        let helper = dir.path().join("update").join(HELPER);
        assert_eq!(
            lines,
            [
                helper.display().to_string(),
                "--apply-update".to_owned(),
                "portable".to_owned(),
                file.display().to_string(),
                exe.display().to_string(),
                result.display().to_string(),
            ]
        );
        // A copy that cannot update itself says so.
        let other = SelfUpdater {
            supported: false,
            ..updater
        };
        assert_eq!(other.copy(), None);
    }
}
