//! Video and sound through libmpv, the library of the mpv player. mpv
//! opens the file, decodes it, plays the sound and keeps the two in
//! step. What is done here is small: the library is loaded, a file is
//! handed to it, and each picture it has ready is fetched into memory
//! for the viewer to draw.
//!
//! The library is not linked into the program. It is loaded when the
//! first video is opened, from a file: `libmpv-2.dll` on Windows,
//! `libmpv.so.2` elsewhere. Without it nothing here works and the
//! viewer says so.
//!
//! The pictures come through mpv's software render interface: mpv scales
//! each one to the size asked for and writes it into memory given to it.
//! That costs processor time for large videos, and needs nothing from
//! the graphics card or from the window.
//!
//! A file is played as what it is said to be, a video, and as nothing
//! else. It reaches this code from a chat, so its contents are a
//! stranger's: mpv is told to read it with one demuxer only, which does
//! not follow a playlist or an edit list to other files or addresses,
//! and to load nothing that lies beside it.
//!
//! Three threads work for one player. mpv's own call the update
//! callback. The render thread fetches pictures and calls nothing of
//! mpv's but its render functions, as mpv asks. The event thread hears
//! what mpv reports: the video's size, how it is turned, and whether the
//! file could be played.

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One parameter of a call into mpv's render interface.
#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

const PARAM_END: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_SW_SIZE: c_int = 17;
const PARAM_SW_FORMAT: c_int = 18;
const PARAM_SW_STRIDE: c_int = 19;
const PARAM_SW_POINTER: c_int = 20;
/// The bit of `mpv_render_context_update` that says a picture is ready.
const UPDATE_FRAME: u64 = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_PROPERTY_CHANGE: c_int = 22;
/// The reason of an end of file that says the file could not be played.
const END_FILE_ERROR: c_int = 4;
/// The properties the event thread is told of, by the number it gave.
const WATCH_WIDTH: u64 = 1;
const WATCH_HEIGHT: u64 = 2;
const WATCH_TURN: u64 = 3;
const WATCH_ENDED: u64 = 4;
/// The turn of a video mpv has not told of yet. No picture is kept
/// until it is known: one fetched before would be shown lying down.
const TURN_UNKNOWN: u32 = u32::MAX;
/// How long the turn is waited for once the size is known. A file that
/// never tells is taken as not turned.
const TURN_WAIT: Duration = Duration::from_millis(500);

/// An event, as `mpv_wait_event` hands it over.
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

/// The data of a property change.
#[repr(C)]
struct EventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

/// The start of the data of an end of file.
#[repr(C)]
struct EventEndFile {
    reason: c_int,
    error: c_int,
}

type Handle = *mut c_void;
type RenderContext = *mut c_void;

/// The functions of libmpv that are used, found in the loaded library.
pub struct Library {
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(Handle),
    set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    get_property: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    observe_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, c_double) -> *mut Event,
    wakeup: unsafe extern "C" fn(Handle),
    render_create: unsafe extern "C" fn(*mut RenderContext, Handle, *mut RenderParam) -> c_int,
    render_set_update_callback:
        unsafe extern "C" fn(RenderContext, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render_update: unsafe extern "C" fn(RenderContext) -> u64,
    render_render: unsafe extern "C" fn(RenderContext, *mut RenderParam) -> c_int,
    render_free: unsafe extern "C" fn(RenderContext),
    /// Never unloaded. mpv has threads of its own that can still be
    /// winding down after it has been told to end; unloading the library
    /// under one of them takes the whole program down.
    _library: std::mem::ManuallyDrop<libloading::Library>,
}

impl Library {
    /// Loads libmpv from a file. The file is trusted: it runs as part of
    /// the program.
    pub fn load(file: &Path) -> Result<Arc<Library>, String> {
        unsafe {
            let library = libloading::Library::new(file)
                .map_err(|error| format!("{} could not be loaded: {error}", file.display()))?;
            macro_rules! find {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|error| format!("{} is missing from libmpv: {error}", $name))?
                };
            }
            Ok(Arc::new(Library {
                create: find!("mpv_create"),
                initialize: find!("mpv_initialize"),
                terminate_destroy: find!("mpv_terminate_destroy"),
                set_option_string: find!("mpv_set_option_string"),
                command: find!("mpv_command"),
                set_property_string: find!("mpv_set_property_string"),
                get_property: find!("mpv_get_property"),
                error_string: find!("mpv_error_string"),
                observe_property: find!("mpv_observe_property"),
                wait_event: find!("mpv_wait_event"),
                wakeup: find!("mpv_wakeup"),
                render_create: find!("mpv_render_context_create"),
                render_set_update_callback: find!("mpv_render_context_set_update_callback"),
                render_update: find!("mpv_render_context_update"),
                render_render: find!("mpv_render_context_render"),
                render_free: find!("mpv_render_context_free"),
                _library: std::mem::ManuallyDrop::new(library),
            }))
        }
    }

    fn error(&self, code: c_int) -> String {
        unsafe {
            let text = (self.error_string)(code);
            if text.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        }
    }
}

/// One picture of the video: four bytes a dot, blue first, opaque, rows
/// from the top.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// How far a file has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// mpv is still opening it.
    Opening,
    /// Pictures are coming.
    Playing,
    /// It plays and has no pictures: sound alone.
    NoPicture,
    /// It could not be played, and why.
    Failed(String),
}

/// What the threads and the player share.
struct Shared {
    /// Set by mpv when it has something new to draw, and at the end.
    wake: Mutex<bool>,
    woken: Condvar,
    stop: AtomicBool,
    /// The newest picture that has not been taken yet.
    frame: Mutex<Option<Frame>>,
    /// The video's size as mpv shows it, before it is turned: the width
    /// in the upper half and the height in the lower. Zero until known.
    size: AtomicU64,
    /// How far the pictures are to be turned clockwise, in degrees.
    turn: AtomicU32,
    /// How many pictures have been fetched.
    fetched: AtomicU64,
    /// The picture mpv has is to be fetched once more, though it is not
    /// new. Its size became known after it was announced, and a paused
    /// or one-picture file announces no other.
    again: AtomicBool,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> State {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or(State::Opening)
    }

    /// Moves on from opening. What a file has become, it stays.
    fn settle(&self, next: State) {
        if let Ok(mut state) = self.state.lock()
            && *state == State::Opening
        {
            *state = next;
        }
    }
}

/// mpv's handles, which mpv lets any thread use.
#[derive(Clone, Copy)]
struct Raw {
    handle: Handle,
    render: RenderContext,
}

unsafe impl Send for Raw {}
unsafe impl Sync for Raw {}

/// A file being played.
pub struct Player {
    library: Arc<Library>,
    raw: Raw,
    shared: Arc<Shared>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

/// How a player is set up.
pub struct Options {
    /// The largest picture to fetch, in dots. Larger videos are scaled
    /// down to fit, by mpv.
    pub largest: (u32, u32),
    /// Plays no sound at all, for tests on a machine with nothing to
    /// play it on.
    pub silent: bool,
    pub paused: bool,
    /// The part of the stored picture to fetch, where the file says its
    /// picture is a part of what it stores.
    pub crop: Option<crate::model::heif::Crop>,
}

unsafe extern "C" fn updated(shared: *mut c_void) {
    // Called by mpv from one of its threads. Nothing of mpv's may be
    // called from here: the render thread is woken and does the rest.
    let shared = unsafe { &*(shared as *const Shared) };
    if let Ok(mut wake) = shared.wake.lock() {
        *wake = true;
        shared.woken.notify_one();
    }
}

impl Player {
    /// Starts playing a file. `fresh` is called, from a thread of the
    /// player's own, whenever a new picture can be taken.
    pub fn open(
        library: Arc<Library>,
        file: &Path,
        options: Options,
        fresh: impl Fn() + Send + Sync + 'static,
    ) -> Result<Player, String> {
        let text = |text: &str| CString::new(text).map_err(|_| "text with a zero in it".to_owned());
        unsafe {
            let handle = (library.create)();
            if handle.is_null() {
                return Err("mpv could not be started".to_owned());
            }
            // From here on a failure lets go of what was made.
            let fail = |library: &Library, render: RenderContext, why: String| {
                if !render.is_null() {
                    (library.render_free)(render);
                }
                (library.terminate_destroy)(handle);
                Err(why)
            };
            let set = |name: &str, value: &str| -> Result<(), String> {
                let code = (library.set_option_string)(
                    handle,
                    text(name)?.as_ptr(),
                    text(value)?.as_ptr(),
                );
                if code < 0 {
                    return Err(format!("mpv option {name}: {}", library.error(code)));
                }
                Ok(())
            };
            let chosen = [
                // The pictures are fetched here; mpv opens no window.
                ("vo", "libmpv"),
                // Nothing of the user's own mpv set-up applies, and mpv
                // reads no keys and writes nothing to a terminal.
                ("config", "no"),
                ("terminal", "no"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("osc", "no"),
                ("osd-level", "0"),
                // The last picture stays at the end, to be played again.
                ("keep-open", "yes"),
                ("idle", "yes"),
                // Read as a media file and as nothing else: this demuxer
                // does not take a playlist or an edit list, which would
                // have mpv open other files and addresses, and what it
                // opens itself is held to files.
                ("demuxer", "lavf"),
                ("demuxer-lavf-o", "protocol_whitelist=[file]"),
                ("ordered-chapters", "no"),
                ("access-references", "no"),
                // Nothing that lies beside the file is loaded with it.
                ("sub-auto", "no"),
                ("audio-file-auto", "no"),
                ("cover-art-auto", "no"),
                ("autoload-files", "no"),
                // The pictures are turned here. mpv's software output
                // does not turn them, and faults on some that need it.
                ("video-rotate", "no"),
                ("pause", if options.paused { "yes" } else { "no" }),
            ];
            for (name, value) in chosen {
                if let Err(why) = set(name, value) {
                    return fail(&library, std::ptr::null_mut(), why);
                }
            }
            // mpv's own scripts (its controls, its console, its helper
            // for web addresses) are not used and are not started. A
            // build of mpv without them does not know these options, and
            // that is no failure.
            // Decoding on the graphics card where it can be done and
            // the pictures copied back, since they are fetched from
            // memory. mpv decodes in software where it cannot.
            let _ = set("hwdec", "auto-copy");
            // Only the part of the picture the file says is the picture.
            // An mpv too old to know this gives the whole of it.
            if let Some(crop) = &options.crop {
                let _ = set("video-crop", &crop.as_mpv());
            }
            // A sped-up voice keeps its pitch.
            let _ = set("audio-pitch-correction", "yes");
            for name in [
                "load-scripts",
                "load-osd-console",
                "load-stats-overlay",
                "load-auto-profiles",
                "ytdl",
            ] {
                let _ = set(name, "no");
            }
            if options.silent
                && let Err(why) = set("ao", "null")
            {
                return fail(&library, std::ptr::null_mut(), why);
            }
            let code = (library.initialize)(handle);
            if code < 0 {
                return fail(&library, std::ptr::null_mut(), library.error(code));
            }
            let mut render: RenderContext = std::ptr::null_mut();
            let api = c"sw";
            let mut params = [
                RenderParam {
                    kind: PARAM_API_TYPE,
                    data: api.as_ptr() as *mut c_void,
                },
                RenderParam {
                    kind: PARAM_END,
                    data: std::ptr::null_mut(),
                },
            ];
            let code = (library.render_create)(&mut render, handle, params.as_mut_ptr());
            if code < 0 {
                return fail(
                    &library,
                    std::ptr::null_mut(),
                    format!("mpv's pictures cannot be fetched: {}", library.error(code)),
                );
            }
            let shared = Arc::new(Shared {
                wake: Mutex::new(false),
                woken: Condvar::new(),
                stop: AtomicBool::new(false),
                again: AtomicBool::new(false),
                frame: Mutex::new(None),
                size: AtomicU64::new(0),
                turn: AtomicU32::new(TURN_UNKNOWN),
                fetched: AtomicU64::new(0),
                state: Mutex::new(State::Opening),
            });
            for (number, name, format) in [
                (WATCH_WIDTH, c"dwidth", FORMAT_INT64),
                (WATCH_HEIGHT, c"dheight", FORMAT_INT64),
                (WATCH_TURN, c"video-dec-params/rotate", FORMAT_INT64),
                (WATCH_ENDED, c"eof-reached", FORMAT_FLAG),
            ] {
                (library.observe_property)(handle, number, name.as_ptr(), format);
            }
            (library.render_set_update_callback)(
                render,
                Some(updated),
                Arc::as_ptr(&shared) as *mut c_void,
            );
            let raw = Raw { handle, render };
            let fresh = Arc::new(fresh);
            let render = std::thread::spawn({
                let (library, shared, fresh) = (library.clone(), shared.clone(), fresh.clone());
                let largest = options.largest;
                move || render_loop(&library, raw, &shared, largest, &*fresh)
            });
            let events = std::thread::spawn({
                let (library, shared) = (library.clone(), shared.clone());
                move || event_loop(&library, raw, &shared, &*fresh)
            });
            let player = Player {
                library,
                raw,
                shared,
                threads: vec![render, events],
            };
            let Some(path) = file.to_str() else {
                return Err("the file's name cannot be given to mpv".to_owned());
            };
            let (load, path) = (c"loadfile", text(path)?);
            let args = [load.as_ptr(), path.as_ptr(), std::ptr::null()];
            let code = (player.library.command)(handle, args.as_ptr());
            if code < 0 {
                return Err(format!(
                    "mpv could not open the file: {}",
                    player.library.error(code)
                ));
            }
            Ok(player)
        }
    }

    /// How far the file has come: still opening, playing, or not
    /// playable.
    pub fn state(&self) -> State {
        self.shared.state()
    }

    /// The newest picture, once.
    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.frame.lock().ok()?.take()
    }

    fn number(&self, name: &CStr) -> Option<f64> {
        let mut value: c_double = 0.0;
        let code = unsafe {
            (self.library.get_property)(
                self.raw.handle,
                name.as_ptr(),
                FORMAT_DOUBLE,
                &mut value as *mut c_double as *mut c_void,
            )
        };
        (code >= 0 && value.is_finite()).then_some(value)
    }

    fn flag(&self, name: &CStr) -> Option<bool> {
        let mut value: c_int = 0;
        let code = unsafe {
            (self.library.get_property)(
                self.raw.handle,
                name.as_ptr(),
                FORMAT_FLAG,
                &mut value as *mut c_int as *mut c_void,
            )
        };
        (code >= 0).then_some(value != 0)
    }

    fn set(&self, name: &CStr, value: &str) {
        if let Ok(value) = CString::new(value) {
            unsafe {
                (self.library.set_property_string)(self.raw.handle, name.as_ptr(), value.as_ptr());
            }
        }
    }

    /// How far into the file it is, in seconds.
    pub fn position(&self) -> f64 {
        self.number(c"time-pos").unwrap_or(0.0).max(0.0)
    }

    /// How long the file is, in seconds. Nothing until mpv knows.
    pub fn duration(&self) -> Option<f64> {
        self.number(c"duration").filter(|seconds| *seconds > 0.0)
    }

    pub fn paused(&self) -> bool {
        self.flag(c"pause").unwrap_or(false)
    }

    pub fn set_paused(&self, paused: bool) {
        self.set(c"pause", if paused { "yes" } else { "no" });
    }

    /// Whether the file has been played to its end.
    pub fn ended(&self) -> bool {
        self.flag(c"eof-reached").unwrap_or(false)
    }

    /// Goes to a place in the file, in seconds from its start.
    pub fn seek_to(&self, seconds: f64) {
        self.seek(seconds.max(0.0), c"absolute");
    }

    /// Goes forward or back by so many seconds.
    pub fn seek_by(&self, seconds: f64) {
        self.seek(seconds, c"relative");
    }

    fn seek(&self, seconds: f64, how: &CStr) {
        let Ok(amount) = CString::new(format!("{seconds:.3}")) else {
            return;
        };
        let name = c"seek";
        let args = [
            name.as_ptr(),
            amount.as_ptr(),
            how.as_ptr(),
            std::ptr::null(),
        ];
        unsafe {
            (self.library.command)(self.raw.handle, args.as_ptr());
        }
    }

    /// How fast it plays. 1 is the usual speed.
    pub fn speed(&self) -> f64 {
        self.number(c"speed").unwrap_or(1.0)
    }

    pub fn set_speed(&self, speed: f64) {
        self.set(c"speed", &format!("{:.2}", speed.clamp(0.25, 4.0)));
    }

    /// The loudness, from 0 to 100.
    pub fn volume(&self) -> f64 {
        self.number(c"volume").unwrap_or(100.0)
    }

    pub fn set_volume(&self, volume: f64) {
        self.set(c"volume", &format!("{:.0}", volume.clamp(0.0, 100.0)));
    }

    pub fn muted(&self) -> bool {
        self.flag(c"mute").unwrap_or(false)
    }

    pub fn set_muted(&self, muted: bool) {
        self.set(c"mute", if muted { "yes" } else { "no" });
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Paused first: mpv then has no picture under way, and letting go
        // of the render context does not wait for one.
        self.set_paused(true);
        // The threads are stopped before anything is let go: the render
        // context must not be in use then, and it goes before mpv does.
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(mut wake) = self.shared.wake.lock() {
            *wake = true;
            self.shared.woken.notify_one();
        }
        unsafe {
            (self.library.wakeup)(self.raw.handle);
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        unsafe {
            (self.library.render_set_update_callback)(self.raw.render, None, std::ptr::null_mut());
            (self.library.render_free)(self.raw.render);
            (self.library.terminate_destroy)(self.raw.handle);
        }
    }
}

/// A picture turned clockwise by a quarter, a half or three quarters of
/// a turn. `degrees` is 90, 180 or 270; anything else leaves it as it
/// is. Gives the picture with its new width and height.
pub fn turned(bgra: Vec<u8>, width: u32, height: u32, degrees: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (width as usize, height as usize);
    if bgra.len() != w * h * 4 || !matches!(degrees, 90 | 180 | 270) {
        return (bgra, width, height);
    }
    let (new_w, new_h) = if degrees == 180 { (w, h) } else { (h, w) };
    let mut out = vec![0u8; bgra.len()];
    for y in 0..new_h {
        for x in 0..new_w {
            // Where this dot of the turned picture was before.
            let (from_x, from_y) = match degrees {
                90 => (y, h - 1 - x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let (to, from) = ((y * new_w + x) * 4, (from_y * w + from_x) * 4);
            out[to..to + 4].copy_from_slice(&bgra[from..from + 4]);
        }
    }
    (out, new_w as u32, new_h as u32)
}

/// The size a video of `video` dots is fetched at: as it is, or scaled
/// down to fit within `largest` with its shape kept. Nothing for a size
/// that is none.
pub fn fetched_size(video: (u32, u32), largest: (u32, u32)) -> Option<(u32, u32)> {
    let (width, height) = video;
    if width == 0 || height == 0 || largest.0 == 0 || largest.1 == 0 {
        return None;
    }
    let scale = (f64::from(largest.0) / f64::from(width))
        .min(f64::from(largest.1) / f64::from(height))
        .min(1.0);
    let fit = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    Some((fit(width), fit(height)))
}

/// Fetches each picture mpv has ready, until the player is dropped. Only
/// mpv's render functions are called from here.
fn render_loop(
    library: &Library,
    raw: Raw,
    shared: &Shared,
    largest: (u32, u32),
    fresh: &dyn Fn(),
) {
    loop {
        {
            let Ok(mut wake) = shared.wake.lock() else {
                return;
            };
            while !*wake {
                wake = match shared.woken.wait(wake) {
                    Ok(wake) => wake,
                    Err(_) => return,
                };
            }
            *wake = false;
        }
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        unsafe {
            let new = (library.render_update)(raw.render) & UPDATE_FRAME != 0;
            let again = shared.again.swap(false, Ordering::SeqCst);
            if !new && !again {
                continue;
            }
            // The size the event thread was told of. Turned by a quarter,
            // the picture is fetched lying down and stood up after.
            let size = shared.size.load(Ordering::SeqCst);
            let video = ((size >> 32) as u32, size as u32);
            let turn = shared.turn.load(Ordering::SeqCst);
            let room = if matches!(turn, 90 | 270) {
                (largest.1, largest.0)
            } else {
                largest
            };
            // A picture that was announced is always fetched, or mpv
            // waits for it. Before the size is known it is fetched small
            // and not kept.
            let wanted = if turn == TURN_UNKNOWN {
                None
            } else {
                fetched_size(video, room)
            };
            let (width, height) = wanted.unwrap_or((16, 16));
            let mut size = [width as c_int, height as c_int];
            let mut stride: usize = width as usize * 4;
            let mut bgra = vec![0u8; stride * height as usize];
            let format = c"bgr0";
            let mut params = [
                RenderParam {
                    kind: PARAM_SW_SIZE,
                    data: size.as_mut_ptr() as *mut c_void,
                },
                RenderParam {
                    kind: PARAM_SW_FORMAT,
                    data: format.as_ptr() as *mut c_void,
                },
                RenderParam {
                    kind: PARAM_SW_STRIDE,
                    data: &mut stride as *mut usize as *mut c_void,
                },
                RenderParam {
                    kind: PARAM_SW_POINTER,
                    data: bgra.as_mut_ptr() as *mut c_void,
                },
                RenderParam {
                    kind: PARAM_END,
                    data: std::ptr::null_mut(),
                },
            ];
            if (library.render_render)(raw.render, params.as_mut_ptr()) < 0 || wanted.is_none() {
                continue;
            }
            // mpv leaves the fourth byte of each dot alone. The window
            // reads it as how solid the dot is.
            for dot in bgra.as_chunks_mut::<4>().0 {
                dot[3] = 0xff;
            }
            let (bgra, width, height) = turned(bgra, width, height, turn);
            if let Ok(mut frame) = shared.frame.lock() {
                *frame = Some(Frame {
                    width,
                    height,
                    bgra,
                });
            }
            shared.fetched.fetch_add(1, Ordering::SeqCst);
            shared.settle(State::Playing);
        }
        fresh();
    }
}

/// Hears what mpv reports about the file, until the player is dropped:
/// the video's size and how it is turned, for the render thread, and
/// whether the file could be played.
/// Takes a video whose turn mpv has not told of as not turned, and
/// has its picture asked for again.
fn assume_unturned(shared: &Shared) {
    if shared
        .turn
        .compare_exchange(TURN_UNKNOWN, 0, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        shared.again.store(true, Ordering::SeqCst);
        if let Ok(mut wake) = shared.wake.lock() {
            *wake = true;
            shared.woken.notify_one();
        }
    }
}

fn event_loop(library: &Library, raw: Raw, shared: &Shared, fresh: &dyn Fn()) {
    let mut loaded = false;
    // When the size became known while the turn was not.
    let mut sized_at: Option<Instant> = None;
    loop {
        // Woken sooner while the turn is waited for.
        let wait = if sized_at.is_some() { 0.1 } else { 1.0 };
        let event = unsafe { (library.wait_event)(raw.handle, wait) };
        if shared.stop.load(Ordering::SeqCst) || event.is_null() {
            return;
        }
        let size = shared.size.load(Ordering::SeqCst);
        let sized = size >> 32 != 0 && size & 0xffff_ffff != 0;
        if sized && shared.turn.load(Ordering::SeqCst) == TURN_UNKNOWN {
            if sized_at.get_or_insert_with(Instant::now).elapsed() >= TURN_WAIT {
                assume_unturned(shared);
            }
        } else {
            sized_at = None;
        }
        let event = unsafe { &*event };
        let before = shared.state();
        match event.id {
            EVENT_SHUTDOWN => return,
            EVENT_PROPERTY_CHANGE if !event.data.is_null() => {
                let change = unsafe { &*(event.data as *const EventProperty) };
                // A property that has no value now comes with no data.
                let number = (change.format == FORMAT_INT64 && !change.data.is_null())
                    .then(|| unsafe { *(change.data as *const i64) }.clamp(0, 16_384) as u64);
                let flag = (change.format == FORMAT_FLAG && !change.data.is_null())
                    .then(|| unsafe { *(change.data as *const c_int) } != 0);
                let size = shared.size.load(Ordering::SeqCst);
                match event.reply_userdata {
                    WATCH_WIDTH => shared.size.store(
                        (number.unwrap_or(0) << 32) | (size & 0xffff_ffff),
                        Ordering::SeqCst,
                    ),
                    WATCH_HEIGHT => shared.size.store(
                        (size & !0xffff_ffff) | number.unwrap_or(0),
                        Ordering::SeqCst,
                    ),
                    // Without a value it is not known, which is not the
                    // same as not turned.
                    WATCH_TURN => shared.turn.store(
                        number.map_or(TURN_UNKNOWN, |turn| turn as u32 % 360),
                        Ordering::SeqCst,
                    ),
                    // At its end without one picture fetched: a file with
                    // a video in it that cannot be shown.
                    WATCH_ENDED
                        if flag == Some(true)
                            && loaded
                            && shared.fetched.load(Ordering::SeqCst) == 0
                            && shared.state() == State::Opening =>
                    {
                        // A file of one picture is at its end at once,
                        // and the picture is fetched on another thread
                        // a moment later. It is waited for before the
                        // file is given up.
                        // At its end mpv has told all it will.
                        assume_unturned(shared);
                        let fetched = || shared.fetched.load(Ordering::SeqCst) > 0;
                        let stopping = || shared.stop.load(Ordering::SeqCst);
                        for _ in 0..ENDED_WAIT_STEPS {
                            if fetched() || stopping() {
                                break;
                            }
                            std::thread::sleep(ENDED_WAIT_STEP);
                        }
                        if !fetched() && !stopping() {
                            shared.settle(State::Failed(
                                "it has no pictures that can be shown".to_owned(),
                            ));
                        }
                    }
                    _ => {}
                }
                // The size or the turn is known now. A picture that was
                // announced before was fetched small and not kept; mpv
                // is asked for it once more.
                if matches!(
                    event.reply_userdata,
                    WATCH_WIDTH | WATCH_HEIGHT | WATCH_TURN
                ) && shared.fetched.load(Ordering::SeqCst) == 0
                {
                    shared.again.store(true, Ordering::SeqCst);
                    if let Ok(mut wake) = shared.wake.lock() {
                        *wake = true;
                        shared.woken.notify_one();
                    }
                }
            }
            EVENT_FILE_LOADED => {
                loaded = true;
                // A file with no video in it plays as sound alone.
                let mut track: i64 = 0;
                let has_video = unsafe {
                    (library.get_property)(
                        raw.handle,
                        c"vid".as_ptr(),
                        FORMAT_INT64,
                        &mut track as *mut i64 as *mut c_void,
                    )
                } >= 0;
                if !has_video {
                    shared.settle(State::NoPicture);
                }
            }
            EVENT_END_FILE if !event.data.is_null() => {
                let end = unsafe { &*(event.data as *const EventEndFile) };
                if end.reason == END_FILE_ERROR {
                    shared.settle(State::Failed(library.error(end.error)));
                } else if !loaded {
                    shared.settle(State::Failed("it is not a video".to_owned()));
                }
            }
            _ => {}
        }
        // The player's owner is told when the file has become something.
        if shared.state() != before {
            fresh();
        }
    }
}

/// The file libmpv is loaded from when the program carries none of its
/// own: the system's.
pub fn system_library() -> &'static Path {
    Path::new(if cfg!(windows) {
        "libmpv-2.dll"
    } else if cfg!(target_os = "macos") {
        "libmpv.2.dylib"
    } else {
        "libmpv.so.2"
    })
}

/// How long a file that is at its end is given to have its first
/// picture fetched: so many waits of this length. Three seconds.
const ENDED_WAIT_STEPS: u32 = 60;
const ENDED_WAIT_STEP: Duration = Duration::from_millis(50);

/// Reads the first picture of a file: a still picture of a kind the app
/// has no decoder for, or the start of a video. It is made to fit
/// inside `largest` and waited for no longer than `wait`. The file is
/// opened as the player opens one, as media and nothing else. This
/// blocks, and is not for the app's own thread.
pub fn still(
    library: Arc<Library>,
    file: &Path,
    largest: (u32, u32),
    wait: Duration,
) -> Result<Frame, String> {
    // A HEIC or AVIF may store more than its picture. The library does
    // not cut the rest off, so the part is read from the file and asked
    // for.
    let crop = {
        use std::io::Read;
        let mut head = Vec::new();
        std::fs::File::open(file)
            .and_then(|f| {
                f.take(crate::model::heif::HEAD_BYTES as u64)
                    .read_to_end(&mut head)
            })
            .ok()
            .and_then(|_| crate::model::heif::clean_part(&head))
    };
    still_cut(library, file, largest, wait, crop)
}

/// `still`, of this part of the stored picture.
fn still_cut(
    library: Arc<Library>,
    file: &Path,
    largest: (u32, u32),
    wait: Duration,
    crop: Option<crate::model::heif::Crop>,
) -> Result<Frame, String> {
    let (told, fresh) = std::sync::mpsc::channel::<()>();
    let player = Player::open(
        library,
        file,
        Options {
            largest,
            silent: true,
            paused: true,
            crop,
        },
        move || {
            let _ = told.send(());
        },
    )?;
    let deadline = Instant::now() + wait;
    loop {
        if let Some(frame) = player.take_frame() {
            return Ok(frame);
        }
        match player.state() {
            State::Failed(why) => return Err(why),
            State::NoPicture => return Err("it has no picture".to_owned()),
            State::Opening | State::Playing => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("it took too long to read".to_owned());
        }
        // Woken by mpv, and at least ten times a second.
        let _ = fresh.recv_timeout(left.min(Duration::from_millis(100)));
    }
}

#[cfg(test)]
/// The library the playing tests use: the one named by
/// `BB_MPV_TEST_LIB`, which must then load, or else the system's.
/// Without either nothing is played.
#[cfg(test)]
pub fn test_library() -> Option<Arc<Library>> {
    if let Some(named) = std::env::var_os("BB_MPV_TEST_LIB") {
        return Some(Library::load(Path::new(&named)).expect("the named libmpv loads"));
    }
    match Library::load(system_library()) {
        Ok(library) => Some(library),
        Err(_) => {
            eprintln!("libmpv is not installed here: nothing is played");
            None
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_video_is_fetched_no_larger_than_asked_and_in_its_shape() {
        assert_eq!(fetched_size((1920, 1080), (1280, 720)), Some((1280, 720)));
        assert_eq!(fetched_size((1920, 1080), (1000, 1000)), Some((1000, 563)));
        // A small video is not made larger, and a tall one fits by height.
        assert_eq!(fetched_size((160, 120), (1280, 720)), Some((160, 120)));
        assert_eq!(fetched_size((1080, 1920), (1280, 720)), Some((405, 720)));
        assert_eq!(fetched_size((0, 120), (1280, 720)), None);
        assert_eq!(fetched_size((4000, 1), (100, 100)), Some((100, 1)));
    }

    fn clip(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/platform/testdata")
            .join(name)
    }

    /// Opens a file without sound and waits until it is no longer
    /// opening, for ten seconds at most.
    fn settled(library: Arc<Library>, file: &Path) -> (Player, State) {
        let player = Player::open(
            library,
            file,
            Options {
                largest: (80, 80),
                silent: true,
                paused: false,
                crop: None,
            },
            || {},
        )
        .expect("mpv starts");
        let started = Instant::now();
        while player.state() == State::Opening && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let state = player.state();
        (player, state)
    }

    #[test]
    fn a_picture_is_turned_by_quarters() {
        // Two dots side by side: 1 on the left, 2 on the right.
        let picture = || vec![1, 1, 1, 1, 2, 2, 2, 2];
        // A quarter clockwise: the left dot is on top.
        assert_eq!(turned(picture(), 2, 1, 90), (picture(), 1, 2));
        // Three quarters: the right dot is on top.
        assert_eq!(
            turned(picture(), 2, 1, 270),
            (vec![2, 2, 2, 2, 1, 1, 1, 1], 1, 2)
        );
        assert_eq!(
            turned(picture(), 2, 1, 180),
            (vec![2, 2, 2, 2, 1, 1, 1, 1], 2, 1)
        );
        // Anything else, and a picture of the wrong length, stay.
        assert_eq!(turned(picture(), 2, 1, 45), (picture(), 2, 1));
        assert_eq!(turned(vec![1, 2, 3], 2, 1, 90), (vec![1, 2, 3], 2, 1));
        // Six dots, two rows of three, numbered 0 to 5.
        let six: Vec<u8> = (0..6u8).flat_map(|n| [n; 4]).collect();
        let (out, width, height) = turned(six, 3, 2, 90);
        let dots: Vec<u8> = out.as_chunks::<4>().0.iter().map(|dot| dot[0]).collect();
        assert_eq!((dots, width, height), (vec![3, 0, 4, 1, 5, 2], 2, 3));
    }

    /// The clip is stored 160 by 120 and marked to be shown turned by a
    /// quarter. mpv's own turning faults here, so it is turned in the app.
    #[test]
    fn a_clip_marked_as_turned_is_shown_standing_up() {
        let Some(library) = test_library() else {
            return;
        };
        let (player, state) = settled(library, &clip("turned.mp4"));
        assert_eq!(state, State::Playing);
        let started = Instant::now();
        let frame = loop {
            if let Some(frame) = player.take_frame() {
                break frame;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "no picture");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!((frame.width, frame.height), (60, 80));
        assert_eq!(frame.bgra.len(), 60 * 80 * 4);
    }

    #[test]
    fn a_file_with_sound_alone_is_reported_as_having_no_picture() {
        let Some(library) = test_library() else {
            return;
        };
        let (_player, state) = settled(library, &clip("sound.mp4"));
        assert_eq!(state, State::NoPicture);
    }

    #[test]
    fn a_file_that_is_no_video_and_a_missing_one_are_reported_as_failed() {
        let Some(library) = test_library() else {
            return;
        };
        let folder = tempfile::tempdir().unwrap();
        let text = folder.path().join("words.mp4");
        std::fs::write(&text, "these are words, not a video\n").unwrap();
        let (_player, state) = settled(library.clone(), &text);
        assert!(matches!(state, State::Failed(_)), "{state:?}");
        let (_player, state) = settled(library, &folder.path().join("gone.mp4"));
        assert!(matches!(state, State::Failed(_)), "{state:?}");
    }

    /// A playlist named like a video would have mpv fetch what it lists.
    /// It is not read as a playlist: nothing connects, and the other
    /// file it names is not played.
    #[test]
    fn a_playlist_named_like_a_video_opens_nothing_else() {
        let Some(library) = test_library() else {
            return;
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let folder = tempfile::tempdir().unwrap();
        let other = clip("clip.mp4");
        for list in [
            format!("#EXTM3U\nhttp://127.0.0.1:{port}/a.mp4\n"),
            format!("#EXTM3U\n{}\n", other.display()),
            format!("# mpv EDL v0\n{}\n", other.display()),
        ] {
            let file = folder.path().join("list.mp4");
            std::fs::write(&file, list).unwrap();
            let (player, state) = settled(library.clone(), &file);
            assert!(matches!(state, State::Failed(_)), "{state:?}");
            // Time for a fetch to have been started, had there been one.
            std::thread::sleep(Duration::from_millis(300));
            assert!(player.take_frame().is_none());
            assert!(listener.accept().is_err(), "mpv connected");
        }
    }

    /// A still picture of a kind the app has no decoder for is read
    /// through libmpv: here an AVIF of 64 by 48.
    #[test]
    fn the_first_picture_of_a_file_is_read_as_a_still() {
        let Some(library) = test_library() else {
            return;
        };
        let frame = still(
            library.clone(),
            &clip("still.avif"),
            (640, 640),
            Duration::from_secs(10),
        )
        .expect("the picture is read");
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(frame.bgra.len(), 64 * 48 * 4);
        // Made smaller to fit, never larger.
        let small = still(
            library.clone(),
            &clip("still.avif"),
            (32, 32),
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!((small.width, small.height), (32, 24));
        // Only the part asked for, when a file says its picture is a
        // part of what it stores.
        let part = still_cut(
            library.clone(),
            &clip("still.avif"),
            (640, 640),
            Duration::from_secs(10),
            Some(crate::model::heif::Crop {
                stored: (64, 48),
                width: 32,
                height: 24,
                left: 16,
                top: 12,
            }),
        )
        .unwrap();
        assert_eq!((part.width, part.height), (32, 24));
        // A video gives its first picture too.
        let first = still(
            library.clone(),
            &clip("clip.mp4"),
            (640, 640),
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!((first.width, first.height), (160, 120));
        // What is no picture, and a file with sound alone, give none.
        let folder = tempfile::tempdir().unwrap();
        let words = folder.path().join("words.heic");
        std::fs::write(&words, "these are words").unwrap();
        assert!(still(library.clone(), &words, (640, 640), Duration::from_secs(10)).is_err());
        assert!(
            still(
                library,
                &clip("sound.mp4"),
                (640, 640),
                Duration::from_secs(10)
            )
            .is_err()
        );
    }

    /// Plays the test clip through the real library, when this machine
    /// has one. It is two seconds of a test picture, 160 by 120, with a
    /// tone.
    #[test]
    fn the_clip_plays_through_libmpv_when_it_is_installed() {
        let Some(library) = test_library() else {
            return;
        };
        let clip = clip("clip.mp4");
        let (told, fresh) = std::sync::mpsc::channel::<()>();
        let player = Player::open(
            library,
            &clip,
            Options {
                largest: (80, 80),
                silent: true,
                paused: false,
                crop: None,
            },
            move || {
                let _ = told.send(());
            },
        )
        .expect("the clip opens");
        // Pictures arrive, scaled to fit what was asked for, and opaque.
        let started = Instant::now();
        let mut frames = 0;
        // A loaded machine may take many seconds to show the first
        // one: only the whole wait is limited, not the wait for each.
        while frames < 5 && started.elapsed() < Duration::from_secs(60) {
            let _ = fresh.recv_timeout(Duration::from_secs(1));
            if let Some(frame) = player.take_frame() {
                assert_eq!((frame.width, frame.height), (80, 60));
                assert_eq!(frame.bgra.len(), 80 * 60 * 4);
                assert!(
                    frame
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|dot| dot[3] == 0xff)
                );
                // The test picture is not one flat colour.
                assert!(
                    frame
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|dot| dot[..3] != frame.bgra[..3])
                );
                frames += 1;
            }
        }
        assert_eq!(frames, 5, "pictures were fetched");
        assert_eq!(player.state(), State::Playing);
        let length = player.duration().expect("the length is known");
        assert!((1.5..2.6).contains(&length), "{length} seconds");
        // Paused, the place stands still. A seek moves it.
        player.set_paused(true);
        assert!(player.paused());
        player.seek_to(1.0);
        let wait = Instant::now();
        while (player.position() - 1.0).abs() > 0.25 && wait.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            (player.position() - 1.0).abs() <= 0.25,
            "{}",
            player.position()
        );
        player.set_volume(40.0);
        assert_eq!(player.volume().round(), 40.0);
        player.set_muted(true);
        assert!(player.muted());
        // Played on, it comes to its end and stays there.
        player.set_paused(false);
        let wait = Instant::now();
        while !player.ended() && wait.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(player.ended());
        drop(player);
    }

    #[test]
    fn a_library_that_is_not_there_is_said_so() {
        let missing = Library::load(Path::new("/nowhere/libmpv-nothing.so"));
        assert!(missing.is_err_and(|why| why.contains("could not be loaded")));
    }
}
