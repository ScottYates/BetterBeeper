//! The video player: a window that plays one file. mpv does the playing
//! (`platform::mpv`); this window draws the pictures it hands over and
//! has the few controls: play and pause, a bar to go to a place, the
//! sound, and full screen. What the keys do and how times are written is
//! in `model::player`.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, FocusHandle, FontWeight, Global, InteractiveElement,
    IntoElement, ParentElement, PlatformDisplay, Render, RenderImage, StatefulInteractiveElement,
    Styled, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, px,
};

use crate::model::player::{
    AGAIN_GLYPH, Key, LOADING_TEXT, MUTED_GLYPH, PAUSE_GLYPH, PLAY_GLYPH, SOUND_GLYPH,
    SOUND_ONLY_TEXT, failed_text, fitted, key, place_at, played_share, times,
};
use crate::platform::mpv::{Library, Options, Player, State};
use crate::ui::theme::{color, tokens};
use bb_core::window_bounds::Rect;

/// The largest picture fetched from mpv. A larger video is scaled down
/// to this by mpv, which keeps the work of fetching and drawing each
/// picture small.
const LARGEST: (u32, u32) = (1280, 720);
/// How often the place in the file is read for the bar.
const TICK: Duration = Duration::from_millis(250);
/// The height of the bar of controls, and the room at its sides.
const BAR: f32 = 44.0;
const PAD: f32 = 14.0;

/// Gives libmpv, loading it if need be. It is run away from the app's
/// thread, because the first loading takes a moment.
pub type Load = Box<dyn FnOnce() -> Result<Arc<Library>, String> + Send>;

/// What the window does when there is no libmpv to play with.
pub enum Without {
    /// Says so in the window.
    Say,
    /// Closes, and hands the file to this instead.
    Hand(Rc<Opener>),
}

/// Something else that opens a file.
pub type Opener = dyn Fn(&Path, &mut App);

/// Takes the place the player's window is at, to keep it for the next
/// time a video is opened.
pub type Keep = Rc<dyn Fn(Rect, &mut App)>;

pub struct PlayerView {
    /// Where the window was last seen as a plain window, and whether
    /// that is still to be kept.
    place: Option<(Rect, bool)>,
    place_change: u64,
    keep: Option<Keep>,
    name: String,
    path: PathBuf,
    silent: bool,
    without: Without,
    /// Sends word from mpv's threads that there is something new.
    told: tokio::sync::mpsc::UnboundedSender<()>,
    /// The file being played. Nothing while libmpv is being loaded, and
    /// when the file could not be opened.
    player: Option<Player>,
    failed: Option<String>,
    /// The file plays and has no pictures.
    sound_only: bool,
    /// The newest picture, and its size in dots.
    picture: Option<(Arc<RenderImage>, (u32, u32))>,
    position: f64,
    duration: Option<f64>,
    paused: bool,
    ended: bool,
    muted: bool,
    /// The window's inside, as of the last draw.
    stage: (f32, f32),
    focus: FocusHandle,
}

impl PlayerView {
    /// Opens a file. The window is there at once and says it is opening;
    /// the playing starts when `load` has given libmpv. `silent` plays
    /// no sound, for tests.
    pub fn new(
        load: Load,
        path: &Path,
        name: String,
        silent: bool,
        without: Without,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // mpv says from threads of its own that a picture is ready, or
        // that the file has become something. The word is carried over
        // to the app's thread, which looks.
        let (told, mut fresh) = tokio::sync::mpsc::unbounded_channel::<()>();
        cx.spawn(async move |this, cx| {
            while fresh.recv().await.is_some() {
                if this.update(cx, |this, cx| this.take_picture(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let library = cx.background_executor().spawn(async move { load() }).await;
            this.update_in(cx, |this, window, cx| this.loaded(library, window, cx))
                .ok();
        })
        .detach();
        // The place in the file, for the bar.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.read_state(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        let size = window.viewport_size();
        PlayerView {
            place: None,
            place_change: 0,
            keep: None,
            name,
            path: path.to_owned(),
            silent,
            without,
            told,
            player: None,
            failed: None,
            sound_only: false,
            picture: None,
            position: 0.0,
            duration: None,
            paused: false,
            ended: false,
            muted: false,
            stage: (f32::from(size.width), f32::from(size.height)),
            focus,
        }
    }

    /// Has the window's place kept: once it has stayed still after a
    /// move or a change of size, and when the window closes. A window
    /// that fills the screen, or is maximized or minimized, is not kept.
    pub fn keep_place(&mut self, keep: Keep, window: &mut Window, cx: &mut Context<Self>) {
        self.keep = Some(keep);
        cx.observe_window_bounds(window, |this, window, cx| {
            let state = crate::ui::window::state_of(window);
            if state.maximized || state.minimized || state.fullscreen {
                return;
            }
            if this.place.map(|(rect, _)| rect) == Some(state.normal_bounds) {
                return;
            }
            this.place = Some((state.normal_bounds, true));
            this.place_change += 1;
            let change = this.place_change;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(crate::model::player::KEEP_DELAY_MS))
                    .await;
                this.update(cx, |this, cx| {
                    if this.place_change == change {
                        this.keep_now(cx);
                    }
                })
                .ok();
            })
            .detach();
        })
        .detach();
        // Closed straight after a move: kept as it goes.
        cx.on_release(|this, cx| this.keep_now(cx)).detach();
    }

    /// Hands on the place, if it has not been since it changed.
    fn keep_now(&mut self, cx: &mut App) {
        if let (Some((rect, true)), Some(keep)) = (self.place, self.keep.clone()) {
            self.place = Some((rect, false));
            keep(rect, cx);
        }
    }

    /// libmpv is there, or is not. With it the file is opened. Without
    /// it the window says so, or closes and hands the file on.
    fn loaded(
        &mut self,
        library: Result<Arc<Library>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = match library {
            Ok(library) => library,
            Err(why) => {
                match &self.without {
                    Without::Say => self.failed = Some(why),
                    Without::Hand(hand) => {
                        eprintln!("{}: videos are not played here: {why}", crate::PRODUCT);
                        let hand = hand.clone();
                        hand(&self.path, cx);
                        window.remove_window();
                    }
                }
                cx.notify();
                return;
            }
        };
        let told = self.told.clone();
        let opened = Player::open(
            library,
            &self.path,
            Options {
                largest: LARGEST,
                silent: self.silent,
                paused: false,
            },
            move || {
                let _ = told.send(());
            },
        );
        match opened {
            Ok(player) => self.player = Some(player),
            Err(why) => self.failed = Some(why),
        }
        cx.notify();
    }

    /// Looks at what mpv has new: whether the file could be played, and
    /// the newest picture. What the window kept of the picture before
    /// is let go.
    fn take_picture(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else {
            return;
        };
        match player.state() {
            State::Failed(why) => {
                self.failed = Some(why);
                self.player = None;
                cx.notify();
                return;
            }
            State::NoPicture if !self.sound_only => {
                self.sound_only = true;
                cx.notify();
            }
            State::NoPicture | State::Opening | State::Playing => {}
        }
        let Some(frame) = player.take_frame() else {
            return;
        };
        let size = (frame.width, frame.height);
        let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra) else {
            return;
        };
        let picture = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
        if let Some((old, _)) = self.picture.replace((picture, size)) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    fn read_state(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else {
            return;
        };
        let now = (
            player.position(),
            player.duration(),
            player.paused(),
            player.ended(),
            player.muted(),
        );
        if now
            != (
                self.position,
                self.duration,
                self.paused,
                self.ended,
                self.muted,
            )
        {
            (
                self.position,
                self.duration,
                self.paused,
                self.ended,
                self.muted,
            ) = now;
            cx.notify();
        }
    }

    pub fn has_picture(&self) -> bool {
        self.picture.is_some()
    }

    pub fn picture_size(&self) -> Option<(u32, u32)> {
        self.picture.as_ref().map(|(_, size)| *size)
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn sound_only(&self) -> bool {
        self.sound_only
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    pub fn duration(&self) -> Option<f64> {
        self.duration
    }

    /// Plays, or pauses. At the end of the file it starts again.
    pub fn play_pause(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else {
            return;
        };
        if self.ended || player.ended() {
            player.seek_to(0.0);
            player.set_paused(false);
        } else {
            player.set_paused(!player.paused());
        }
        self.read_state(cx);
    }

    pub fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.seek_by(seconds);
        }
        self.read_state(cx);
    }

    /// Goes to the place a press on the bar asks for: `at` is how far
    /// along the bar it was, from 0 to 1.
    pub fn seek_on_bar(&mut self, at: f32, cx: &mut Context<Self>) {
        if let (Some(player), Some(place)) = (&self.player, place_at(at, self.duration)) {
            player.seek_to(place);
        }
        self.read_state(cx);
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.set_muted(!player.muted());
        }
        self.read_state(cx);
    }

    pub fn change_volume(&mut self, by: f64, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.set_volume(player.volume() + by);
            // Turning the sound up is asking for sound.
            if by > 0.0 {
                player.set_muted(false);
            }
        }
        self.read_state(cx);
    }

    pub fn key(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key(name) {
            Some(Key::Close) if window.is_fullscreen() => window.toggle_fullscreen(),
            Some(Key::Close) => window.remove_window(),
            Some(Key::PlayPause) => self.play_pause(cx),
            Some(Key::Seek(seconds)) => self.seek_by(seconds, cx),
            Some(Key::Volume(by)) => self.change_volume(by, cx),
            Some(Key::Mute) => self.toggle_mute(cx),
            Some(Key::FullScreen) => window.toggle_fullscreen(),
            None => return false,
        }
        true
    }

    /// How far along the bar a point of the window is, from 0 to 1.
    fn along_bar(&self, x: f32) -> f32 {
        let width = (self.stage.0 - 2.0 * PAD).max(1.0);
        ((x - PAD) / width).clamp(0.0, 1.0)
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let size = window.viewport_size();
        self.stage = (f32::from(size.width), f32::from(size.height));
        // The pictures have the window above the controls.
        let stage = (self.stage.0, (self.stage.1 - BAR - 10.0).max(1.0));
        let note = |text: String| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(px(30.))
                .text_color(gpui::white().opacity(0.8))
                .child(text)
        };
        let shown = match (&self.failed, &self.picture) {
            (Some(why), _) => note(failed_text(why))
                .debug_selector(|| "player-failed".to_owned())
                .into_any_element(),
            (None, Some((picture, size))) => {
                let (left, top, w, h) = fitted(*size, stage);
                div()
                    .debug_selector(|| "player-picture".to_owned())
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .child(crate::ui::gif::still(picture.clone(), 0.))
                    .into_any_element()
            }
            (None, None) if self.sound_only => note(SOUND_ONLY_TEXT.to_owned())
                .debug_selector(|| "player-sound-only".to_owned())
                .into_any_element(),
            (None, None) => note(LOADING_TEXT.to_owned())
                .debug_selector(|| "player-opening".to_owned())
                .into_any_element(),
        };
        let button = |id: &'static str, glyph: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .flex_none()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(t.scaled(15.)))
                .hover(|style| style.bg(gpui::white().opacity(0.14)))
                .child(glyph)
        };
        let share = played_share(self.position, self.duration);
        let bar = div()
            .id("player-bar")
            .debug_selector(|| "player-bar".to_owned())
            .w_full()
            .h(px(10.))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    let at = this.along_bar(f32::from(event.position.x));
                    this.seek_on_bar(at, cx);
                }),
            )
            // Held and moved along the bar, the place follows.
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(gpui::MouseButton::Left) {
                    let at = this.along_bar(f32::from(event.position.x));
                    this.seek_on_bar(at, cx);
                }
            }))
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(gpui::white().opacity(0.25))
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(share))
                            .rounded(px(2.))
                            .bg(color(t.accent)),
                    ),
            );
        let controls = div()
            .flex_none()
            .px(px(PAD))
            .pb(px(4.))
            .bg(gpui::black())
            .text_color(gpui::white())
            .child(bar)
            .child(
                div()
                    .h(px(BAR - 10.0))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        button(
                            "player-play",
                            if self.ended {
                                AGAIN_GLYPH
                            } else if self.paused {
                                PLAY_GLYPH
                            } else {
                                PAUSE_GLYPH
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.play_pause(cx))),
                    )
                    .child(
                        div()
                            .debug_selector(|| "player-times".to_owned())
                            .flex_none()
                            .text_size(px(t.scaled(12.5)))
                            .child(times(self.position, self.duration)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(t.scaled(12.5)))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(gpui::white().opacity(0.7))
                            .child(self.name.clone()),
                    )
                    .child(
                        button(
                            "player-mute",
                            if self.muted { MUTED_GLYPH } else { SOUND_GLYPH },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
                    )
                    .child(
                        button("player-full", "\u{26F6}")
                            .on_click(|_, window, _| window.toggle_fullscreen()),
                    ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(gpui::black())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.key(&event.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("player-stage")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    // A click on the picture plays or pauses; two make
                    // the window fill the screen.
                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                        if event.click_count() >= 2 {
                            // The first click of the two paused or played:
                            // that is put back.
                            this.play_pause(cx);
                            window.toggle_fullscreen();
                        } else {
                            this.play_pause(cx);
                        }
                    }))
                    .child(shown),
            )
            .child(controls)
    }
}

/// The player window that is open, if one is. There is only ever one.
#[derive(Default)]
struct Open(Option<WindowHandle<PlayerView>>);

impl Global for Open {}

/// Where the app keeps its data, for the copy of libmpv it carries.
struct DataFolder(PathBuf);

impl Global for DataFolder {}

/// Reads the place that was kept for the player's window.
pub type Kept = Rc<dyn Fn(&App) -> Option<serde_json::Value>>;

/// How the player's place is kept from one video to the next: what
/// reads the kept place, and what keeps a new one.
pub struct Places {
    pub kept: Kept,
    pub keep: Keep,
}

impl Global for Places {}

/// Where the player's window opens: where it was left, if that is still
/// on a display, with that display. Otherwise at a size that suits a
/// video, in the middle of the display given.
pub fn opening_bounds(
    kept: Option<&serde_json::Value>,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &App,
) -> (Option<WindowBounds>, Option<gpui::DisplayId>) {
    let minimum = bb_core::window_bounds::Minimum {
        width: crate::model::player::MIN_SIZE.0,
        height: crate::model::player::MIN_SIZE.1,
    };
    let (placement, _) =
        crate::model::window::opening_with(kept, false, &crate::ui::window::displays(cx), minimum);
    if let Some(placement) = placement {
        return (
            Some(WindowBounds::Windowed(crate::ui::window::bounds_of(
                placement.rect,
            ))),
            cx.displays()
                .get(placement.display)
                .map(|display| display.id()),
        );
    }
    let bounds = display.as_ref().map(|display| {
        let area = display.visible_bounds();
        let size = gpui::size(
            px(960.).min(area.size.width * 0.9),
            px(600.).min(area.size.height * 0.9),
        );
        WindowBounds::Windowed(gpui::Bounds::centered_at(area.center(), size))
    });
    (bounds, display.map(|display| display.id()))
}

/// Tells the player where the app's data folder is, and has videos that
/// are opened from a chat played here. Until then none are.
pub fn install(data: PathBuf, cx: &mut App) {
    cx.set_global(DataFolder(data));
    cx.set_global(crate::store::avatars::PlayHere(Rc::new(|path, cx| {
        // On the display the app's window is on.
        let display = cx.active_display().or_else(|| cx.primary_display());
        open(path, display, cx)
    })));
}

/// Closes the player if one is open.
pub fn close(cx: &mut App) {
    if let Some(old) = cx.default_global::<Open>().0.take() {
        old.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Plays a file in the player's window, on the display the app is on. A
/// player that is already open is closed first. False when the file is
/// not one the player plays, or mpv is not there to play it: the caller
/// then opens it some other way.
pub fn open(path: &Path, display: Option<Rc<dyn PlatformDisplay>>, cx: &mut App) -> bool {
    if !crate::model::player::played_here(path) {
        return false;
    }
    let Some(data) = cx.try_global::<DataFolder>().map(|folder| folder.0.clone()) else {
        return false;
    };
    // A machine that is known to have no libmpv never shows a player.
    if matches!(crate::platform::mpv_source::known(), Some(Err(_))) {
        return false;
    }
    // Loading the library the first time unpacks it, which takes a
    // moment. The window is there meanwhile; should the loading fail,
    // it closes and the file goes to the system's app after all.
    let load: Load = Box::new(move || crate::platform::mpv_source::library(&data));
    let without = Without::Hand(Rc::new(|path, _| {
        if let Err(error) = open::that_detached(path) {
            eprintln!(
                "{}: could not open {}: {error}",
                crate::PRODUCT,
                path.display()
            );
        }
    }));
    close(cx);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let places = cx
        .try_global::<Places>()
        .map(|places| (places.kept.clone(), places.keep.clone()));
    let kept = places.as_ref().and_then(|(kept, _)| kept(cx));
    let (bounds, display_id) = opening_bounds(kept.as_ref(), display, cx);
    let keep = places.map(|(_, keep)| keep);
    let options = WindowOptions {
        display_id,
        window_bounds: bounds,
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(name.clone().into()),
            ..Default::default()
        }),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        window_min_size: Some(gpui::size(
            px(crate::model::player::MIN_SIZE.0 as f32),
            px(crate::model::player::MIN_SIZE.1 as f32),
        )),
        ..Default::default()
    };
    let path = path.to_owned();
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            if let Some(WindowBounds::Windowed(asked)) = bounds {
                crate::ui::window::hold_size(
                    window,
                    crate::ui::window::rect_of(asked),
                    crate::ui::window::HOLD_FRAMES,
                );
            }
            let mut view = PlayerView::new(load, &path, name, false, without, window, cx);
            if let Some(keep) = keep {
                view.keep_place(keep, window, cx);
            }
            view
        })
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => {
            cx.update(|cx| cx.default_global::<Open>().0 = Some(handle));
        }
        Err(error) => eprintln!(
            "{}: the player could not be opened: {error:#}",
            crate::PRODUCT
        ),
    })
    .detach();
    true
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::platform::mpv::test_library;

    /// Waits until the view is as asked, while its tasks keep running.
    fn wait(
        cx: &mut TestAppContext,
        window: gpui::WindowHandle<PlayerView>,
        what: &str,
        done: impl Fn(&PlayerView) -> bool,
    ) {
        cx.executor().allow_parking();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            // The test's clock stands still by itself: the timer that
            // reads the place in the file needs it moved.
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if window.read_with(cx, |view, _| done(view)).unwrap() {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "{what}: not reached");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn clip() -> PathBuf {
        named("clip.mp4")
    }

    fn named(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/platform/testdata")
            .join(name)
    }

    /// A window playing a file without sound, with this library.
    fn playing(
        library: Arc<Library>,
        file: &Path,
        cx: &mut TestAppContext,
    ) -> gpui::WindowHandle<PlayerView> {
        let file = file.to_owned();
        cx.add_window(move |window, cx| {
            PlayerView::new(
                Box::new(move || Ok(library)),
                &file,
                "a file".to_owned(),
                true,
                Without::Say,
                window,
                cx,
            )
        })
    }

    #[gpui::test]
    fn the_player_opens_where_it_was_left(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let first = cx.displays()[0].clone();
            let on = first.bounds();
            let x = f32::from(on.origin.x).round() as i32 + 30;
            let y = f32::from(on.origin.y).round() as i32 + 50;
            let saved = serde_json::json!({"x": x, "y": y, "width": 500, "height": 320});
            let (bounds, display) = opening_bounds(Some(&saved), Some(first.clone()), cx);
            let Some(WindowBounds::Windowed(bounds)) = bounds else {
                panic!("not a plain window");
            };
            assert_eq!(
                crate::ui::window::rect_of(bounds),
                Rect::from_value(&saved).unwrap()
            );
            assert_eq!(display, Some(first.id()));
            // Nothing kept: the usual size, in the middle of the display
            // the app is on.
            let (bounds, display) = opening_bounds(None, Some(first.clone()), cx);
            let Some(WindowBounds::Windowed(bounds)) = bounds else {
                panic!("not a plain window");
            };
            assert_eq!(bounds.center(), first.visible_bounds().center());
            assert_eq!(display, Some(first.id()));
        });
    }

    #[gpui::test]
    fn the_player_keeps_its_place_once_it_rests_and_when_it_closes(cx: &mut TestAppContext) {
        let kept = Rc::new(std::cell::RefCell::new(Vec::<Rect>::new()));
        let window = cx.add_window({
            let kept = kept.clone();
            move |window, cx| {
                let mut view = PlayerView::new(
                    Box::new(|| Err("no library".to_owned())),
                    &clip(),
                    "clip.mp4".to_owned(),
                    true,
                    Without::Say,
                    window,
                    cx,
                );
                view.keep_place(
                    Rc::new(move |rect, _: &mut App| kept.borrow_mut().push(rect)),
                    window,
                    cx,
                );
                view
            }
        });
        cx.run_until_parked();
        assert!(kept.borrow().is_empty());
        // Sized twice in a row: kept once, when it has rested.
        cx.simulate_window_resize(window.into(), gpui::size(px(640.), px(400.)));
        cx.run_until_parked();
        cx.simulate_window_resize(window.into(), gpui::size(px(700.), px(450.)));
        cx.run_until_parked();
        assert!(kept.borrow().is_empty());
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        assert_eq!(kept.borrow().len(), 1);
        assert_eq!(
            (kept.borrow()[0].width, kept.borrow()[0].height),
            (700, 450)
        );
        // Sized and closed at once: kept as it closes.
        cx.simulate_window_resize(window.into(), gpui::size(px(520.), px(330.)));
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        let last = *kept.borrow().last().unwrap();
        assert_eq!((last.width, last.height), (520, 330));
    }

    #[gpui::test]
    fn a_turned_video_is_drawn_standing_up(cx: &mut TestAppContext) {
        let Some(library) = test_library() else {
            return;
        };
        let window = playing(library, &named("turned.mp4"), cx);
        wait(cx, window, "a picture", |view| view.has_picture());
        assert_eq!(
            window.read_with(cx, |view, _| view.picture_size()).unwrap(),
            Some((120, 160))
        );
    }

    #[gpui::test]
    fn a_file_with_sound_alone_says_so_and_plays(cx: &mut TestAppContext) {
        let Some(library) = test_library() else {
            return;
        };
        let window = playing(library, &named("sound.mp4"), cx);
        wait(cx, window, "sound only", |view| view.sound_only());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("player-sound-only").is_some());
        assert!(vcx.debug_bounds("player-opening").is_none());
        // It plays: the length is known.
        wait(&mut vcx, window, "the length", |view| {
            view.duration().is_some()
        });
        assert!(
            window
                .read_with(&vcx, |view, _| view.failed().is_none())
                .unwrap()
        );
    }

    #[gpui::test]
    fn a_file_that_is_no_video_says_so_and_does_not_stay_opening(cx: &mut TestAppContext) {
        let Some(library) = test_library() else {
            return;
        };
        let folder = tempfile::tempdir().unwrap();
        let words = folder.path().join("words.mp4");
        std::fs::write(&words, "these are words, not a video\n").unwrap();
        let window = playing(library, &words, cx);
        wait(cx, window, "the failure", |view| view.failed().is_some());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("player-failed").is_some());
        assert!(vcx.debug_bounds("player-opening").is_none());
    }

    #[gpui::test]
    fn the_window_says_opening_while_libmpv_loads_and_hands_the_file_on_without_it(
        cx: &mut TestAppContext,
    ) {
        let handed = Rc::new(std::cell::RefCell::new(Vec::<PathBuf>::new()));
        let (go, wait_for_go) = std::sync::mpsc::channel::<()>();
        let window = cx.add_window({
            let handed = handed.clone();
            move |window, cx| {
                PlayerView::new(
                    // The loading takes as long as the test says, and
                    // then fails.
                    Box::new(move || {
                        let _ = wait_for_go.recv();
                        Err("no library".to_owned())
                    }),
                    &clip(),
                    "clip.mp4".to_owned(),
                    true,
                    Without::Hand(Rc::new(move |path, _| {
                        handed.borrow_mut().push(path.to_owned())
                    })),
                    window,
                    cx,
                )
            }
        });
        // The window is there and drawn before the loading is over.
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("player-opening").is_some());
        assert!(handed.borrow().is_empty());
        go.send(()).unwrap();
        vcx.executor().allow_parking();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while handed.borrow().is_empty() {
            vcx.run_until_parked();
            assert!(std::time::Instant::now() < deadline, "never handed on");
            std::thread::sleep(Duration::from_millis(5));
        }
        // The file went on to the other opener, once, and the window
        // closed.
        assert_eq!(*handed.borrow(), vec![clip()]);
        vcx.run_until_parked();
        assert!(window.read_with(&vcx, |_, _| ()).is_err());
    }

    #[gpui::test]
    fn a_video_plays_in_the_window_when_libmpv_is_installed(cx: &mut TestAppContext) {
        let Some(library) = test_library() else {
            return;
        };
        let window = playing(library, &clip(), cx);
        // Pictures arrive and are drawn in the clip's shape.
        wait(cx, window, "a picture", |view| view.has_picture());
        assert_eq!(
            window.read_with(cx, |view, _| view.picture_size()).unwrap(),
            Some((160, 120))
        );
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let picture = vcx
            .debug_bounds("player-picture")
            .expect("the picture is drawn");
        let shape = f32::from(picture.size.width) / f32::from(picture.size.height);
        assert!((shape - 160.0 / 120.0).abs() < 0.01, "{picture:?}");
        // The length is known after a moment, and the bar says it.
        wait(&mut vcx, window, "the length", |view| {
            view.duration().is_some()
        });
        // Space pauses. A press in the middle of the bar goes there, and
        // the left arrow then goes back towards the start.
        vcx.simulate_keystrokes("space");
        wait(&mut vcx, window, "paused", |view| view.paused());
        window
            .update(&mut vcx, |view, _, cx| view.seek_on_bar(0.5, cx))
            .unwrap();
        wait(&mut vcx, window, "the middle", |view| {
            (view.position() - 1.0).abs() < 0.3
        });
        vcx.simulate_keystrokes("left");
        wait(&mut vcx, window, "back at the start", |view| {
            view.position() < 0.3
        });
        // Escape closes the window, and with it the player.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(window.read_with(&vcx, |_, _| ()).is_err());
    }

    #[gpui::test]
    fn a_file_that_cannot_be_played_says_why(cx: &mut TestAppContext) {
        let window = cx.add_window(|window, cx| {
            PlayerView::new(
                Box::new(|| Err("no library".to_owned())),
                &clip(),
                "clip.mp4".to_owned(),
                true,
                Without::Say,
                window,
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, _| view.failed().map(str::to_owned))
                .unwrap(),
            Some("no library".to_owned())
        );
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("player-failed").is_some());
        // The keys still work on a window with nothing to play.
        vcx.simulate_keystrokes("space");
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(window.read_with(&vcx, |_, _| ()).is_err());
    }

    #[gpui::test]
    fn only_videos_are_taken_by_the_player(cx: &mut TestAppContext) {
        cx.update(|cx| {
            // No data folder is known yet: nothing is played here.
            assert!(!open(&clip(), None, cx));
            install(std::env::temp_dir(), cx);
            assert!(!open(Path::new("photo.png"), None, cx));
        });
    }
}
