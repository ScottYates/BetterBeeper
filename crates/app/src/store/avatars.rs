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
use crate::model::thread::{OpenAction, SNIFFED_BYTES, Sniffed};

pub const CAPACITY: usize = 200;

pub struct Avatars {
    backend: Backend,
    resolved: HashMap<String, (PathBuf, u64)>,
    asked: HashSet<String>,
    /// Chat pictures that are GIFs. They are not drawn: the plain picture
    /// element unpacks a GIF with no limit on memory or time.
    refused: HashSet<String>,
    clock: u64,
    opener: Opener,
    /// How often each file that was not found has been asked for.
    tries: HashMap<String, u8>,
    /// The attachments a click is waiting on.
    opening: HashSet<String>,
    problem: Option<String>,
}

/// What opening an attachment's file does.
type Opener = Box<dyn Fn(OpenAction, &std::path::Path, &mut gpui::App) -> Result<(), String>>;

/// What is said when a clicked attachment has no file to open.
pub const NOT_FOUND_TEXT: &str =
    "That attachment is not on this computer yet. Beeper could not fetch it.";

/// How often a file that could not be found is asked for again.
pub const TRIES: u8 = 3;

/// What plays a video in the app itself, when the app has a player. It
/// says whether it took the file.
pub struct PlayHere(pub std::rc::Rc<Play>);

/// Takes a file to play or to show, and says whether it did.
pub type Play = dyn Fn(&std::path::Path, &mut gpui::App) -> bool;

impl gpui::Global for PlayHere {}

/// What shows a picture in the app's own viewer. It says whether it took
/// the file.
pub struct ViewHere(pub std::rc::Rc<Play>);

impl gpui::Global for ViewHere {}

/// What a file is by its first bytes. Nothing is known of one that is
/// no plain file or cannot be read.
pub fn sniff_file(path: &std::path::Path) -> Sniffed {
    use std::io::Read as _;
    if !path.is_file() {
        return Sniffed::Unknown;
    }
    let mut head = Vec::with_capacity(SNIFFED_BYTES);
    match std::fs::File::open(path)
        .and_then(|file| file.take(SNIFFED_BYTES as u64).read_to_end(&mut head))
    {
        Ok(_) => crate::model::thread::sniff(&head),
        Err(_) => Sniffed::Unknown,
    }
}

/// Whether a file is a picture the viewer draws, by its first bytes.
pub fn is_picture_file(path: &std::path::Path) -> bool {
    sniff_file(path) == Sniffed::Viewable
}

/// Copies a file to the app's folder among the temporary files, under a
/// name with the given ending, and gives the copy. The name keeps what
/// letters and digits the file's own name starts with and nothing else
/// of it. A copy that is there already, of the same length, is used.
pub fn named_copy(path: &std::path::Path, ending: &str) -> std::io::Result<PathBuf> {
    let folder = std::env::temp_dir().join("BetterBeeperRust-opened");
    std::fs::create_dir_all(&folder)?;
    let own = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem: String = own
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    let stem = if stem.is_empty() { "picture" } else { &stem };
    let copy = folder.join(format!("{stem}.{ending}"));
    let length = std::fs::metadata(path)?.len();
    if !std::fs::metadata(&copy).is_ok_and(|about| about.is_file() && about.len() == length) {
        std::fs::copy(path, &copy)?;
    }
    Ok(copy)
}

/// Opens a file in the app's player or the system's app for it, or shows
/// it in its folder.
fn system_open(
    action: OpenAction,
    path: &std::path::Path,
    cx: &mut gpui::App,
) -> Result<(), String> {
    match action {
        OpenAction::Launch => {
            // A video goes to the app's own player when there is one and
            // it can play. Otherwise to the system's app, as before.
            let play = cx.try_global::<PlayHere>().map(|hook| hook.0.clone());
            if play.is_some_and(|play| play(path, cx)) {
                return Ok(());
            }
            open::that_detached(path)
                .map_err(|error| format!("Could not open {}: {error}", path.display()))
        }
        // A picture goes to the app's viewer. Without one it is shown in
        // its folder: its name was not checked, so it is not launched.
        OpenAction::View => {
            let view = cx.try_global::<ViewHere>().map(|hook| hook.0.clone());
            if !view.is_some_and(|view| view(path, cx)) {
                cx.reveal_path(path);
            }
            Ok(())
        }
        // The platform selects the file through its own API: no command
        // line is built from the path. A copy is made before this is
        // reached; a file that still asks for one is not launched.
        OpenAction::Reveal | OpenAction::Copy(_) => {
            cx.reveal_path(path);
            Ok(())
        }
    }
}

/// The key a chat picture is remembered under.
fn chat_key(src_url: &str) -> String {
    format!("chat\u{0}{src_url}")
}

impl Avatars {
    pub fn new(backend: Backend, _cx: &mut Context<Self>) -> Self {
        Avatars {
            backend,
            resolved: HashMap::new(),
            asked: HashSet::new(),
            refused: HashSet::new(),
            clock: 0,
            opener: Box::new(system_open),
            tries: HashMap::new(),
            opening: HashSet::new(),
            problem: None,
        }
    }

    /// How many chat pictures were refused for being GIFs.
    pub fn refused(&self) -> usize {
        self.refused.len()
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
        // Kept apart from attachments, which are not checked for being
        // GIFs: no address can stand in for one of those.
        let key = chat_key(src_url);
        self.lookup(&key, json!({"srcURL": src_url, "id": src_url}), true, cx)
    }

    /// The file an attachment is in, if that is known. `source` is the
    /// attachment as Beeper sent it. Asked for and remembered as `get` does.
    /// Where an attachment's file is, if that is known already. Nothing
    /// is asked of Beeper.
    pub fn known(&self, source: &str) -> Option<&std::path::Path> {
        self.resolved.get(source).map(|(path, _)| path.as_path())
    }

    pub fn attachment(&mut self, source: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        let attachment = serde_json::from_str(source).ok()?;
        self.lookup(source, attachment, false, cx)
    }

    fn lookup(
        &mut self,
        key: &str,
        attachment: serde_json::Value,
        chat_picture: bool,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        self.clock += 1;
        if let Some((path, used)) = self.resolved.get_mut(key) {
            *used = self.clock;
            return Some(path.clone());
        }
        if self.asked.insert(key.to_owned()) {
            let key = key.to_owned();
            let work = self.backend.run(move |service| async move {
                let attachment: Attachment = serde_json::from_value(attachment).ok()?;
                let path = service.assets_resolve(&attachment).await.path?;
                // A chat picture goes to the plain picture element, so it
                // must not be a GIF. What the bytes are decides.
                let gif = if chat_picture {
                    use std::io::Read as _;
                    let mut head = [0u8; 4];
                    // Not readable, or too short to tell: not found, for
                    // now. The file may still be on its way.
                    std::fs::File::open(&path)
                        .and_then(|mut file| file.read_exact(&mut head))
                        .ok()?;
                    &head == b"GIF8"
                } else {
                    false
                };
                Some((path, gif))
            });
            cx.spawn(async move |this, cx| {
                let found = work.await.flatten();
                this.update(cx, |this, cx| match found {
                    Some((_, true)) => {
                        this.refused.insert(key);
                    }
                    Some((path, false)) => {
                        this.remember(key, path);
                        cx.notify();
                    }
                    None => this.not_found(&key),
                })
                .ok();
            })
            .detach();
        }
        None
    }

    /// A file was not found. It may be asked for again the next time it
    /// is wanted, a few times: Beeper may have been busy, or still
    /// downloading it.
    fn not_found(&mut self, key: &str) {
        let tries = self.tries.entry(key.to_owned()).or_insert(0);
        *tries += 1;
        if *tries < TRIES {
            self.asked.remove(key);
        }
    }

    /// Hands a found file to the opener. The file's own name has the
    /// last word on whether it may be launched.
    fn hand_over(&mut self, action: OpenAction, path: &std::path::Path, cx: &mut Context<Self>) {
        let action = crate::model::thread::checked_action(action, path, sniff_file(path));
        // A picture under a name that is not a picture's goes to the
        // system's app as a copy the app names. When no copy can be
        // made the file is shown in its folder.
        let copy = match action {
            OpenAction::Copy(ending) => named_copy(path, ending).ok(),
            _ => None,
        };
        self.problem = match (action, &copy) {
            (OpenAction::Copy(_), Some(copy)) => (self.opener)(OpenAction::Launch, copy, cx),
            (OpenAction::Copy(_), None) => (self.opener)(OpenAction::Reveal, path, cx),
            _ => (self.opener)(action, path, cx),
        }
        .err();
        cx.notify();
    }

    /// Opens an attachment the way its row says: in the system's app for
    /// it, or shown in its folder. The file is found first when it is not
    /// known yet, which may make Beeper download it.
    pub fn open(&mut self, source: &str, action: OpenAction, cx: &mut Context<Self>) {
        if let Some((path, _)) = self.resolved.get(source) {
            let path = path.clone();
            self.hand_over(action, &path, cx);
            return;
        }
        let Ok(attachment) = serde_json::from_str::<serde_json::Value>(source) else {
            return;
        };
        // A second click while the first is still looking adds nothing.
        if !self.opening.insert(source.to_owned()) {
            return;
        }
        let key = source.to_owned();
        let work = self.backend.run(|service| async move {
            let attachment: Attachment = serde_json::from_value(attachment).ok()?;
            service.assets_resolve(&attachment).await.path
        });
        cx.spawn(async move |this, cx| {
            let path = work.await.flatten();
            this.update(cx, |this, cx| {
                this.opening.remove(&key);
                match path {
                    Some(path) => {
                        this.hand_over(action, &path, cx);
                        this.remember(key, path);
                    }
                    None => {
                        this.problem = Some(NOT_FOUND_TEXT.to_owned());
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// What went wrong the last time an attachment was clicked.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn clear_problem(&mut self, cx: &mut Context<Self>) {
        if self.problem.take().is_some() {
            cx.notify();
        }
    }

    /// Replaces what opening does. For tests, which must not start
    /// programs.
    pub fn set_opener(
        &mut self,
        opener: impl Fn(OpenAction, &std::path::Path, &mut gpui::App) -> Result<(), String> + 'static,
    ) {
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
        self.tries.remove(src_url);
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
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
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
        std::fs::write(&private, b"\x89PNG\r\n\x1a\n").unwrap();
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
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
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
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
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
                a.remember(
                    chat_key(&format!("url-{i}")),
                    PathBuf::from(format!("/media/{i}.png")),
                );
            }
            // Using the oldest entry saves it; the next oldest goes instead.
            assert!(a.get("url-0", cx).is_some());
            a.remember("url-new".into(), PathBuf::from("/media/new.png"));
            assert_eq!(a.len(), CAPACITY);
            assert!(a.resolved.contains_key(&chat_key("url-0")));
            assert!(!a.resolved.contains_key(&chat_key("url-1")));
            assert!(a.resolved.contains_key(&chat_key("url-2")));
            assert!(a.resolved.contains_key("url-new"));
        });
    }

    #[gpui::test]
    fn a_program_in_the_cache_is_shown_in_its_folder_whatever_the_message_says(
        cx: &mut TestAppContext,
    ) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("photo.exe");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"MZ").unwrap();
        let source = serde_json::json!({"id": "att-9", "srcURL": file.to_string_lossy(), "fileName": "photo.png", "mimeType": "image/png"}).to_string();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            let opened = opened.clone();
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
            });
            a.open(&source, OpenAction::Launch, cx);
        });
        until(cx, &avatars, |_| !opened.borrow().is_empty());
        assert_eq!(opened.borrow()[0], (OpenAction::Reveal, file.clone()));
        // And again once the file is known.
        avatars.update(cx, |a, cx| a.open(&source, OpenAction::Launch, cx));
        assert_eq!(opened.borrow()[1], (OpenAction::Reveal, file));
    }

    /// Pictures this app sent are kept under a name with no ending. They
    /// are pictures all the same, and are viewed in the app.
    #[gpui::test]
    fn a_picture_with_no_ending_to_its_name_is_viewed_in_the_app(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, _| {
            let opened = opened.clone();
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
            });
        });
        // A picture with no ending, one with a program's ending, and a
        // file with no ending that is no picture.
        let cases = [
            ("3f9a", &png[..], OpenAction::View),
            ("photo.exe", &png[..], OpenAction::View),
            ("77aa", &b"MZ and more of a program"[..], OpenAction::Reveal),
        ];
        for (n, (name, bytes, expected)) in cases.into_iter().enumerate() {
            let file = media.join(name);
            std::fs::write(&file, bytes).unwrap();
            let source = serde_json::json!({"id": format!("att-{n}"), "srcURL": file.to_string_lossy(), "fileName": "photo.png", "mimeType": "image/png"}).to_string();
            avatars.update(cx, |a, cx| a.open(&source, OpenAction::Launch, cx));
            until(cx, &avatars, |_| opened.borrow().len() == 2 * n + 1);
            assert_eq!(opened.borrow()[2 * n], (expected, file.clone()), "{name}");
            // And again once the file is known.
            avatars.update(cx, |a, cx| a.open(&source, OpenAction::Launch, cx));
            assert_eq!(opened.borrow()[2 * n + 1], (expected, file), "{name}");
        }
    }

    /// A picture the app cannot draw, kept under a name with no ending,
    /// goes to the system's app as a copy with the ending of what it is.
    #[gpui::test]
    fn a_picture_the_app_cannot_draw_is_opened_as_a_copy_with_its_ending(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let mut heic = b"\x00\x00\x00\x18ftypheic".to_vec();
        heic.extend([7u8; 40]);
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, _| {
            let opened = opened.clone();
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
            });
        });
        // A name with no ending, and a program's name.
        for (n, name) in ["5b1c-no-ending", "holiday.exe"].into_iter().enumerate() {
            let file = media.join(name);
            std::fs::write(&file, &heic).unwrap();
            let source = serde_json::json!({"id": format!("att-{n}"), "srcURL": file.to_string_lossy(), "fileName": "", "mimeType": "image/heic"}).to_string();
            avatars.update(cx, |a, cx| a.open(&source, OpenAction::Launch, cx));
            until(cx, &avatars, |_| opened.borrow().len() == n + 1);
            let (action, copy) = opened.borrow()[n].clone();
            assert_eq!(action, OpenAction::Launch);
            // Not the file itself: a copy, named by the app.
            assert_ne!(copy, file);
            assert_eq!(copy.extension().and_then(|e| e.to_str()), Some("heic"));
            assert!(!copy.to_string_lossy().contains(".exe"), "{copy:?}");
            assert_eq!(std::fs::read(&copy).unwrap(), heic);
        }
    }

    #[gpui::test]
    fn a_click_that_finds_no_file_says_so_and_a_later_click_can_work(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("late.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let source = serde_json::json!({"id": "att-7", "srcURL": file.to_string_lossy(), "fileName": "late.png"}).to_string();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            let opened = opened.clone();
            a.set_opener(move |action, path, _| {
                opened.borrow_mut().push((action, path.to_path_buf()));
                Ok(())
            });
            // Drawn first, as the thread does: the file is not there.
            assert_eq!(a.attachment(&source, cx), None);
            a.open(&source, OpenAction::Launch, cx);
        });
        until(cx, &avatars, |a| a.problem().is_some());
        assert_eq!(
            avatars.read_with(cx, |a, _| a.problem().map(str::to_owned)),
            Some(NOT_FOUND_TEXT.to_owned())
        );
        assert!(opened.borrow().is_empty());
        // The file arrives. Drawing asks again, and a click opens it.
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
        // The first ask may still be on its way back with "not found",
        // so the draw is repeated, as a redraw would.
        let mut found = false;
        for _ in 0..400 {
            found = avatars.update(cx, |a, cx| a.attachment(&source, cx).is_some());
            if found {
                break;
            }
            settle(cx, Duration::from_millis(20));
        }
        assert!(found, "the file was not found");
        avatars.update(cx, |a, cx| a.open(&source, OpenAction::Launch, cx));
        assert_eq!(opened.borrow()[0], (OpenAction::Launch, file));
        assert_eq!(
            avatars.read_with(cx, |a, _| a.problem().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn a_file_that_cannot_be_found_is_asked_for_a_few_times_and_no_more(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let asks = || f.fake.requests_to("/v1/assets/download").len();
        for round in 1..=usize::from(TRIES) + 2 {
            avatars.update(cx, |a, cx| a.get("mxc://beeper.com/gone", cx));
            let want = round.min(usize::from(TRIES));
            crate::store::testing::until_true(cx, "the ask was answered", || asks() >= want);
            settle(cx, Duration::from_millis(150));
        }
        assert_eq!(asks(), usize::from(TRIES));
    }

    #[gpui::test]
    fn an_opener_that_fails_is_reported(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("a.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
        let source =
            serde_json::json!({"id": "att-5", "srcURL": file.to_string_lossy()}).to_string();
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        avatars.update(cx, |a, cx| {
            a.set_opener(|_, _, _| Err("No app opens this.".to_owned()));
            a.open(&source, OpenAction::Launch, cx);
        });
        until(cx, &avatars, |a| a.problem() == Some("No app opens this."));
    }

    #[gpui::test]
    fn a_chat_picture_that_is_a_gif_is_never_handed_to_the_view(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        // Named as a PNG: what the bytes are decides.
        let gif = media.join("face.png");
        std::fs::write(&gif, b"GIF89a\x01\x00\x01\x00 and so on").unwrap();
        let url = gif.to_string_lossy().into_owned();
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        until(cx, &avatars, |a| a.refused() == 1);
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        assert_eq!(avatars.read_with(cx, |a, _| a.len()), 0);
        for _ in 0..5 {
            avatars.update(cx, |a, cx| a.get(&url, cx));
        }
        crate::store::testing::settle(cx, std::time::Duration::from_millis(100));
        assert_eq!(avatars.read_with(cx, |a, _| (a.refused(), a.len())), (1, 0));
        // As an attachment in a thread the same file is found: there the
        // app draws a GIF itself.
        let source = serde_json::json!({"id": "a1", "srcURL": url}).to_string();
        avatars.update(cx, |a, cx| a.attachment(&source, cx));
        until(cx, &avatars, |a| a.len() == 1);
        // An address that is, letter for letter, that attachment does not
        // get the attachment's file as a chat picture.
        assert_eq!(avatars.update(cx, |a, cx| a.get(&source, cx)), None);
    }

    #[gpui::test]
    fn a_chat_picture_that_cannot_be_checked_is_not_shown_yet(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        // Two bytes so far: the file may still be on its way.
        let file = media.join("half.png");
        std::fs::write(&file, b"GI").unwrap();
        let url = file.to_string_lossy().into_owned();
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        until(cx, &avatars, |a| a.tries.values().sum::<u8>() == 1);
        assert_eq!(avatars.read_with(cx, |a, _| (a.refused(), a.len())), (0, 0));
        // The rest arrived and it is a GIF: asked for again, and refused.
        std::fs::write(&file, b"GIF89a and the rest").unwrap();
        assert_eq!(avatars.update(cx, |a, cx| a.get(&url, cx)), None);
        until(cx, &avatars, |a| a.refused() == 1);
        assert_eq!(avatars.read_with(cx, |a, _| a.len()), 0);
    }
}
