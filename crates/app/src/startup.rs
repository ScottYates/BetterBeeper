//! A record of how long the start takes, for measuring. When the
//! environment names a file in `BB_STARTUP_LOG`, each step of the start
//! adds a line with the milliseconds since the process began its work.
//! Without the variable nothing is written.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

pub const VARIABLE: &str = "BB_STARTUP_LOG";

static START: OnceLock<(Instant, Option<PathBuf>)> = OnceLock::new();

/// One line of the record.
pub fn line(step: &str, millis: u128) -> String {
    format!("{millis}\t{step}\n")
}

/// Notes that the start has reached `step`. The first call starts the
/// clock.
pub fn mark(step: &str) {
    let (began, file) = START.get_or_init(|| {
        let file = std::env::var_os(VARIABLE)
            .filter(|name| !name.is_empty())
            .map(PathBuf::from);
        (Instant::now(), file)
    });
    let Some(file) = file else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = file.write_all(line(step, began.elapsed().as_millis()).as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_the_milliseconds_then_the_step() {
        assert_eq!(line("window", 1303), "1303\twindow\n");
    }
}
