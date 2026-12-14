//! The taskbar button on Windows: the unread badge as an overlay icon and
//! the flashing. Not tested and not run here; the picture and every rule
//! are in `model::taskbar`, which is.
//!
//! The calls go to the shell and may wait on another process, and Windows
//! hands out window messages while they wait. So they are made from a task
//! of their own and never from inside an update of the app.

use std::ffi::c_void;

use gpui::App;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, FLASHW_ALL, FLASHW_STOP, FLASHWINFO, FlashWindowEx, HICON,
    ICONINFO,
};
use windows::core::{PCWSTR, w};

use crate::model::taskbar::{BADGE_SIZE, badge_label, badge_mask, badge_pixels};
use crate::store::taskbar::Taskbar;

/// The main window's button.
pub struct WindowsTaskbar {
    /// The window's handle, kept as a number so it can go into a task.
    hwnd: isize,
}

impl WindowsTaskbar {
    /// Nothing when the window is not a Windows window.
    pub fn for_window(window: &gpui::Window) -> Option<WindowsTaskbar> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(WindowsTaskbar {
                hwnd: handle.hwnd.get(),
            }),
            _ => None,
        }
    }
}

fn set_badge(hwnd: HWND, count: u32) -> windows::core::Result<()> {
    unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        let Some(label) = badge_label(count) else {
            return taskbar.SetOverlayIcon(hwnd, HICON(std::ptr::null_mut()), PCWSTR::null());
        };
        let pixels = badge_pixels(&label);
        let size = BADGE_SIZE as i32;
        let colour = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr() as *const c_void));
        // The picture's own alpha says what shows. The mask says the same
        // for anything that draws the icon without alpha.
        let mask_bits = badge_mask(&pixels);
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const c_void));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: colour,
        };
        let icon = CreateIconIndirect(&info);
        let _ = DeleteObject(HGDIOBJ(colour.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let icon = icon?;
        let set = taskbar.SetOverlayIcon(hwnd, icon, w!("Unread messages"));
        let _ = DestroyIcon(icon);
        set
    }
}

fn set_flash(hwnd: HWND, on: bool) {
    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd,
        // As Electron's flashFrame: four flashes, after which the button
        // stays lit until the window comes to the front.
        dwFlags: if on { FLASHW_ALL } else { FLASHW_STOP },
        uCount: if on { 4 } else { 0 },
        dwTimeout: 0,
    };
    unsafe {
        let _ = FlashWindowEx(&info);
    }
}

impl Taskbar for WindowsTaskbar {
    fn badge(&self, count: u32, cx: &mut App) {
        let hwnd = self.hwnd;
        cx.spawn(async move |_| {
            // Best effort: a button without a badge is no failure to report.
            let _ = set_badge(HWND(hwnd as *mut c_void), count);
        })
        .detach();
    }

    fn flash(&self, on: bool, cx: &mut App) {
        let hwnd = self.hwnd;
        cx.spawn(async move |_| set_flash(HWND(hwnd as *mut c_void), on))
            .detach();
    }
}
