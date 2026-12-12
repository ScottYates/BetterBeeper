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

pub const CAPACITY: usize = 200;

pub struct Avatars {
    backend: Backend,
    resolved: HashMap<String, (PathBuf, u64)>,
    asked: HashSet<String>,
    clock: u64,
}

impl Avatars {
    pub fn new(backend: Backend, _cx: &mut Context<Self>) -> Self {
        Avatars {
            backend,
            resolved: HashMap::new(),
            asked: HashSet::new(),
            clock: 0,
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
        self.clock += 1;
        if let Some((path, used)) = self.resolved.get_mut(src_url) {
            *used = self.clock;
            return Some(path.clone());
        }
        if self.asked.insert(src_url.to_owned()) {
            let url = src_url.to_owned();
            let work = self.backend.run({
                let url = url.clone();
                |service| async move {
                    // The address is also the id: that is what Beeper is
                    // asked to download when the picture is not a local file.
                    let attachment: Attachment =
                        serde_json::from_value(json!({"srcURL": url, "id": url})).ok()?;
                    service.assets_resolve(&attachment).await.path
                }
            });
            cx.spawn(async move |this, cx| {
                let path = work.await.flatten();
                this.update(cx, |this, cx| {
                    if let Some(path) = path {
                        this.remember(url, path);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        None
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
