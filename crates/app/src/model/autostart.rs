//! Starting the app when the user signs in to Windows. The app writes
//! one value under the user's own "Run" key, and takes it out again
//! when the setting is turned off.

use std::path::Path;

/// The setting.
pub const KEY: &str = "startWithWindows";
pub const LABEL: &str = "Start when I sign in to Windows";
pub const HINT: &str = "Opens minimized. With the notification area icon on, it starts there.";
/// The name of the value under the Run key.
pub const VALUE_NAME: &str = "Better Beeper Rust";
/// The argument a start at sign-in carries: the window opens minimized.
pub const FLAG: &str = "--start-minimized";

/// The command Windows runs at sign-in: the program in quotes, and the
/// flag. Nothing for a path with a quote in it, which Windows does not
/// allow in a file name and which could not be written safely.
pub fn command(program: &Path) -> Option<String> {
    let program = program.to_str()?;
    if program.is_empty() || program.contains('"') {
        return None;
    }
    Some(format!("\"{program}\" {FLAG}"))
}

/// Whether the app was started at sign-in: the flag is its one argument.
pub fn started_minimized(args: &[std::ffi::OsString]) -> bool {
    matches!(args, [flag] if flag == FLAG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_quotes_the_program_and_asks_for_a_minimized_start() {
        assert_eq!(
            command(Path::new(
                r"C:\Program Files\Better Beeper Rust\Better Beeper Rust.exe"
            )),
            Some(
                r#""C:\Program Files\Better Beeper Rust\Better Beeper Rust.exe" --start-minimized"#
                    .to_owned()
            )
        );
        assert_eq!(command(Path::new("")), None);
        assert_eq!(command(Path::new("C:\\a\"b.exe")), None);
    }

    #[test]
    fn a_start_at_sign_in_is_known_by_its_one_argument() {
        let args = |list: &[&str]| -> Vec<std::ffi::OsString> {
            list.iter().map(std::ffi::OsString::from).collect()
        };
        assert!(started_minimized(&args(&["--start-minimized"])));
        assert!(!started_minimized(&args(&[])));
        assert!(!started_minimized(&args(&["--start-minimized", "x"])));
        assert!(!started_minimized(&args(&["--after-update"])));
    }
}
