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

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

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

/// What the render thread and the player share.
struct Shared {
    /// Set by mpv when it has something new to draw, and at the end.
    wake: Mutex<bool>,
    woken: Condvar,
    stop: AtomicBool,
    /// The newest picture that has not been taken yet.
    frame: Mutex<Option<Frame>>,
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
    thread: Option<std::thread::JoinHandle<()>>,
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
        fresh: impl Fn() + Send + 'static,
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
                frame: Mutex::new(None),
            });
            (library.render_set_update_callback)(
                render,
                Some(updated),
                Arc::as_ptr(&shared) as *mut c_void,
            );
            let raw = Raw { handle, render };
            let thread = std::thread::spawn({
                let (library, shared) = (library.clone(), shared.clone());
                let largest = options.largest;
                move || render_loop(&library, raw, &shared, largest, &fresh)
            });
            let player = Player {
                library,
                raw,
                shared,
                thread: Some(thread),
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

    /// Whether the file has pictures. A sound file has none.
    pub fn has_video(&self) -> bool {
        self.number(c"dwidth").is_some_and(|width| width > 0.0)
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
        // The render thread is stopped first: the render context must
        // not be in use when it is let go, and it goes before mpv does.
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(mut wake) = self.shared.wake.lock() {
            *wake = true;
            self.shared.woken.notify_one();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe {
            (self.library.render_set_update_callback)(self.raw.render, None, std::ptr::null_mut());
            (self.library.render_free)(self.raw.render);
            (self.library.terminate_destroy)(self.raw.handle);
        }
    }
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

/// Fetches each picture mpv has ready, until the player is dropped.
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
            if (library.render_update)(raw.render) & UPDATE_FRAME == 0 {
                continue;
            }
            let side = |name: &CStr| {
                let mut value: i64 = 0;
                let code = (library.get_property)(
                    raw.handle,
                    name.as_ptr(),
                    FORMAT_INT64,
                    &mut value as *mut i64 as *mut c_void,
                );
                if code >= 0 {
                    value.clamp(0, 16_384) as u32
                } else {
                    0
                }
            };
            // The size the video is to be shown at, its dots made square.
            let Some((width, height)) = fetched_size((side(c"dwidth"), side(c"dheight")), largest)
            else {
                continue;
            };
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
            if (library.render_render)(raw.render, params.as_mut_ptr()) < 0 {
                continue;
            }
            // mpv leaves the fourth byte of each dot alone. The window
            // reads it as how solid the dot is.
            for dot in bgra.as_chunks_mut::<4>().0 {
                dot[3] = 0xff;
            }
            if let Ok(mut frame) = shared.frame.lock() {
                *frame = Some(Frame {
                    width,
                    height,
                    bgra,
                });
            }
        }
        fresh();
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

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

    /// Plays the test clip through the real library, when this machine
    /// has one. It is two seconds of a test picture, 160 by 120, with a
    /// tone.
    #[test]
    fn the_clip_plays_through_libmpv_when_it_is_installed() {
        let Ok(library) = Library::load(system_library()) else {
            eprintln!("libmpv is not installed here: nothing is played");
            return;
        };
        let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/testdata/clip.mp4");
        let (told, fresh) = std::sync::mpsc::channel::<()>();
        let player = Player::open(
            library,
            &clip,
            Options {
                largest: (80, 80),
                silent: true,
                paused: false,
            },
            move || {
                let _ = told.send(());
            },
        )
        .expect("the clip opens");
        // Pictures arrive, scaled to fit what was asked for, and opaque.
        let started = Instant::now();
        let mut frames = 0;
        while frames < 5 && started.elapsed() < Duration::from_secs(20) {
            if fresh.recv_timeout(Duration::from_secs(5)).is_err() {
                break;
            }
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
        assert!(player.has_video());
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
