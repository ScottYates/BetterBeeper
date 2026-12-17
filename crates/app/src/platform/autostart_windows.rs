//! The value under the user's "Run" key that starts the app at sign-in.
//! Not run here: it is checked for types against the Windows API and
//! built in CI. What the value says is decided in `model::autostart`,
//! which is tested.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::model::autostart::VALUE_NAME;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// Writes the value, or takes it out when there is no command. The
/// user's own key is used: nothing here needs an administrator.
pub fn set(command: Option<&str>) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_SET_VALUE, &mut key)
            != ERROR_SUCCESS
        {
            return;
        }
        let name = HSTRING::from(VALUE_NAME);
        match command {
            Some(command) => {
                // The text with its ending zero, as bytes.
                let wide: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
                let bytes: Vec<u8> = wide.iter().flat_map(|unit| unit.to_le_bytes()).collect();
                let _ = RegSetValueExW(key, &name, Some(0), REG_SZ, Some(&bytes));
            }
            None => {
                let _ = RegDeleteValueW(key, &name);
            }
        }
        let _ = RegCloseKey(key);
    }
}
