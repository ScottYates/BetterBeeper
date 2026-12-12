//! Where each picture is on disk, once Beeper has been asked.
//!
//! Asking takes a round trip, so an avatar would be drawn as initials first
//! and as a picture a frame later every time its row is rebuilt. Remembering
//! the answer lets a rebuilt row start with the picture. The memory is
//! bounded: the answers that have gone unused the longest are dropped.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bb_core::model::Attachment;
use gpui::Context;
use serde_json::json;

use super::backend::Backend;
use crate::model::thread::OpenAction;

pub const CAPACITY: usize = 200;

pub struct Avatars {
    backend: Backend,
    resolved: HashMap<String, (PathBuf, u64)>,
    asked: HashSet<String>,
    clock: u64,
    opener: Opener,
}

/// What opening an attachment's file does.
type Opener = Box<dyn Fn(OpenAction, &std::path::Path)>;

/// Opens a file in the system's app for it, or shows it in its folder.
fn system_open(action: OpenAction, path: &std::path::Path) {
    let done = match action {
        OpenAction::Launch => open::that_detached(path),
        OpenAction::Reveal => reveal(path),
    };
    if let Err(error) = done {
        eprintln!(
            "{}: could not open {}: {error}",
            crate::PRODUCT,
            path.display()
        );
    }
}

/// Shows a file in its folder, selected where the system can do that.
fn reveal(path: &std::path::Path) -> std::io::Result<()> {
    if cfg!(windows) {
        // Explorer wants the path in one argument after /select, and
        // returns a nonzero status even when it worked.
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map(|_| ())
    } else {
        open::that_detached(path.parent().unwrap_or(path))
    }
}

impl Avatars {
    pub fn new(backend: Backend, _cx: &mut Context<Self>) -> Self {
        Avatars {
            backend,
            resolved: HashMap::new(),
            asked: HashSet::new(),
            clock: 0,
            opener: Box::new(system_open),
        }
    }

    pub fn len(&self) -> usize {
        self.resolved.len()
    }

    pub fn is_empty(&self) -> bool {
        self.resolved.is_empty()
    }

    /// The file a picture is in, if that is known. When it is not, Beeper is
    /// asked once and everything drawn from this cache is drawn again when
    /// the answer arrives.
    pub fn get(&mut self, src_url: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        if src_url.is_empty() {
            return None;
        }
        // The address is also the id: that is what Beeper is asked to
        // download when the picture is not a local file.
        self.lookup(src_url, json!({"srcURL": src_url, "id": src_url}), cx)
    }

    /// The file an attachment is in, if that is known. `source` is the
    /// attachment as Beeper sent it. Asked for and remembered as `get` does.
    pub fn attachment(&mut self, source: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        let attachment = serde_json::from_str(source).ok()?;
        self.lookup(source, attachment, cx)
    }

    fn lookup(
        &mut self,
        key: &str,
        attachment: serde_json::Value,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        self.clock += 1;
        if let Some((path, used)) = self.resolved.get_mut(key) {
            *used = self.clock;
            return Some(path.clone());
        }
        if self.asked.insert(key.to_owned()) {
            let key = key.to_owned();
            let work = self.backend.run(|service| async move {
                let attachment: Attachment = serde_json::from_value(attachment).ok()?;
                service.assets_resolve(&attachment).await.path
            });
            cx.spawn(async move |this, cx| {
                let path = work.await.flatten();
                this.update(cx, |this, cx| {
                    if let Some(path) = path {
                        this.remember(key, path);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        None
    }

    /// Opens an attachment the way its row says: in the system's app for
    /// it, or shown in its folder. The file is found first when it is not
    /// known yet, which may make Beeper download it.
    pub fn open(&mut self, source: &str, action: OpenAction, cx: &mut Context<Self>) {
        if let Some((path, _)) = self.resolved.get(source) {
            (self.opener)(action, path);
            return;
        }
        let Ok(attachment) = serde_json::from_str::<serde_json::Value>(source) else {
            return;
        };
        let key = source.to_owned();
        let work = self.backend.run(|service| async move {
            let attachment: Attachment = serde_json::from_value(attachment).ok()?;
            service.assets_resolve(&attachment).await.path
        });
        cx.spawn(async move |this, cx| {
            let path = work.await.flatten();
            this.update(cx, |this, cx| {
                if let Some(path) = path {
                    (this.opener)(action, &path);
                    this.remember(key, path);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Replaces what opening does. For tests, which must not start
    /// programs.
    pub fn set_opener(&mut self, opener: impl Fn(OpenAction, &std::path::Path) + 'static) {
        self.opener = Box::new(opener);
    }

    /// Records where a picture is, dropping the least recently used answer
    /// when the cache is full.
    pub fn remember(&mut self, src_url: String, path: PathBuf) {
        self.clock += 1;
        self.resolved.insert(src_url, (path, self.clock));
        while self.resolved.len() > CAPACITY {
            let oldest = self
                .resolved
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(url, _)| url.clone());
            match oldest {
                Some(url) => {
                    self.resolved.remove(&url);
                    // A dropped picture may be asked for again.
                    self.asked.remove(&url);
                }
                None => break,
            }
        }
    }

    /// Forgets a picture whose file turned out to be gone.
    pub fn forget(&mut self, src_url: &str) {
        self.resolved.remove(src_url);
        self.asked.remove(src_url);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::testing::{Fixture, settle, until};
    use std::time::Duration;

    #[gpui::test]
    fn a_picture_is_asked_for_once_and_then_served_from_memory(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("sam.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"png").unwrap();
        let url = file.to_string_lossy().into_owned();
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        until(cx, &avatars, |a| a.len() == 1);
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), Some(file));
    }

    #[gpui::test]
    fn a_picture_that_is_not_a_local_file_is_asked_for_by_its_address(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        assert_eq!(
            avatars.update(cx, |a, cx| a.get("mxc://beeper.com/abc", cx)),
            None
        );
        crate::store::testing::until_true(cx, "Beeper asked for the picture", || {
            f.fake
                .requests_to("/v1/assets/download")
                .iter()
                .any(|request| request.body["url"] == "mxc://beeper.com/abc")
        });
    }

    #[gpui::test]
    fn a_file_outside_the_media_folders_is_never_handed_to_the_view(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let private = f.root.path().join("private.png");
        std::fs::write(&private, b"png").unwrap();
        let url = private.to_string_lossy().into_owned();
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        settle(cx, Duration::from_millis(300));
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        assert!(avatars.read_with(cx, |a, _| a.is_empty()));
    }

    #[gpui::test]
    fn clicking_an_attachment_finds_its_file_and_opens_it_as_its_row_says(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("clip.mp4");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"mp4").unwrap();
        let source = serde_json::json!({"id": "att-1", "srcURL": file.to_string_lossy(), "fileName": "clip.mp4"}).to_string();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            let opened = opened.clone();
            a.set_opener(move |action, path| {
                opened.borrow_mut().push((action, path.to_path_buf()))
            });
            a.open(&source, OpenAction::Launch, cx);
        });
        until(cx, &avatars, |_| !opened.borrow().is_empty());
        assert_eq!(opened.borrow()[0], (OpenAction::Launch, file.clone()));
        // The second click needs no asking.
        avatars.update(cx, |a, cx| a.open(&source, OpenAction::Reveal, cx));
        assert_eq!(opened.borrow()[1], (OpenAction::Reveal, file.clone()));
        assert_eq!(
            avatars.update(cx, |a, cx| a.attachment(&source, cx)),
            Some(file)
        );
    }

    #[gpui::test]
    fn an_attachment_outside_the_media_folders_is_not_opened(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let private = f.root.path().join("secrets.txt");
        std::fs::write(&private, b"x").unwrap();
        let source =
            serde_json::json!({"id": "att-2", "srcURL": private.to_string_lossy()}).to_string();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            let opened = opened.clone();
            a.set_opener(move |action, path| {
                opened.borrow_mut().push((action, path.to_path_buf()))
            });
            a.open(&source, OpenAction::Reveal, cx);
            a.open("not json", OpenAction::Launch, cx);
        });
        settle(cx, Duration::from_millis(400));
        assert!(opened.borrow().is_empty(), "{:?}", opened.borrow());
    }

    #[gpui::test]
    fn the_cache_keeps_the_two_hundred_most_recently_used(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            for i in 0..CAPACITY {
                a.remember(format!("url-{i}"), PathBuf::from(format!("/media/{i}.png")));
            }
            // Using the oldest entry saves it; the next oldest goes instead.
            assert!(a.get("url-0", cx).is_some());
            a.remember("url-new".into(), PathBuf::from("/media/new.png"));
            assert_eq!(a.len(), CAPACITY);
            assert!(a.resolved.contains_key("url-0"));
            assert!(!a.resolved.contains_key("url-1"));
            assert!(a.resolved.contains_key("url-2"));
            assert!(a.resolved.contains_key("url-new"));
        });
    }
}
