//! The animated GIFs of the open chat: their frames and where each one is
//! in its animation. The rules are in `model::gif`.

use crate::model::gif::{self, Playback};
use gpui::{AppContext as _, Context, IntoElement, RenderImage, Styled, px};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A GIF that is played here.
#[derive(Clone)]
pub struct Player {
    pub image: Arc<RenderImage>,
    pub playback: Rc<RefCell<Playback>>,
}

/// What is known about a file that is called a GIF.
#[derive(Clone)]
pub enum State {
    /// Its frames are being read.
    Loading,
    /// Not an animation, not readable, or too large: an ordinary picture.
    Still,
    Playing(Player),
}

/// The frames of an animated GIF with how long each is shown. Nothing for
/// a file that is not a GIF, has one frame, cannot be read, or is larger
/// than `model::gif` allows.
pub fn decode(bytes: &[u8]) -> Option<(Arc<RenderImage>, Vec<Duration>)> {
    use image::AnimationDecoder as _;
    if image::guess_format(bytes).ok()? != image::ImageFormat::Gif {
        return None;
    }
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    // The size the file claims is checked before a frame is unpacked: two
    // frames of it have to fit, or it is not played here.
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    if !gif::fits(2, width, height) {
        return None;
    }
    let (mut frames, mut delays, mut unpacked) = (Vec::new(), Vec::new(), 0u64);
    for frame in decoder.into_frames() {
        let mut frame = frame.ok()?;
        let (width, height) = frame.buffer().dimensions();
        // Counted as the frames come, so a file that unpacks to far more
        // than it looks is given up on early.
        unpacked += u64::from(width) * u64::from(height) * 4;
        if unpacked > gif::MAX_UNPACKED {
            return None;
        }
        delays.push(Duration::from(frame.delay()));
        // The window draws BGRA.
        for pixel in frame.buffer_mut().as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        frames.push(frame);
    }
    if frames.len() < 2 {
        return None;
    }
    Some((Arc::new(RenderImage::new(frames)), delays))
}

pub struct GifPlayers {
    known: HashMap<PathBuf, State>,
    started: Instant,
}

impl Default for GifPlayers {
    fn default() -> Self {
        Self::new()
    }
}

impl GifPlayers {
    pub fn new() -> Self {
        Self {
            known: HashMap::new(),
            started: Instant::now(),
        }
    }

    /// The state of the GIF at `path`. The first question starts reading
    /// its frames, away from the window's thread.
    pub fn get(&mut self, path: &Path, cx: &mut Context<Self>) -> State {
        if let Some(state) = self.known.get(path) {
            return state.clone();
        }
        self.known.insert(path.to_owned(), State::Loading);
        let file = path.to_owned();
        let work = cx.background_spawn(async move {
            let size = std::fs::metadata(&file).ok()?.len();
            if size > gif::MAX_BYTES {
                return None;
            }
            decode(&std::fs::read(&file).ok()?)
        });
        let path = path.to_owned();
        cx.spawn(async move |this, cx| {
            let decoded = work.await;
            this.update(cx, |this, cx| {
                // Forgotten in the meantime: the chat was left.
                if !matches!(this.known.get(&path), Some(State::Loading)) {
                    return;
                }
                let state = match decoded {
                    Some((image, delays)) => State::Playing(Player {
                        image,
                        playback: Rc::new(RefCell::new(Playback::new(delays))),
                    }),
                    None => State::Still,
                };
                this.known.insert(path, state);
                cx.notify();
            })
            .ok();
        })
        .detach();
        State::Loading
    }

    /// The player of a GIF that is played here.
    pub fn player(&self, path: &Path) -> Option<&Player> {
        match self.known.get(path) {
            Some(State::Playing(player)) => Some(player),
            _ => None,
        }
    }

    /// The menu entry: pause, or play without end.
    pub fn toggle(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(player) = self.player(path) {
            player.playback.borrow_mut().toggle();
            cx.notify();
        }
    }

    /// Forgets every GIF and frees its frames. Called when the chat is left.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        for (_, state) in self.known.drain() {
            if let State::Playing(player) = state {
                cx.drop_image(player.image, None);
            }
        }
        cx.notify();
    }

    /// The clock the animations run on.
    pub fn started(&self) -> Instant {
        self.started
    }
}

/// The picture of a playing GIF, filling its box.
pub fn element(player: Player, started: Instant, radius: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (frame, again) = {
                let mut playback = player.playback.borrow_mut();
                let again = playback.seen(started.elapsed());
                (playback.frame(), again)
            };
            // The picture covers the box and keeps its proportions.
            let size = player.image.size(frame);
            let (iw, ih) = (size.width.0 as f32, size.height.0 as f32);
            let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if iw > 0.0 && ih > 0.0 {
                let scale = (bw / iw).max(bh / ih);
                let (w, h) = (iw * scale, ih * scale);
                let origin = gpui::point(
                    bounds.origin.x + px((bw - w) / 2.0),
                    bounds.origin.y + px((bh - h) / 2.0),
                );
                let image_bounds = gpui::Bounds::new(origin, gpui::size(px(w), px(h)));
                let _ = window.paint_image(
                    bounds,
                    image_bounds,
                    gpui::Corners::all(px(radius)),
                    player.image.clone(),
                    frame,
                    false,
                );
            }
            // Only a picture that is drawn asks for the next frame, so a
            // GIF that has scrolled out of sight does not run.
            if again {
                window.request_animation_frame();
            }
        },
    )
    .size_full()
}

#[cfg(test)]
/// A GIF of `frames` frames, each 4 by 3 and shown for 50 ms.
pub fn gif_bytes(frames: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .unwrap();
        for n in 0..frames {
            let picture =
                image::RgbaImage::from_pixel(4, 3, image::Rgba([n as u8 * 60, 10, 200, 255]));
            encoder
                .encode_frame(image::Frame::from_parts(
                    picture,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(50, 1),
                ))
                .unwrap();
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::until;
    use gpui::TestAppContext;

    #[test]
    fn an_animated_gif_gives_its_frames_and_their_times() {
        let (image, delays) = decode(&gif_bytes(3)).expect("an animation");
        assert_eq!(image.frame_count(), 3);
        assert_eq!(delays, vec![Duration::from_millis(50); 3]);
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (4, 3));
        // Blue and red change places: the window draws BGRA.
        assert_eq!(image.as_bytes(1).unwrap()[..4], [200, 10, 60, 255]);
    }

    #[test]
    fn what_is_not_an_animation_is_left_alone() {
        assert!(decode(&gif_bytes(1)).is_none());
        // A header that claims a picture of 24864 by 25710 and has no
        // frames: given up on at once, without making room for it.
        let began = Instant::now();
        assert!(decode(b"GIF89a and then nothing").is_none());
        assert!(began.elapsed() < Duration::from_secs(2));
        assert!(decode(b"").is_none());
        let mut png = Vec::new();
        image::RgbaImage::new(2, 2)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(decode(&png).is_none());
    }

    #[gpui::test]
    fn a_gif_is_read_once_and_then_played_paused_and_forgotten(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let (moving, still) = (folder.path().join("a.gif"), folder.path().join("b.gif"));
        std::fs::write(&moving, gif_bytes(3)).unwrap();
        std::fs::write(&still, gif_bytes(1)).unwrap();
        let players = cx.new(|_| GifPlayers::new());
        let first = players.update(cx, |players, cx| {
            let first = players.get(&moving, cx);
            players.get(&still, cx);
            players.get(&folder.path().join("missing.gif"), cx);
            first
        });
        assert!(matches!(first, State::Loading));
        until(cx, &players, |players| {
            !players
                .known
                .values()
                .any(|state| matches!(state, State::Loading))
        });
        players.update(cx, |players, cx| {
            assert!(matches!(players.get(&still, cx), State::Still));
            assert!(matches!(
                players.get(&folder.path().join("missing.gif"), cx),
                State::Still
            ));
            assert!(players.player(&still).is_none());
            let paused =
                |players: &GifPlayers| players.player(&moving).unwrap().playback.borrow().paused();
            assert!(!paused(players));
            players.toggle(&moving, cx);
            assert!(paused(players));
            players.toggle(&moving, cx);
            assert!(!paused(players));
            players.clear(cx);
            assert!(players.player(&moving).is_none());
            assert!(players.known.is_empty());
        });
    }
}
