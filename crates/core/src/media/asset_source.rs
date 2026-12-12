//! Finding the bytes of an attachment.
//!
//! An attachment usually names a file already on this machine. When it does
//! not, or the file has gone, Beeper is asked to download it. What comes
//! back is either a local file or, for some bridges, an https address.

use super::path::{is_remote_url, local_path_from};
use crate::model::Attachment;
use crate::{Error, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What Beeper's asset download is asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadRequest {
    /// The attachment's id, which is an `mxc://` address.
    pub url: Option<String>,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub max_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Located {
    LocalPath(PathBuf),
    Url(String),
}

/// A file, not a folder, that exists.
pub fn is_readable_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

/// Where the attachment's bytes are. `download` is called only when the
/// attachment does not already name a file on this machine.
pub async fn locate_attachment(
    attachment: &Attachment,
    download: impl AsyncFnOnce(DownloadRequest) -> Result<Value>,
) -> Result<Located> {
    let named = attachment
        .src_url
        .as_deref()
        .filter(|src| !src.is_empty())
        .or_else(|| attachment.extra.get("imgURL").and_then(Value::as_str));
    if let Some(direct) = named
        .and_then(local_path_from)
        .filter(|path| is_readable_file(path))
    {
        return Ok(Located::LocalPath(direct));
    }

    let answer = download(DownloadRequest {
        url: attachment.id.clone(),
        file_name: attachment.file_name.clone(),
        mime_type: attachment.mime_type.clone(),
        max_bytes: None,
    })
    .await?;
    let remote = answer.get("srcURL").and_then(Value::as_str).unwrap_or("");
    if let Some(fetched) = local_path_from(remote).filter(|path| is_readable_file(path)) {
        return Ok(Located::LocalPath(fetched));
    }
    if is_remote_url(remote) {
        return Ok(Located::Url(remote.to_owned()));
    }
    Err(Error::other(
        "Beeper did not return anything that could be saved.",
    ))
}

#[cfg(test)]
#[path = "asset_source_tests.rs"]
mod tests;
