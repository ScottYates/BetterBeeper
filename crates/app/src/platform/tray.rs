//! The icon in the notification area as the session knows it: the text
//! and the picture are made here from `model`, and handed to the thread
//! in `tray_windows` that owns the icon.

use gpui::App;

use crate::model::taskbar::{BADGE_SIZE, badge_label, badge_mask, badge_pixels};
use crate::platform::tray_windows::{Handle, Picture};
use crate::store::tray::Tray;

pub struct WindowsTray(pub Handle);

impl Tray for WindowsTray {
    fn set(&self, on: bool, unread: u32, _: &mut App) {
        let tip = crate::model::tray::tip(crate::PRODUCT, unread);
        // With something unread the icon is the count, as on the taskbar
        // button. With nothing unread it is the app's own icon.
        let picture = badge_label(unread).map(|label| {
            let pixels = badge_pixels(&label);
            let mask = badge_mask(&pixels);
            Picture {
                pixels,
                mask,
                size: BADGE_SIZE as i32,
            }
        });
        // Only a message to the icon's thread: nothing here waits.
        self.0.set(on, tip, picture);
    }
}
