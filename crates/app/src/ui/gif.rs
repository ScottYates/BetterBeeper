//! The GIFs of the open chat: their frames and where each one is in its
//! animation. The rules are in `model::gif`.
//!
//! Every picture file is asked about here before it is drawn, and a file
//! that is a GIF is never given to the plain picture element: that one
//! unpacks a GIF with no limit on memory or time, and a message can carry
//! any bytes. Here a GIF is unpacked within the limits of `model::gif`.

use crate::model::gif::{self, Playback};
use gpui::{AppContext as _, Context, Entity, IntoElement, RenderImage, Styled, px};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A GIF that is played here.
#[derive(Clone)]
pub struct Player {
    pub image: Arc<RenderImage>,
    pub playback: Rc<RefCell<Playback>>,
    /// When it was last drawn, on the players' clock.
    drawn: Rc<Cell<Duration>>,
}

/// What is known about a picture file.
#[derive(Clone)]
pub enum State {
    /// It is being read, or waits its turn.
    Loading,
    /// Not a GIF: the plain picture element draws it.
    NotGif,
    /// A GIF that cannot be read within the limits. It is named, not drawn.
    Refused,
    /// A GIF shown as one frame: it has only one, or it is too large to
    /// play. `whole` says the file was read to its end without a fault.
    Single {
        image: Arc<RenderImage>,
        whole: bool,
    },
    Playing {
        player: Player,
        whole: bool,
    },
}

/// What unpacking a file gave.
pub enum Decoded {
    NotGif,
    Refused,
    Single {
        image: Arc<RenderImage>,
        whole: bool,
    },
    Animation {
        image: Arc<RenderImage>,
        delays: Vec<Duration>,
        /// What the frames take in memory.
        bytes: u64,
        whole: bool,
    },
}

/// Unpacks a GIF within the limits of `model::gif`. With `first_only` it
/// stops after the first frame. A file that breaks off, or runs over a
/// limit, gives the frames before that.
pub fn decode(bytes: &[u8], first_only: bool) -> Decoded {
    use image::{AnimationDecoder as _, ImageDecoder as _};
    if image::guess_format(bytes).ok() != Some(image::ImageFormat::Gif) {
        return Decoded::NotGif;
    }
    let Ok(mut decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) else {
        return Decoded::Refused;
    };
    // A frame may claim any size of its own, whatever the picture's is.
    // The decoder is held to twice what the frames kept may take: it works
    // on one picture while the frame before it is still held.
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(gif::MAX_UNPACKED * 2);
    if decoder.set_limits(limits).is_err() {
        return Decoded::Refused;
    }
    let (width, height) = decoder.dimensions();
    let one = u64::from(width) * u64::from(height) * 4;
    if width == 0 || height == 0 || one > gif::MAX_UNPACKED {
        return Decoded::Refused;
    }
    let (mut frames, mut delays, mut unpacked) = (Vec::new(), Vec::new(), 0u64);
    let mut whole = true;
    for frame in decoder.into_frames() {
        // After a fault the decoder gives the same fault for ever.
        let Ok(mut frame) = frame else {
            whole = false;
            break;
        };
        let (w, h) = frame.buffer().dimensions();
        let size = u64::from(w) * u64::from(h) * 4;
        if !frames.is_empty()
            && (unpacked + size > gif::MAX_UNPACKED || frames.len() >= gif::MAX_FRAMES)
        {
            whole = false;
            break;
        }
        unpacked += size;
        delays.push(Duration::from(frame.delay()));
        // The window draws BGRA.
        for pixel in frame.buffer_mut().as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        frames.push(frame);
        if first_only {
            whole = false;
            break;
        }
    }
    match frames.len() {
        0 => Decoded::Refused,
        // Too large to play, or a still picture: the first frame.
        1 => Decoded::Single {
            image: Arc::new(RenderImage::new(frames)),
            whole,
        },
        _ if !whole && !first_only && delays.len() >= gif::MAX_FRAMES => {
            frames.truncate(1);
            Decoded::Single {
                image: Arc::new(RenderImage::new(frames)),
                whole,
            }
        }
        _ => Decoded::Animation {
            image: Arc::new(RenderImage::new(frames)),
            delays,
            bytes: unpacked,
            whole,
        },
    }
}

/// Reads the file at `path` as far as the limits allow.
fn read(path: &Path) -> Decoded {
    use std::io::Read as _;
    // A file that cannot be opened, or is too short to tell what it is,
    // is not passed on as "not a GIF": it may still be on its way.
    let Ok(mut file) = std::fs::File::open(path) else {
        return Decoded::Refused;
    };
    let mut head = [0u8; 6];
    if file.read_exact(&mut head).is_err() {
        return Decoded::Refused;
    }
    // Only a GIF is read whole here. Anything else is left alone.
    if !head.starts_with(b"GIF8") {
        return Decoded::NotGif;
    }
    let size = file.metadata().map(|data| data.len()).unwrap_or(u64::MAX);
    if size > gif::MAX_READ {
        return Decoded::Refused;
    }
    let mut bytes = head.to_vec();
    if file.take(gif::MAX_READ).read_to_end(&mut bytes).is_err() {
        return Decoded::Refused;
    }
    decode(&bytes, size > gif::MAX_BYTES)
}

/// What is kept for one file.
enum Slot {
    Known(State),
    /// Its frames were given up. They are read again when it is drawn.
    Evicted,
}

struct Entry {
    slot: Slot,
    /// What its frames take in memory.
    bytes: u64,
    /// Kept when the frames go, so a paused GIF stays paused.
    playback: Option<Rc<RefCell<Playback>>>,
    drawn: Rc<Cell<Duration>>,
}

pub struct GifPlayers {
    entries: HashMap<PathBuf, Entry>,
    /// Files waiting to be read. One is read at a time.
    queue: VecDeque<PathBuf>,
    busy: bool,
    /// When the next redraw is already asked for.
    wake: Option<Duration>,
    started: Instant,
}

impl Default for GifPlayers {
    fn default() -> Self {
        Self::new()
    }
}

/// More files than this, and what is remembered about them is dropped
/// when the chat is left.
const REMEMBERED: usize = 500;

impl GifPlayers {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            queue: VecDeque::new(),
            busy: false,
            wake: None,
            started: Instant::now(),
        }
    }

    /// The state of the picture file at `path`. The first question has it
    /// read, away from the window's thread.
    pub fn get(&mut self, path: &Path, cx: &mut Context<Self>) -> State {
        match self.entries.get_mut(path) {
            Some(Entry {
                slot: Slot::Known(state),
                ..
            }) => return state.clone(),
            Some(entry) => entry.slot = Slot::Known(State::Loading),
            None => {
                self.entries.insert(
                    path.to_owned(),
                    Entry {
                        slot: Slot::Known(State::Loading),
                        bytes: 0,
                        playback: None,
                        drawn: Rc::new(Cell::new(self.started.elapsed())),
                    },
                );
            }
        }
        self.queue.push_back(path.to_owned());
        self.pump(cx);
        State::Loading
    }

    /// Reads the next waiting file, if none is being read.
    fn pump(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(path) = self.queue.pop_front() else {
            return;
        };
        self.busy = true;
        let file = path.clone();
        let work = cx.background_spawn(async move { read(&file) });
        cx.spawn(async move |this, cx| {
            let decoded = work.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.store(path, decoded, cx);
                this.pump(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn store(&mut self, path: PathBuf, decoded: Decoded, cx: &mut Context<Self>) {
        // Forgotten in the meantime: the chat was left.
        if !matches!(
            self.entries.get(&path).map(|entry| &entry.slot),
            Some(Slot::Known(State::Loading))
        ) {
            if let Decoded::Single { image, .. } | Decoded::Animation { image, .. } = decoded {
                cx.drop_image(image, None);
            }
            return;
        }
        let incoming = match &decoded {
            Decoded::Animation { bytes, .. } => *bytes,
            _ => 0,
        };
        // The ones drawn longest ago make room.
        let held: Vec<(PathBuf, u64, Duration)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.bytes > 0)
            .map(|(path, entry)| (path.clone(), entry.bytes, entry.drawn.get()))
            .collect();
        for other in gif::evict(&held, incoming, gif::BUDGET) {
            self.give_up(&other, cx);
        }
        let Some(entry) = self.entries.get_mut(&path) else {
            return;
        };
        entry.drawn.set(self.started.elapsed());
        let state = match decoded {
            Decoded::NotGif => State::NotGif,
            Decoded::Refused => State::Refused,
            Decoded::Single { image, whole } => State::Single { image, whole },
            Decoded::Animation {
                image,
                delays,
                bytes,
                whole,
            } => {
                entry.bytes = bytes;
                let playback = entry
                    .playback
                    .get_or_insert_with(|| Rc::new(RefCell::new(Playback::new(delays))))
                    .clone();
                State::Playing {
                    player: Player {
                        image,
                        playback,
                        drawn: entry.drawn.clone(),
                    },
                    whole,
                }
            }
        };
        entry.slot = Slot::Known(state);
    }

    /// Lets the frames of one GIF go. Where it is in its animation stays.
    fn give_up(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get_mut(path) else {
            return;
        };
        if let Slot::Known(State::Playing { player, .. }) =
            std::mem::replace(&mut entry.slot, Slot::Evicted)
        {
            cx.drop_image(player.image, None);
        }
        entry.bytes = 0;
    }

    /// The player of a GIF that is played here.
    pub fn player(&self, path: &Path) -> Option<&Player> {
        match self.entries.get(path).map(|entry| &entry.slot) {
            Some(Slot::Known(State::Playing { player, .. })) => Some(player),
            _ => None,
        }
    }

    /// Whether the viewer, which uses the plain picture element, may be
    /// given this file: anything but a GIF that was refused, cut short or
    /// held to its first frame.
    pub fn safe_for_viewer(&self, path: &Path) -> bool {
        match self.entries.get(path).map(|entry| &entry.slot) {
            Some(Slot::Known(State::NotGif)) => true,
            Some(Slot::Known(State::Single { whole, .. } | State::Playing { whole, .. })) => *whole,
            _ => false,
        }
    }

    /// Whether this file is a GIF the chat holds whole, within its
    /// limits. The viewer may be given one whatever its name is.
    pub fn whole_gif(&self, path: &Path) -> bool {
        matches!(
            self.entries.get(path).map(|entry| &entry.slot),
            Some(Slot::Known(
                State::Single { whole: true, .. } | State::Playing { whole: true, .. }
            ))
        )
    }

    /// The menu entry: pause, or play without end.
    pub fn toggle(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(player) = self.player(path) {
            player.playback.borrow_mut().toggle();
            cx.notify();
        }
    }

    /// Lets all frames go. Called when the chat is left. A GIF that was
    /// paused is still paused when it is drawn again.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        let forget = self.entries.len() > REMEMBERED;
        for (path, mut entry) in std::mem::take(&mut self.entries) {
            match std::mem::replace(&mut entry.slot, Slot::Evicted) {
                Slot::Known(State::Playing { player, .. }) => cx.drop_image(player.image, None),
                Slot::Known(State::Single { image, .. }) => cx.drop_image(image, None),
                _ => {}
            }
            entry.bytes = 0;
            if !forget && entry.playback.is_some() {
                self.entries.insert(path, entry);
            }
        }
        cx.notify();
    }

    /// Asks for a redraw at `due` on the players' clock, unless one is
    /// already asked for by then.
    pub fn wake(&mut self, due: Duration, cx: &mut Context<Self>) {
        if self.wake.is_some_and(|already| already <= due) {
            return;
        }
        self.wake = Some(due);
        let wait = due.saturating_sub(self.started.elapsed());
        let timer = cx.background_executor().timer(wait);
        cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |this, cx| {
                // A later call may have asked for an earlier time. That
                // one's own timer does the waking.
                if this.wake == Some(due) {
                    this.wake = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The clock the animations run on.
    pub fn started(&self) -> Instant {
        self.started
    }
}

/// Paints one frame so that it covers `bounds` and keeps its proportions.
fn paint(
    image: &Arc<RenderImage>,
    frame: usize,
    radius: f32,
    bounds: gpui::Bounds<gpui::Pixels>,
    window: &mut gpui::Window,
) {
    let size = image.size(frame);
    let (iw, ih) = (size.width.0 as f32, size.height.0 as f32);
    let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if iw <= 0.0 || ih <= 0.0 {
        return;
    }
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
        image.clone(),
        frame,
        false,
    );
}

/// The most a picture may take unpacked to be made small for a chip.
const SMALL_FROM: u64 = 256 * 1024 * 1024;

/// A picture made small, to be shown in a square of `side` pixels: cut to
/// a square from its middle. Nothing when the bytes are no picture, or
/// one too large to unpack.
pub fn small(bytes: &[u8], side: u32) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(SMALL_FROM);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let mut small = picture
        .resize_to_fill(side, side, image::imageops::FilterType::Triangle)
        .into_rgba8();
    // The window draws BGRA.
    for pixel in small.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(small)])))
}

/// A GIF shown as one frame, filling its box.
pub fn still(image: Arc<RenderImage>, radius: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| paint(&image, 0, radius, bounds, window),
    )
    .size_full()
}

/// The picture of a playing GIF, filling its box.
pub fn element(player: Player, players: Entity<GifPlayers>, radius: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let now = players.read(cx).started.elapsed();
            player.drawn.set(now);
            let (frame, due, stopped) = {
                let mut playback = player.playback.borrow_mut();
                let was_playing = !playback.paused();
                let due = playback.seen(now);
                (playback.frame(), due, was_playing && playback.paused())
            };
            paint(&player.image, frame, radius, bounds, window);
            // Only a picture that is drawn asks for its next frame, so a
            // GIF that has scrolled out of sight does not run. The redraw
            // comes when the frame is due, not at the display's rate.
            if due.is_some() || stopped {
                let players = players.clone();
                window.on_next_frame(move |_, cx| {
                    players.update(cx, |players, cx| match due {
                        Some(due) => players.wake(due, cx),
                        // It stopped on its own in this drawing. What
                        // shows its state, such as the menu, is redrawn.
                        None => cx.notify(),
                    });
                });
            }
        },
    )
    .size_full()
}

/// A GIF of `frames` frames, each 4 by 3 and shown for `delay_ms`.
#[cfg(test)]
pub fn gif_bytes(frames: usize, delay_ms: u32) -> Vec<u8> {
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
                    image::Delay::from_numer_denom_ms(delay_ms, 1),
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

    /// A GIF by hand: a `canvas` size, then frames that each claim `frame`
    /// as their own size and carry one pixel of data.
    fn raw_gif(canvas: (u16, u16), frame: (u16, u16), frames: usize, trailer: bool) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend(canvas.0.to_le_bytes());
        bytes.extend(canvas.1.to_le_bytes());
        // A global table of two colours.
        bytes.extend([0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        for _ in 0..frames {
            // Graphic control: a delay of 5 hundredths.
            bytes.extend([0x21, 0xF9, 4, 0, 5, 0, 0, 0]);
            bytes.extend([0x2C, 0, 0, 0, 0]);
            bytes.extend(frame.0.to_le_bytes());
            bytes.extend(frame.1.to_le_bytes());
            bytes.extend([0, 2, 2, 0x4C, 0x01, 0]);
        }
        if trailer {
            bytes.push(0x3B);
        }
        bytes
    }

    fn frames_of(decoded: &Decoded) -> usize {
        match decoded {
            Decoded::Animation { image, .. } | Decoded::Single { image, .. } => image.frame_count(),
            _ => 0,
        }
    }

    #[test]
    fn an_animated_gif_gives_its_frames_and_their_times() {
        let Decoded::Animation {
            image,
            delays,
            bytes,
            whole,
        } = decode(&gif_bytes(3, 50), false)
        else {
            panic!("an animation");
        };
        assert_eq!(image.frame_count(), 3);
        assert_eq!(delays, vec![Duration::from_millis(50); 3]);
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (4, 3));
        assert_eq!(bytes, 3 * 4 * 3 * 4);
        assert!(whole);
        // Blue and red change places: the window draws BGRA.
        assert_eq!(image.as_bytes(1).unwrap()[..4], [200, 10, 60, 255]);
    }

    #[test]
    fn one_frame_is_a_still_picture_and_other_kinds_are_not_gifs() {
        assert!(matches!(
            decode(&gif_bytes(1, 50), false),
            Decoded::Single { whole: true, .. }
        ));
        // Asked for the first frame only: the file was not read to its end.
        assert!(matches!(
            decode(&gif_bytes(3, 50), true),
            Decoded::Single { whole: false, .. }
        ));
        assert!(matches!(decode(b"", false), Decoded::NotGif));
        let mut png = Vec::new();
        image::RgbaImage::new(2, 2)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(matches!(decode(&png, false), Decoded::NotGif));
    }

    #[test]
    fn a_file_that_claims_too_much_is_refused_at_once() {
        let began = Instant::now();
        // A picture of 24864 by 25710 with no frames.
        assert!(matches!(
            decode(b"GIF89a and then nothing", false),
            Decoded::Refused
        ));
        // A small picture whose one frame claims 60000 by 60000 of its
        // own: 14 GB if it were given room.
        assert!(matches!(
            decode(&raw_gif((10, 10), (60000, 60000), 1, true), false),
            Decoded::Refused
        ));
        // Nothing to draw.
        assert!(matches!(
            decode(&raw_gif((0, 0), (0, 0), 3, true), false),
            Decoded::Refused
        ));
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_gif_over_a_limit_is_held_to_what_fits() {
        // 4000 by 3000 is 48 MB a frame: the second does not fit in 64 MB.
        let decoded = decode(&raw_gif((4000, 3000), (1, 1), 50, true), false);
        assert!(matches!(decoded, Decoded::Single { whole: false, .. }));
        // More frames than are played: the first one is shown.
        let many = decode(&raw_gif((1, 1), (1, 1), gif::MAX_FRAMES + 5, true), false);
        assert!(matches!(many, Decoded::Single { whole: false, .. }));
        assert_eq!(frames_of(&many), 1);
    }

    #[test]
    fn a_file_that_breaks_off_gives_the_frames_before_that() {
        let began = Instant::now();
        // No trailer, then rubbish: the decoder would give the same fault
        // for ever.
        let mut cut = raw_gif((2, 2), (1, 1), 3, false);
        cut.extend(b"\xFF\xFF\xFF rubbish");
        let decoded = decode(&cut, false);
        assert!(matches!(decoded, Decoded::Animation { whole: false, .. }));
        assert_eq!(frames_of(&decoded), 3);
        let whole = raw_gif((2, 2), (1, 1), 3, true);
        let half = decode(&whole[..whole.len() - 12], false);
        assert!(frames_of(&half) >= 1);
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    fn settled(cx: &mut TestAppContext, players: &Entity<GifPlayers>) {
        until(cx, players, |players| {
            !players.busy
                && players.queue.is_empty()
                && !players
                    .entries
                    .values()
                    .any(|entry| matches!(entry.slot, Slot::Known(State::Loading)))
        });
    }

    #[gpui::test]
    fn a_gif_is_read_once_and_then_played_paused_and_let_go(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        std::fs::write(at("a.gif"), gif_bytes(3, 50)).unwrap();
        std::fs::write(at("b.gif"), gif_bytes(1, 50)).unwrap();
        // Named as a PNG, and one named as a GIF that is not one.
        std::fs::write(at("c.png"), gif_bytes(3, 50)).unwrap();
        std::fs::write(at("d.gif"), b"\x89PNG and so on").unwrap();
        std::fs::write(at("f.png"), b"GI").unwrap();
        std::fs::write(at("e.gif"), raw_gif((10, 10), (60000, 60000), 1, true)).unwrap();
        let players = cx.new(|_| GifPlayers::new());
        let first = players.update(cx, |players, cx| {
            for name in ["b.gif", "c.png", "d.gif", "e.gif", "f.png", "missing.gif"] {
                players.get(&at(name), cx);
            }
            players.get(&at("a.gif"), cx)
        });
        assert!(matches!(first, State::Loading));
        settled(cx, &players);
        players.update(cx, |players, cx| {
            assert!(matches!(
                players.get(&at("b.gif"), cx),
                State::Single { whole: true, .. }
            ));
            // What the bytes are decides, not the name.
            assert!(matches!(
                players.get(&at("c.png"), cx),
                State::Playing { .. }
            ));
            assert!(matches!(players.get(&at("d.gif"), cx), State::NotGif));
            assert!(matches!(players.get(&at("e.gif"), cx), State::Refused));
            // A file that cannot be read, or is too short to tell, is
            // not handed on as "not a GIF".
            assert!(matches!(
                players.get(&at("missing.gif"), cx),
                State::Refused
            ));
            assert!(matches!(players.get(&at("f.png"), cx), State::Refused));
            // The viewer is given what is not a GIF, and a GIF that was
            // read whole. A refused one it is not given.
            assert!(players.safe_for_viewer(&at("a.gif")));
            assert!(players.safe_for_viewer(&at("d.gif")));
            assert!(!players.safe_for_viewer(&at("e.gif")));
            assert!(!players.safe_for_viewer(&at("never-asked.gif")));

            let paused = |players: &GifPlayers| {
                players
                    .player(&at("a.gif"))
                    .unwrap()
                    .playback
                    .borrow()
                    .paused()
            };
            assert!(!paused(players));
            players.toggle(&at("a.gif"), cx);
            assert!(paused(players));
            // The chat is left: the frames go.
            players.clear(cx);
            assert!(players.player(&at("a.gif")).is_none());
            // Drawn again: read again, and still paused.
            assert!(matches!(players.get(&at("a.gif"), cx), State::Loading));
        });
        settled(cx, &players);
        players.update(cx, |players, _| {
            assert!(
                players
                    .player(&at("a.gif"))
                    .expect("read again")
                    .playback
                    .borrow()
                    .paused()
            );
        });
    }

    #[gpui::test]
    fn the_gifs_drawn_longest_ago_give_up_their_frames(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        // 2000 by 2000 is 16 MB a frame. Three frames each: 48 MB a file,
        // so the sixth does not fit in the 256 MB all may take.
        for n in 0..6 {
            std::fs::write(
                at(&format!("{n}.gif")),
                raw_gif((2000, 2000), (1, 1), 3, true),
            )
            .unwrap();
        }
        let players = cx.new(|_| GifPlayers::new());
        for n in 0..6 {
            players.update(cx, |players, cx| {
                players.get(&at(&format!("{n}.gif")), cx);
            });
            settled(cx, &players);
        }
        players.update(cx, |players, cx| {
            let total: u64 = players.entries.values().map(|entry| entry.bytes).sum();
            assert!(total <= gif::BUDGET, "{total}");
            assert!(players.player(&at("0.gif")).is_none(), "the oldest went");
            assert!(players.player(&at("5.gif")).is_some());
            // Asked for again, it is read again.
            assert!(matches!(players.get(&at("0.gif"), cx), State::Loading));
        });
        settled(cx, &players);
        players.update(cx, |players, _| {
            assert!(players.player(&at("0.gif")).is_some());
            let total: u64 = players.entries.values().map(|entry| entry.bytes).sum();
            assert!(total <= gif::BUDGET, "{total}");
        });
    }

    #[gpui::test]
    fn a_redraw_is_asked_for_once_when_the_frame_is_due(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let players = cx.new(|_| GifPlayers::new());
        let woken = Rc::new(Cell::new(0));
        let count = woken.clone();
        let _watch = cx.update(|cx| cx.observe(&players, move |_, _| count.set(count.get() + 1)));
        players.update(cx, |players, cx| {
            let now = players.started.elapsed();
            // Two pictures ask for the same time, and one for a later one.
            players.wake(now + Duration::from_millis(40), cx);
            players.wake(now + Duration::from_millis(40), cx);
            players.wake(now + Duration::from_millis(400), cx);
        });
        // The window's timers run on the test's clock.
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert_eq!(woken.get(), 1);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(woken.get(), 1, "the later time was left to the redraw");
    }
}
