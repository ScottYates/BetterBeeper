//! Pictures of kinds the app has no decoder for (HEIC, AVIF), read
//! through libmpv and kept as drawable pictures for the chat.
//!
//! A file is looked at once, off the app's thread: what it is by its
//! first bytes, and if it is of such a kind, its picture. Every other
//! file is "not ours" and drawn as before. A picture that comes out
//! shaped unlike what the message said is not shown: a file made of
//! tiles could come out as one tile.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, RenderImage};

use crate::model::thread::Sniffed;
use crate::platform::mpv::Library;

/// Gives libmpv, loading it if need be. Run off the app's thread.
pub type Load = Arc<dyn Fn() -> Result<Arc<Library>, String> + Send + Sync>;

/// The most a picture is read at, in dots, each way.
pub const LARGEST: u32 = 640;
/// How long a picture is waited for.
const WAIT: Duration = Duration::from_secs(15);
/// The most pictures kept. Each can take 1.6 MB.
pub const MOST: usize = 48;

#[derive(Clone)]
pub enum Still {
    /// Being looked at.
    Loading,
    /// Not a kind that is read here: drawn as any picture is.
    NotOurs,
    /// Read, with its size in dots.
    Ready(Arc<RenderImage>, (u32, u32)),
    /// Of such a kind, and not readable.
    Failed,
}

pub struct Stills {
    load: Option<Load>,
    known: HashMap<PathBuf, (Still, u64)>,
    clock: u64,
}

/// Whether a picture of this size can be the one the message told of:
/// of about its shape. With no size told, any is taken.
pub fn plausible(told: Option<(u32, u32)>, got: (u32, u32)) -> bool {
    let Some((w, h)) = told.filter(|(w, h)| *w > 0 && *h > 0) else {
        return got.0 > 0 && got.1 > 0;
    };
    if got.0 == 0 || got.1 == 0 {
        return false;
    }
    let (told, got) = (w as f32 / h as f32, got.0 as f32 / got.1 as f32);
    // A picture stored on its side is told of either way round.
    let near = |a: f32, b: f32| (a / b - 1.0).abs() < 0.06;
    near(told, got) || near(1.0 / told, got)
}

impl Stills {
    /// `load` gives libmpv. Without it nothing is read here.
    pub fn new(load: Option<Load>) -> Self {
        Stills {
            load,
            known: HashMap::new(),
            clock: 0,
        }
    }

    /// What is known of a file, starting the look at it when it is new.
    /// `told` is the size the message gave.
    pub fn get(&mut self, path: &Path, told: Option<(u32, u32)>, cx: &mut Context<Self>) -> Still {
        self.clock += 1;
        if let Some((still, used)) = self.known.get_mut(path) {
            *used = self.clock;
            return still.clone();
        }
        let Some(load) = self.load.clone() else {
            return Still::NotOurs;
        };
        self.known
            .insert(path.to_owned(), (Still::Loading, self.clock));
        let file = path.to_owned();
        let work = cx.background_spawn({
            let file = file.clone();
            async move {
                match crate::store::avatars::sniff_file(&file) {
                    Sniffed::Other("heic" | "avif") => {}
                    _ => return Still::NotOurs,
                }
                let frame = load().and_then(|library| {
                    crate::platform::mpv::still(library, &file, (LARGEST, LARGEST), WAIT)
                });
                let Ok(frame) = frame else {
                    return Still::Failed;
                };
                let size = (frame.width, frame.height);
                if !plausible(told, size) {
                    return Still::Failed;
                }
                match image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra) {
                    Some(buffer) => Still::Ready(
                        Arc::new(RenderImage::new([image::Frame::new(buffer)])),
                        size,
                    ),
                    None => Still::Failed,
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let still = work.await;
            this.update(cx, |this, cx| {
                let at = this.clock;
                this.known.insert(file, (still, at));
                this.trim(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Still::Loading
    }

    /// Lets go of the pictures used longest ago when there are too many.
    fn trim(&mut self, cx: &mut Context<Self>) {
        let mut held: Vec<(u64, PathBuf)> = self
            .known
            .iter()
            .filter(|(_, (still, _))| matches!(still, Still::Ready(..)))
            .map(|(path, (_, used))| (*used, path.clone()))
            .collect();
        if held.len() <= MOST {
            return;
        }
        held.sort();
        let over = held.len() - MOST;
        for (_, path) in held.into_iter().take(over) {
            if let Some((Still::Ready(image, _), _)) = self.known.remove(&path) {
                cx.drop_image(image, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[test]
    fn a_picture_shaped_unlike_what_was_told_is_not_taken() {
        // A photo of 4032 by 3024 read at 640 by 480.
        assert!(plausible(Some((4032, 3024)), (640, 480)));
        // Told of on its side.
        assert!(plausible(Some((3024, 4032)), (640, 480)));
        // One square tile of it.
        assert!(!plausible(Some((4032, 3024)), (512, 512)));
        // Nothing told: anything with a size.
        assert!(plausible(None, (512, 512)));
        assert!(plausible(Some((0, 0)), (512, 512)));
        assert!(!plausible(None, (0, 5)));
        assert!(!plausible(Some((4, 3)), (0, 0)));
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/platform/testdata")
            .join(name)
    }

    fn settled(
        cx: &mut TestAppContext,
        stills: &gpui::Entity<Stills>,
        path: &Path,
        told: Option<(u32, u32)>,
    ) -> Still {
        cx.executor().allow_parking();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let still = stills.update(cx, |stills, cx| stills.get(path, told, cx));
            if !matches!(still, Still::Loading) {
                return still;
            }
            assert!(std::time::Instant::now() < deadline, "never settled");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[gpui::test]
    fn an_avif_is_read_through_libmpv_and_other_files_are_left_alone(cx: &mut TestAppContext) {
        let Some(library) = crate::platform::mpv::test_library() else {
            return;
        };
        let load: Load = Arc::new(move || Ok(library.clone()));
        let stills = cx.new(|_| Stills::new(Some(load)));
        // The fixture is 64 by 48.
        match settled(cx, &stills, &fixture("still.avif"), Some((640, 480))) {
            Still::Ready(_, size) => assert_eq!(size, (64, 48)),
            _ => panic!("the picture was not read"),
        }
        // A video, which the chat does not draw as a picture, a file
        // that is not there, and words are not ours.
        assert!(matches!(
            settled(cx, &stills, &fixture("clip.mp4"), None),
            Still::NotOurs
        ));
        assert!(matches!(
            settled(cx, &stills, &fixture("gone.heic"), None),
            Still::NotOurs
        ));
        // Told of as tall and narrow, which it is not: not shown.
        let folder = tempfile::tempdir().unwrap();
        let copy = folder.path().join("copy");
        std::fs::copy(fixture("still.avif"), &copy).unwrap();
        assert!(matches!(
            settled(cx, &stills, &copy, Some((100, 900))),
            Still::Failed
        ));
        // Of such a kind by its first bytes, and nothing behind them.
        let broken = folder.path().join("broken.heic");
        let mut bytes = b"\x00\x00\x00\x18ftypheic".to_vec();
        bytes.extend([0u8; 64]);
        std::fs::write(&broken, bytes).unwrap();
        assert!(matches!(settled(cx, &stills, &broken, None), Still::Failed));
    }

    #[gpui::test]
    fn without_libmpv_every_file_is_drawn_as_before(cx: &mut TestAppContext) {
        let stills = cx.new(|_| Stills::new(None));
        let still = stills.update(cx, |stills, cx| {
            stills.get(&fixture("still.avif"), None, cx)
        });
        assert!(matches!(still, Still::NotOurs));
    }
}
