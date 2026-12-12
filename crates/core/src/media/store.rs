//! The app's own copies of message attachments.
//!
//! Beeper keeps attachments for as long as it likes, and some bridges serve
//! a file once. The history is only permanent if the files are too, so a
//! file that has been fetched is copied into `history-media`, named after
//! the SHA-256 of its contents: `ab/abcdef....png`. One file per distinct
//! content, however many messages or names it arrived under.
//!
//! The store can be given a second folder to read from and never write to.
//! While the Rust app runs beside the Electron app, that is the Electron
//! app's `history-media`.

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

/// Extensions kept on a stored file. Anything else is stored without one:
/// the extension is for the benefit of whatever opens the file, and a made-up
/// one is worse than none.
const KEEP_EXT: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "webp", "bmp", "avif", "heic", "heif", "svg", "tif",
    "tiff", "ico", "apng", "mp4", "m4v", "mov", "qt", "webm", "mkv", "avi", "wmv", "asf", "flv",
    "ogv", "mpg", "mpeg", "m2v", "m2ts", "mts", "ts", "3gp", "3g2", "vob", "divx", "rm", "rmvb",
    "mxf", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "aiff", "pdf", "txt", "md",
    "rtf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "json", "xml", "html", "htm", "log",
    "zip", "tar", "gz", "bz2", "xz", "7z", "rar", "exe", "msi", "apk", "dmg", "iso", "bin",
];

/// The extension to store a file under, with its dot, or empty.
pub fn safe_ext(file_name: &str) -> String {
    let name = file_name.trim();
    let Some((_, ext)) = name.rsplit_once('.') else {
        return String::new();
    };
    let ext = ext.to_ascii_lowercase();
    if KEEP_EXT.contains(&ext.as_str()) {
        format!(".{ext}")
    } else {
        String::new()
    }
}

fn is_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A file the store now holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    pub hash: String,
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug)]
pub struct MediaStore {
    root: PathBuf,
    read_only: Option<PathBuf>,
}

impl MediaStore {
    /// The store at `<data_dir>/history-media`. `read_only_fallback` is a
    /// second `history-media` folder to look in and never write to.
    pub fn open(data_dir: &Path, read_only_fallback: Option<&Path>) -> MediaStore {
        MediaStore {
            root: data_dir.join("history-media"),
            read_only: read_only_fallback.map(Path::to_path_buf),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every folder a stored file can be in, for the allowed media roots.
    pub fn roots(&self) -> Vec<&Path> {
        std::iter::once(self.root.as_path())
            .chain(self.read_only.as_deref())
            .collect()
    }

    /// Copies a file into the store and returns where it is. A file whose
    /// contents are already held, here or in the fallback, is not copied
    /// again. Nothing on any failure: the history is still a history
    /// without the copy.
    pub fn adopt(&self, file: &Path, file_name: Option<&str>) -> Option<Adopted> {
        let bytes_in = fs::read(file).ok()?;
        let hash = format!("{:x}", Sha256::digest(&bytes_in));
        let bytes = bytes_in.len() as u64;
        if let Some(path) = self.path_for(&hash) {
            return Some(Adopted { hash, path, bytes });
        }
        let dir = self.root.join(&hash[..2]);
        let target = dir.join(format!("{hash}{}", safe_ext(file_name.unwrap_or(""))));
        fs::create_dir_all(&dir).ok()?;
        // Written beside the target and renamed, so a crash cannot leave a
        // short file under a name that claims to be its hash.
        let staging = dir.join(format!("{hash}.part"));
        fs::write(&staging, &bytes_in).ok()?;
        fs::rename(&staging, &target).ok()?;
        Some(Adopted {
            hash,
            path: target,
            bytes,
        })
    }

    pub fn has(&self, hash: &str) -> bool {
        self.path_for(hash).is_some()
    }

    /// The stored file with this hash, whatever extension it was given.
    pub fn path_for(&self, hash: &str) -> Option<PathBuf> {
        if !is_hash(hash) {
            return None;
        }
        self.roots().into_iter().find_map(|root| {
            let dir = root.join(&hash[..2]);
            fs::read_dir(&dir).ok()?.flatten().find_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let tail = name.strip_prefix(hash)?;
                (tail.is_empty() || safe_ext(tail) == tail).then(|| dir.join(&name))
            })
        })
    }

    fn files(&self) -> impl Iterator<Item = fs::DirEntry> {
        fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|shard| shard.file_type().is_ok_and(|kind| kind.is_dir()))
            .flat_map(|shard| fs::read_dir(shard.path()).into_iter().flatten().flatten())
    }

    /// How many files the store itself holds.
    pub fn count(&self) -> u64 {
        self.files().count() as u64
    }

    /// How many bytes the store itself holds.
    pub fn total_bytes(&self) -> u64 {
        self.files()
            .filter_map(|entry| entry.metadata().ok())
            .map(|meta| meta.len())
            .sum()
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
