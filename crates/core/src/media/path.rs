//! Paths and URLs of local media.
//!
//! Beeper returns local media inconsistently: attachments as `file:///`
//! URLs, chat avatars as bare filesystem paths. Older history rows hold the
//! Electron app's `beeper-file://local/` form of the same paths. Everything
//! is brought to a plain path here.
//!
//! The app reads files named by messages, and a message is not a trusted
//! source of paths. A file is only read when it lies inside a root the app
//! has allowed: Beeper's media folders and the app's own store.

use crate::jsstr::utf16_prefix;
use base64::Engine;
use percent_encoding::percent_decode_str;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

fn has_scheme(value: &str, scheme: &str) -> bool {
    value.get(..scheme.len() + 1).is_some_and(|head| {
        head[..scheme.len()].eq_ignore_ascii_case(scheme) && head.ends_with(':')
    })
}

/// Whether "Copy image" can read the picture behind this address: only
/// local files and inline data, never something that would be fetched.
pub fn is_copyable_url(src_url: &str) -> bool {
    ["beeper-file", "file", "data"]
        .iter()
        .any(|scheme| has_scheme(src_url, scheme))
}

pub fn is_remote_url(value: &str) -> bool {
    has_scheme(value, "http") || has_scheme(value, "https")
}

fn decode(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

/// Whether the text starts like `C:\` or `C:/`.
fn has_drive(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// A path that came out of a URL, in this platform's form. A drive path
/// keeps its drive; anything else is absolute from the root.
fn from_url_path(path: &str) -> PathBuf {
    let trimmed = path.trim_start_matches('/');
    if has_drive(trimmed) {
        return PathBuf::from(trimmed.replace('/', "\\"));
    }
    PathBuf::from(format!("/{trimmed}"))
}

/// The local file a source names, or nothing when it names something else.
///
/// Understands `file:///C:/a b.png`, `beeper-file://local/C:/a.png`,
/// `C:\a.png`, `\\server\share\a.png` and `/home/a.png`.
pub fn local_path_from(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    if has_scheme(raw, "beeper-file") {
        let rest = &raw["beeper-file:".len()..];
        let rest = rest.strip_prefix("//").unwrap_or(rest);
        // The host is "local" by convention. Anything else is the first part
        // of the path, which is how a URL parser reads `beeper-file://C:/a`.
        let path = match rest.split_once('/') {
            Some((host, path)) if host.eq_ignore_ascii_case("local") => path.to_owned(),
            _ => rest.to_owned(),
        };
        let path = decode(&path);
        return (!path.trim_matches('/').is_empty()).then(|| from_url_path(&path));
    }
    if has_scheme(raw, "file") {
        let rest = raw["file:".len()..].trim_start_matches('/');
        let rest = rest.strip_prefix("localhost/").unwrap_or(rest);
        let path = decode(rest);
        return (!path.is_empty()).then(|| from_url_path(&path));
    }
    if has_drive(raw) || raw.starts_with("\\\\") || raw.starts_with('/') {
        return Some(PathBuf::from(raw));
    }
    None
}

/// The bytes of a `data:` URL and its MIME type.
pub fn data_url_bytes(src_url: &str) -> Option<(String, Vec<u8>)> {
    if !has_scheme(src_url, "data") {
        return None;
    }
    let (meta, body) = src_url["data:".len()..].split_once(',')?;
    let (mime, is_base64) = match meta.split_once(';') {
        Some((mime, rest)) if rest.eq_ignore_ascii_case("base64") => (mime, true),
        Some(_) => return None,
        None => (meta, false),
    };
    let bytes = if is_base64 {
        base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(body.trim_end_matches('='))
            .ok()?
    } else {
        percent_decode_str(body).collect()
    };
    Some((mime.to_owned(), bytes))
}

const MAX_NAME_LENGTH: usize = 180;
const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

/// A file name that is safe to save under, from a name a message supplied.
///
/// Only the last path segment is kept, so a name cannot place the file in
/// another folder. Control characters go, characters Windows reserves become
/// `_`, and trailing dots and spaces are dropped because Windows drops them
/// silently. A name that is empty or a Windows device name gives `fallback`.
pub fn safe_file_name(raw: &str, fallback: &str) -> String {
    let base = raw.rsplit(['\\', '/']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']).trim();
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_lowercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.len() == 1 && matches!(n.as_bytes()[0], b'1'..=b'9'))
    };
    if cleaned.is_empty() || RESERVED.contains(&stem.as_str()) || numbered("com") || numbered("lpt")
    {
        return fallback.to_owned();
    }
    utf16_prefix(cleaned, MAX_NAME_LENGTH).to_owned()
}

/// `path.resolve`: absolute, with `.` and `..` worked out without touching
/// the disk.
fn resolve(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn fold(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

/// Whether `candidate` is `root` or inside it. Compared by whole path
/// segments, so `C:\media-evil` is not inside `C:\media`.
fn within_root(candidate: &Path, root: &Path) -> bool {
    fold(candidate).starts_with(fold(root))
}

/// The folders the app may read media from.
#[derive(Debug, Default)]
pub struct MediaRoots {
    roots: Mutex<Vec<PathBuf>>,
}

impl MediaRoots {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows a folder, and the folder it really is when it is a link.
    pub fn allow(&self, root: &Path) {
        if root.as_os_str().is_empty() {
            return;
        }
        let resolved = resolve(root);
        let real = std::fs::canonicalize(&resolved).ok();
        let mut roots = self.roots.lock().unwrap_or_else(|e| e.into_inner());
        for candidate in [Some(resolved), real].into_iter().flatten() {
            if !roots.contains(&candidate) {
                roots.push(candidate);
            }
        }
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        self.roots.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether the file exists and lies inside an allowed folder.
    ///
    /// Checked twice: on the path as written, with `..` worked out, and on
    /// the path the file really has, so a link inside an allowed folder
    /// cannot lead out of it.
    pub fn is_allowed(&self, file: &Path) -> bool {
        if file.as_os_str().is_empty() || !file.is_absolute() {
            return false;
        }
        let roots = self.roots();
        let resolved = resolve(file);
        if !roots.iter().any(|root| within_root(&resolved, root)) {
            return false;
        }
        match std::fs::canonicalize(&resolved) {
            Ok(real) => roots.iter().any(|root| within_root(&real, root)),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
