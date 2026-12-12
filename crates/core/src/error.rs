//! The one error type the crate returns.

use serde_json::Value;

/// Why a call into the core failed.
///
/// The messages are the ones the Electron app showed, so a toast reads the
/// same in both.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Not connected to Beeper yet.")]
    Unauthenticated,
    #[error("Beeper did not respond in time.")]
    Timeout,
    #[error(
        "Could not reach Beeper Desktop at {base_url}. Is it running with the Desktop API enabled?"
    )]
    Unreachable { base_url: String, cause: String },
    #[error("{message}")]
    Http {
        status: u16,
        message: String,
        body: Option<Value>,
    },
    #[error("{message}")]
    Auth { code: String, message: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}

impl Error {
    /// A short machine-readable name, the `code` the JavaScript errors carried.
    pub fn code(&self) -> String {
        match self {
            Error::Unauthenticated => "unauthenticated".into(),
            Error::Timeout => "timeout".into(),
            Error::Unreachable { .. } => "unreachable".into(),
            Error::Http { status, .. } => format!("http_{status}"),
            Error::Auth { code, .. } => code.clone(),
            Error::Io(_) => "io".into(),
            Error::Sqlite(_) => "sqlite".into(),
            Error::Json(_) => "json".into(),
            Error::Other(_) => "error".into(),
        }
    }

    pub fn other(message: impl Into<String>) -> Self {
        Error::Other(message.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_errors_are_coded_by_status() {
        let err = Error::Http {
            status: 404,
            message: "Not found".into(),
            body: None,
        };
        assert_eq!(err.code(), "http_404");
    }

    #[test]
    fn fixed_codes() {
        assert_eq!(Error::Unauthenticated.code(), "unauthenticated");
        assert_eq!(Error::Timeout.code(), "timeout");
        let unreachable = Error::Unreachable {
            base_url: "http://localhost:23373".into(),
            cause: "refused".into(),
        };
        assert_eq!(unreachable.code(), "unreachable");
        let auth = Error::Auth {
            code: "state_mismatch".into(),
            message: "x".into(),
        };
        assert_eq!(auth.code(), "state_mismatch");
    }

    #[test]
    fn unreachable_message_matches_the_electron_app() {
        let err = Error::Unreachable {
            base_url: "http://localhost:23373".into(),
            cause: "refused".into(),
        };
        assert_eq!(
            err.to_string(),
            "Could not reach Beeper Desktop at http://localhost:23373. Is it running with the Desktop API enabled?"
        );
        assert_eq!(
            Error::Timeout.to_string(),
            "Beeper did not respond in time."
        );
        assert_eq!(
            Error::Unauthenticated.to_string(),
            "Not connected to Beeper yet."
        );
    }
}
