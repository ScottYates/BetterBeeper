//! Desktop notifications on Windows.
//!
//! Windows shows a notification under the name registered for the
//! application id that sent it. The Electron app's installer registers
//! its id with a shortcut. This app has no installer yet, so it registers
//! a name for its own id for the current user when it starts. The id is
//! not the Electron app's: the two run side by side, and a notification
//! must say which of them it came from.

use tauri_winrt_notification::{Duration, Toast as WindowsToast};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::HSTRING;

use crate::model::notify::Toast;
use crate::store::notifier::Toaster;

/// The application id notifications are sent under.
pub const APP_ID: &str = "com.yates.better-beeper.rust";

/// Shows notifications and sends the chat of a clicked one to `clicks`.
pub struct WindowsToaster {
    clicks: UnboundedSender<String>,
}

impl WindowsToaster {
    /// Registers the application's name with Windows and makes the
    /// toaster. A failed registration is not an error here: Windows then
    /// drops the notifications, and nothing else depends on them.
    pub fn new(name: &str, clicks: UnboundedSender<String>) -> WindowsToaster {
        let key = format!("Software\\Classes\\AppUserModelId\\{APP_ID}");
        if let Ok(key) = windows_registry::CURRENT_USER.create(key) {
            let _ = key.set_string("DisplayName", name);
        }
        // The taskbar groups the window under the same id.
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID));
        }
        WindowsToaster { clicks }
    }
}

impl Toaster for WindowsToaster {
    fn show(&self, toast: &Toast) {
        let clicks = self.clicks.clone();
        let chat_id = toast.chat_id.clone();
        let mut shown = WindowsToast::new(APP_ID)
            .title(&toast.title)
            .text1(&toast.body)
            .duration(Duration::Short)
            .on_activated(move |_| {
                let _ = clicks.send(chat_id.clone());
                Ok(())
            });
        if toast.silent {
            shown = shown.sound(None);
        }
        // Best effort, as in the Electron app.
        let _ = shown.show();
    }
}
