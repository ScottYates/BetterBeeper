//! What the app asks of the window system beyond what gpui offers: moving
//! a window, and making one window another's own. Only Windows has these
//! here. On other systems they do nothing, so a docked results window
//! opens in its corner but does not follow the main window.
//!
//! The calls run on one thread of their own, in the order they were
//! asked for. They make the window system send messages to the window at
//! once, and gpui cannot take those while the app is in the middle of an
//! update.

use bb_core::window_bounds::Rect;
use gpui::Window;

/// Whether `move_to` moves anything on this system.
pub const CAN_MOVE: bool = cfg!(windows);

/// The window as the window system knows it.
pub fn native(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(windows)]
mod win {
    use std::sync::{Mutex, OnceLock, mpsc};

    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetClientRect, GetWindowLongPtrW, GetWindowRect,
        SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_APPWINDOW, WS_MAXIMIZEBOX,
    };

    type Job = Box<dyn FnOnce() + Send>;

    /// Runs a job after the ones asked for before it.
    pub fn later(job: impl FnOnce() + Send + 'static) {
        static JOBS: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
        let jobs = JOBS.get_or_init(|| {
            let (send, receive) = mpsc::channel::<Job>();
            std::thread::spawn(move || {
                for job in receive {
                    job();
                }
            });
            Mutex::new(send)
        });
        if let Ok(jobs) = jobs.lock() {
            let _ = jobs.send(Box::new(job));
        }
    }

    pub fn hwnd(native: isize) -> HWND {
        HWND(native as *mut core::ffi::c_void)
    }

    /// Puts the inside of the window, the part gpui draws in and reports,
    /// at this place and size, in the display's own pixels. The window
    /// system counts the frame around it in, so the frame is measured and
    /// added.
    pub unsafe fn place(native: isize, x: i32, y: i32, width: i32, height: i32) {
        let hwnd = hwnd(native);
        let (mut outer, mut inner, mut origin) =
            (RECT::default(), RECT::default(), POINT::default());
        unsafe {
            if GetWindowRect(hwnd, &mut outer).is_err()
                || GetClientRect(hwnd, &mut inner).is_err()
                || !ClientToScreen(hwnd, &mut origin).as_bool()
            {
                return;
            }
            let left = origin.x - outer.left;
            let top = origin.y - outer.top;
            let wider = (outer.right - outer.left) - (inner.right - inner.left);
            let taller = (outer.bottom - outer.top) - (inner.bottom - inner.top);
            let _ = SetWindowPos(
                hwnd,
                None,
                x - left,
                y - top,
                width + wider,
                height + taller,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Makes the window `owner`'s own, without a button on the taskbar and
    /// without a box to maximize it.
    pub unsafe fn adopt(native: isize, owner: isize) {
        let hwnd = hwnd(native);
        unsafe {
            // The taskbar looks at these only when a window is shown.
            let _ = ShowWindow(hwnd, SW_HIDE);
            let extended = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, extended & !(WS_EX_APPWINDOW.0 as isize));
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize));
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

/// `rect` in the display's own pixels. gpui counts in pixels of the
/// window's scale.
#[cfg(windows)]
fn scaled(window: &Window, rect: Rect) -> (i32, i32, i32, i32) {
    let scale = window.scale_factor();
    let to = |value: i32| (value as f32 * scale).round() as i32;
    (to(rect.x), to(rect.y), to(rect.width), to(rect.height))
}

/// Moves and sizes a window so that what gpui reports of it is `rect`.
pub fn move_to(window: &Window, rect: Rect) {
    #[cfg(windows)]
    {
        let Some(native) = native(window) else {
            return;
        };
        let (x, y, width, height) = scaled(window, rect);
        win::later(move || unsafe { win::place(native, x, y, width, height) });
    }
    #[cfg(not(windows))]
    {
        let _ = (window, rect);
    }
}

/// Makes `window` the own window of `owner`: it stays over it, goes away
/// with it, and has no button on the taskbar. Then puts it at `rect`.
pub fn adopt(window: &Window, owner: Option<isize>, rect: Rect) {
    #[cfg(windows)]
    {
        let Some(native) = native(window) else {
            return;
        };
        let (x, y, width, height) = scaled(window, rect);
        win::later(move || unsafe {
            if let Some(owner) = owner {
                win::adopt(native, owner);
            }
            win::place(native, x, y, width, height);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (window, owner, rect);
    }
}
