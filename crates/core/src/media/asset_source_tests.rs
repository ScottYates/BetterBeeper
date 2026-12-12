use super::*;
use serde_json::json;
use std::cell::Cell;

fn attachment(value: Value) -> Attachment {
    serde_json::from_value(value).unwrap()
}

fn fixture(dir: &Path, name: &str, bytes: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn file_url(path: &Path) -> String {
    format!("file://{}", path.to_string_lossy().replace(' ', "%20"))
}

async fn never_called(_request: DownloadRequest) -> Result<Value> {
    panic!("the bridge was consulted for a file already on this machine")
}

#[tokio::test]
async fn a_file_already_on_this_machine_is_used_directly() {
    let dir = tempfile::tempdir().unwrap();
    let src = fixture(dir.path(), "local file.bin", "BYTES");
    let by_path = attachment(json!({"srcURL": src.to_string_lossy()}));
    assert_eq!(
        locate_attachment(&by_path, never_called).await.unwrap(),
        Located::LocalPath(src.clone())
    );
    let by_url = attachment(json!({"srcURL": file_url(&src)}));
    assert_eq!(
        locate_attachment(&by_url, never_called).await.unwrap(),
        Located::LocalPath(src.clone())
    );
    let legacy = attachment(
        json!({"srcURL": format!("beeper-file://local/{}", src.to_string_lossy().trim_start_matches('/'))}),
    );
    assert_eq!(
        locate_attachment(&legacy, never_called).await.unwrap(),
        Located::LocalPath(src.clone())
    );
    let avatar = attachment(json!({"imgURL": src.to_string_lossy()}));
    assert_eq!(
        locate_attachment(&avatar, never_called).await.unwrap(),
        Located::LocalPath(src)
    );
}

#[tokio::test]
async fn a_path_that_is_not_there_falls_through_to_the_bridge() {
    let dir = tempfile::tempdir().unwrap();
    let real = fixture(dir.path(), "behind-bridge.bin", "FETCHED");
    let asked = Cell::new(0);
    let missing = attachment(json!({
        "srcURL": dir.path().join("never-existed.bin").to_string_lossy(),
        "id": "mxc://asset-1", "fileName": "a.bin", "mimeType": "application/x"
    }));
    let found = locate_attachment(&missing, async |request: DownloadRequest| {
        asked.set(asked.get() + 1);
        assert_eq!(request.url.as_deref(), Some("mxc://asset-1"));
        assert_eq!(request.file_name.as_deref(), Some("a.bin"));
        assert_eq!(request.mime_type.as_deref(), Some("application/x"));
        Ok(json!({"srcURL": file_url(&real)}))
    })
    .await
    .unwrap();
    assert_eq!(asked.get(), 1);
    assert_eq!(found, Located::LocalPath(real));
}

#[tokio::test]
async fn a_directory_is_not_treated_as_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let real = fixture(dir.path(), "dir-target.bin", "OK");
    let folder = attachment(json!({"srcURL": dir.path().to_string_lossy(), "id": "asset-3"}));
    let found = locate_attachment(&folder, async |_| Ok(json!({"srcURL": file_url(&real)})))
        .await
        .unwrap();
    assert_eq!(found, Located::LocalPath(real));
}

#[tokio::test]
async fn an_https_source_is_an_address_not_a_path() {
    let remote = attachment(json!({"id": "asset-2"}));
    let found = locate_attachment(&remote, async |_| {
        Ok(json!({"srcURL": "https://media.example/clip.mp4"}))
    })
    .await
    .unwrap();
    assert_eq!(found, Located::Url("https://media.example/clip.mp4".into()));
}

#[tokio::test]
async fn a_bridge_answer_with_nothing_usable_is_refused() {
    let a = attachment(json!({"id": "asset-4"}));
    let err = locate_attachment(&a, async |_| Ok(json!({"srcURL": ""})))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Beeper did not return anything that could be saved."
    );
    assert!(
        locate_attachment(&Attachment::default(), async |_| Ok(json!({})))
            .await
            .is_err()
    );
    assert!(
        locate_attachment(&a, async |_| Ok(json!({"srcURL": "/no/such/file"})))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_bridge_failure_propagates() {
    let a = attachment(json!({"id": "asset-5"}));
    let err = locate_attachment(&a, async |_| Err(Error::Timeout))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout));
}
