//! What the app asks of the window system beyond what gpui offers: moving
//! a window, and making one window another's own. Only Windows has these
//! here. On other systems they do nothing, so a docked results window
//! opens in its corner but does not follow the main window.
//!
//! The calls run on a thread of their own. They make the window system
//! send messages to the window at once, and gpui cannot take those while
//! the app is in the middle of an update.

use bb_core::window_bounds::Rect;
use gpui::Window;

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

/// Moves and sizes a window. `rect` is in the pixels gpui counts in.
pub fn move_to(window: &Window, rect: Rect) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
        let Some(native) = native(window) else {
            return;
        };
        // The window system counts in the display's own pixels.
        let scale = window.scale_factor();
        let scaled = |value: i32| (value as f32 * scale).round() as i32;
        let (x, y, width, height) = (
            scaled(rect.x),
            scaled(rect.y),
            scaled(rect.width),
            scaled(rect.height),
        );
        std::thread::spawn(move || unsafe {
            let _ = SetWindowPos(
                HWND(native as *mut core::ffi::c_void),
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (window, rect);
    }
}

/// Makes `window` the own window of `owner`: it stays over it, goes away
/// with it, and has no button on the taskbar.
pub fn adopt(window: &Window, owner: Option<isize>) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, SW_HIDE, SW_SHOWNOACTIVATE,
            SetWindowLongPtrW, ShowWindow, WS_EX_APPWINDOW,
        };
        let (Some(native), Some(owner)) = (native(window), owner) else {
            return;
        };
        std::thread::spawn(move || unsafe {
            let hwnd = HWND(native as *mut core::ffi::c_void);
            // The taskbar looks at these only when a window is shown.
            let _ = ShowWindow(hwnd, SW_HIDE);
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_APPWINDOW.0 as isize));
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (window, owner);
    }
}
