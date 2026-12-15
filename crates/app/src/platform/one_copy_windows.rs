//! One copy of the app at a time, on Windows. Not run here: it is
//! checked for types against the Windows API and built in CI. When a
//! second copy leaves and when it runs is decided in `model::one_copy`,
//! which is tested.
//!
//! The first copy holds a named mutex until its process ends. Windows
//! lets go of it then, however the process ended. A second copy finds
//! the first one's window (the hidden one that owns the icon in the
//! notification area, which every copy has) and posts it a message. The
//! first copy then shows its main window as a click on the icon would.
//!
//! The name is of the session: two people signed in to one machine each
//! have their copy.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW,
    RegisterWindowMessageW,
};
use windows::core::{PCWSTR, w};

use crate::model::one_copy::{Outcome, PAUSE_MS, TRIES, settle};

/// The class of the window every copy has. `tray_windows` makes it.
pub const WINDOW_CLASS: PCWSTR = w!("BetterBeeperRustTray");
/// The name of the message that asks a copy to show its main window.
const SHOW: PCWSTR = w!("BetterBeeperRust.ShowMainWindow");
const NAME: PCWSTR = w!("Local\\BetterBeeperRust.OneCopy");

/// The number of the message that asks a copy to show its main window.
/// Zero when Windows would not give one.
pub fn show_message() -> u32 {
    unsafe { RegisterWindowMessageW(SHOW) }
}

/// Takes the name, if no copy holds it. It is then held until the
/// process ends. When Windows cannot say, the name counts as taken by
/// this copy: a fault here must not keep the app from starting.
fn claim() -> bool {
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, NAME) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Another copy has it. This copy's hold on it is let go, so
            // that the name is free once that copy ends.
            let _ = CloseHandle(mutex);
            return false;
        }
        // Never closed: the hold lasts as long as the process.
        true
    }
}

/// Asks the copy that runs to show its main window. False when it has
/// no window to ask yet, or the message could not be posted.
fn ask() -> bool {
    unsafe {
        let message = show_message();
        if message == 0 {
            return false;
        }
        let Ok(window) = FindWindowW(WINDOW_CLASS, PCWSTR::null()) else {
            return false;
        };
        if window.is_invalid() {
            return false;
        }
        // This copy was just started by the user and may bring a window
        // to the front. It passes that on to the copy that runs.
        let mut process = 0u32;
        GetWindowThreadProcessId(window, Some(&mut process));
        if process != 0 {
            let _ = AllowSetForegroundWindow(process);
        }
        PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Called once, when the app starts. True when this copy is to run.
/// False when another copy runs and was asked to show its window: this
/// one then ends without opening anything.
pub fn this_copy_runs() -> bool {
    if claim() {
        return true;
    }
    settle(TRIES, ask, claim, || {
        std::thread::sleep(std::time::Duration::from_millis(PAUSE_MS))
    }) == Outcome::Run
}
