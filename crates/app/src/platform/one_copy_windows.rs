//! One copy of the app at a time, on Windows. Not run here: it is
//! checked for types against the Windows API and built in CI. When a
//! second copy leaves and when it runs is decided in `model::one_copy`,
//! which is tested.
//!
//! The first copy holds a named mutex until its process ends. Windows
//! lets go of it then, however the process ended. A second copy finds
//! the first one's window (the hidden one that owns the icon in the
//! notification area, which every copy has) and sends it a message. The
//! first copy answers with `ANSWER` when its main window is there and
//! takes messages, and then shows it as a click on the icon would. A
//! copy that is ending or hangs gives no such answer, and neither does
//! an older version or another program with a window of that class.
//!
//! A copy the update helper starts never leaves. The copy it replaces
//! may still be ending, and would answer.
//!
//! The name is of the session: two people signed in to one machine each
//! have their copy.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowExW, GetWindowThreadProcessId, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW,
};
use windows::core::{PCWSTR, w};

use crate::model::one_copy::{Outcome, PAUSE_MS, TRIES, TRIES_AFTER_UPDATE, settle};

/// What a copy answers to the message when it will show its window.
pub const ANSWER: isize = 0x4242_0001;
/// How long an answer is waited for, in thousandths of a second.
const ANSWER_WAIT_MS: u32 = 500;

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

/// Takes a hold on the name whoever has it, until the process ends. A
/// copy that runs although another did not let go is then still found
/// by the next one.
fn hold() {
    unsafe {
        let _ = CreateMutexW(None, false, NAME);
    }
}

/// Asks the copy that runs to show its main window. True when one
/// answered that it will. Every window of the class is asked in turn.
fn ask() -> bool {
    unsafe {
        let message = show_message();
        if message == 0 {
            return false;
        }
        let mut last: Option<HWND> = None;
        // No more windows than could sensibly be there.
        for _ in 0..16 {
            let Ok(window) = FindWindowExW(None, last, WINDOW_CLASS, PCWSTR::null()) else {
                return false;
            };
            if window.is_invalid() {
                return false;
            }
            // This copy was just started by the user and may bring a
            // window to the front. It passes that on to the other copy.
            let mut process = 0u32;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process != 0 {
                let _ = AllowSetForegroundWindow(process);
            }
            let mut answer = 0usize;
            let sent = SendMessageTimeoutW(
                window,
                message,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                ANSWER_WAIT_MS,
                Some(&mut answer),
            );
            if sent.0 != 0 && answer as isize == ANSWER {
                return true;
            }
            last = Some(window);
        }
        false
    }
}

/// Called once, when the app starts. True when this copy is to run.
/// False when another copy runs and answered that it will show its
/// window: this one then ends without opening anything. `after_update`
/// says the update helper started this copy.
pub fn this_copy_runs(after_update: bool) -> bool {
    if claim() {
        return true;
    }
    let pause = || std::thread::sleep(std::time::Duration::from_millis(PAUSE_MS));
    let outcome = if after_update {
        settle(TRIES_AFTER_UPDATE, || false, claim, pause)
    } else {
        settle(TRIES, ask, claim, pause)
    };
    if outcome == Outcome::Leave {
        return false;
    }
    hold();
    true
}
