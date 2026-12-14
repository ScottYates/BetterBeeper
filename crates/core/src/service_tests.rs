use super::*;
use crate::paths::data_dirs_under;
use crate::testing::FakeBeeper;
use crate::token_store::NoProtector;
use tokio::sync::mpsc::UnboundedReceiver;

struct Fixture {
    root: tempfile::TempDir,
    fake: FakeBeeper,
    service: Service,
    events: UnboundedReceiver<ServiceEvent>,
}

fn msg(i: usize) -> Value {
    json!({"id": format!("m{i:04}"), "chatID": "c1", "timestamp": 1_000_000 + i as i64, "text": format!("message {i}")})
}

/// A service whose Beeper is the fake. Discovery is pointed at the fake by
/// answering it on the default address's place: the endpoints are set by
/// hand, as discovery would set them.
async fn fixture() -> Fixture {
    let fake = FakeBeeper::start().await;
    fake.seed_account(json!({"accountID": "signal-1", "network": "Signal"}));
    fake.seed_chat(json!({"id": "c1", "title": "Sam", "unreadCount": 2}));
    fake.seed_chat(json!({"id": "c2", "title": "Team chat"}));
    fake.seed_messages("c1", (0..240).map(msg).collect());
    let root = tempfile::tempdir().unwrap();
    let dirs = data_dirs_under(root.path());
    let (service, events) =
        Service::start_on(Handle::current(), dirs, Box::new(NoProtector)).unwrap();
    *service.inner.endpoints.lock().unwrap() = Endpoints {
        base_url: fake.base_url(),
        mcp_url: fake.mcp_url(),
        ws_url: fake.ws_url(),
    };
    Fixture {
        root,
        fake,
        service,
        events,
    }
}

async fn signed_in() -> Fixture {
    let f = fixture().await;
    f.service.auth_manual(&f.fake.token()).await.unwrap();
    f
}

async fn next_where(
    events: &mut UnboundedReceiver<ServiceEvent>,
    accept: impl Fn(&ServiceEvent) -> bool,
) -> ServiceEvent {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = events.recv().await.expect("the service's events ended");
            if accept(&event) {
                return event;
            }
        }
    })
    .await
    .expect("timed out waiting for a service event")
}

#[tokio::test]
async fn with_no_token_bootstrap_says_not_connected_and_what_discovery_found() {
    let f = fixture().await;
    let boot = f.service.app_bootstrap().await;
    assert!(boot.discovery.reachable);
    assert_eq!(boot.discovery.endpoints.base_url, f.fake.base_url());
    assert_eq!(boot.discovery.endpoints.mcp_url, f.fake.mcp_url());
    assert_eq!(boot.discovery.endpoints.ws_url, f.fake.ws_url());
    assert!(!boot.authenticated);
    assert_eq!(boot.identity, None);
    assert_eq!(boot.settings, Settings::default());
    assert!(!boot.token_encrypted);
    assert_eq!(boot.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(f.service.auth_status().await, AuthStatus::default());
    assert!(matches!(
        f.service.chats_list(&Paging::default(), &[]).await,
        Err(Error::Unauthenticated)
    ));
    f.service.shutdown();
}

#[tokio::test]
async fn an_unreachable_beeper_is_an_answer_not_an_error() {
    let f = fixture().await;
    // A port nothing listens on: taken from the system, then given back.
    // (The port after the fake's is no good: Windows hands ports out in
    // order, so it is likely another test's server.)
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    f.service.inner.endpoints.lock().unwrap().base_url = format!("http://127.0.0.1:{port}");
    let Fixture { fake, service, .. } = f;
    fake.stop().await;
    let discovery = service.discover().await;
    assert!(!discovery.reachable);
    assert!(
        discovery
            .error
            .unwrap()
            .starts_with("Could not reach Beeper Desktop at ")
    );
    assert_eq!(discovery.info, None);
    service.shutdown();
}

#[tokio::test]
async fn a_pasted_token_signs_in_and_is_kept_for_the_next_start() {
    let f = fixture().await;
    let accounts = f
        .service
        .auth_manual(&format!("  {}  ", f.fake.token()))
        .await
        .unwrap();
    assert_eq!(accounts[0]["accountID"], "signal-1");
    assert_eq!(
        f.service.auth_status().await,
        AuthStatus {
            authenticated: true,
            valid: true,
            account_count: 1,
            error: None
        }
    );
    let boot = f.service.app_bootstrap().await;
    assert!(boot.authenticated);
    assert_eq!(boot.identity.unwrap()["name"], "Test User");
    f.service.shutdown();

    // A second service over the same folder finds the token.
    let (again, _events) = Service::start_on(
        Handle::current(),
        data_dirs_under(f.root.path()),
        Box::new(NoProtector),
    )
    .unwrap();
    assert!(again.token().is_some());
    again.shutdown();

    assert!(f.service.auth_manual("wrong").await.is_err());
}

#[tokio::test]
async fn disconnecting_revokes_the_token_and_forgets_it() {
    let f = signed_in().await;
    f.service.auth_disconnect().await;
    assert_eq!(f.fake.requests_to("/oauth/revoke").len(), 1);
    assert_eq!(f.service.auth_status().await, AuthStatus::default());
    assert!(
        !f.root
            .path()
            .join("Better Beeper Rust")
            .join("auth.json")
            .exists()
    );
    assert_eq!(f.service.events_status(), EventStatus::Idle);
}

#[tokio::test]
async fn a_rejected_token_is_reported_as_invalid() {
    let f = signed_in().await;
    f.fake.fail_next(401, json!({"message": "Invalid token"}));
    let status = f.service.auth_status().await;
    assert!(status.authenticated && !status.valid);
    assert_eq!(
        status.error.as_deref(),
        Some("Beeper error 401: Invalid token")
    );
    f.service.shutdown();
}

#[tokio::test]
async fn listing_chats_records_their_titles_for_search_hits() {
    let f = signed_in().await;
    let page = f.service.chats_list(&Paging::default(), &[]).await.unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        f.service.history().chat_title("c1").unwrap().as_deref(),
        Some("Sam")
    );
    assert_eq!(
        f.service.history().chat_title("c2").unwrap().as_deref(),
        Some("Team chat")
    );
    f.fake
        .seed_chat(json!({"id": "c3", "title": "Late arrival"}));
    f.service.chats_get("c3", None).await.unwrap();
    assert_eq!(
        f.service.history().chat_title("c3").unwrap().as_deref(),
        Some("Late arrival")
    );
    f.service.shutdown();
}

#[tokio::test]
async fn opening_a_chat_shows_what_is_stored_and_fills_in_the_rest_behind_it() {
    let f = signed_in().await;
    let first = f.service.history_open("c1").unwrap();
    assert!(
        first.messages.is_empty(),
        "nothing is stored before the first sync"
    );
    assert!(
        first.syncing || first.queued,
        "opening did not queue a catch-up"
    );
    assert!(!first.complete);

    f.service.history_drain().await;
    let opened = f.service.history_open("c1").unwrap();
    assert_eq!(opened.messages.len(), 200);
    assert_eq!(opened.messages[199].id, "m0239");
    assert!(opened.has_more && opened.complete);

    let older = f
        .service
        .history_page("c1", Some(&opened.messages[0].id), None)
        .unwrap();
    assert_eq!(older.messages.len(), 40);
    assert!(!older.has_more);
    assert_eq!(f.service.history_open("").unwrap(), Opened::default());
    assert_eq!(f.service.history_status().unwrap().stats.messages, 240);
    assert_eq!(f.service.history_jobs().unwrap()[0].chat_id, "c1");
    assert_eq!(
        f.service
            .history_search_in_chat("c1", "message 23", 50)
            .unwrap()
            .len(),
        13,
        "23, 123, 223 and 230 to 239 contain both words"
    );
    f.service.shutdown();
}

#[tokio::test]
async fn a_sent_message_comes_back_as_a_live_event_and_sync_progress_is_forwarded() {
    let mut f = signed_in().await;
    f.service.events_subscribe(vec!["c1".into()]);
    next_where(&mut f.events, |e| {
        matches!(e, ServiceEvent::Events(Event::Ready(_)))
    })
    .await;

    let sent = f
        .service
        .messages_send(
            "c1",
            &SendMessage {
                text: Some("hello".into()),
                ..SendMessage::default()
            },
        )
        .await
        .unwrap();
    let id = sent["pendingMessageID"].as_str().unwrap().to_owned();
    f.fake.push_event(json!({"type": "message.upserted", "chatID": "c1", "ids": [id], "entries": [{"id": id, "text": "hello"}]}));
    let event = next_where(&mut f.events, |e| {
        matches!(e, ServiceEvent::Events(Event::Frame { .. }))
    })
    .await;
    let ServiceEvent::Events(Event::Frame { kind, frame }) = event else {
        unreachable!()
    };
    assert_eq!(kind, "message.upserted");
    assert_eq!(frame["entries"][0]["text"], "hello");

    f.service.history_refresh("c1");
    let job = next_where(
        &mut f.events,
        |e| matches!(e, ServiceEvent::Sync(job) if job.state == crate::history::JobState::Done),
    )
    .await;
    assert!(matches!(job, ServiceEvent::Sync(job) if job.chat_id == "c1"));
    f.service.shutdown();
}

#[tokio::test]
async fn a_refused_mark_read_is_not_asked_again_within_a_minute() {
    let f = signed_in().await;
    f.fake.refuse_mark_read(true);
    let first = f
        .service
        .chats_mark_read("c1", Some("m0001"))
        .await
        .unwrap_err();
    assert_eq!(
        first.to_string(),
        "Beeper error 400: Cannot mark this chat read"
    );
    for _ in 0..5 {
        let again = f
            .service
            .chats_mark_read("c1", Some("m0001"))
            .await
            .unwrap_err();
        assert_eq!(again.to_string(), first.to_string());
    }
    assert_eq!(
        f.fake.requests_to("/v1/chats/c1/read").len(),
        1,
        "the refusal was retried"
    );

    // Another message in the same chat is its own question.
    let _ = f.service.chats_mark_read("c1", Some("m0002")).await;
    assert_eq!(f.fake.requests_to("/v1/chats/c1/read").len(), 2);

    // Once the minute has passed it is asked again.
    f.fake.refuse_mark_read(false);
    for (at, _) in f
        .service
        .inner
        .mark_read_refusals
        .lock()
        .unwrap()
        .values_mut()
    {
        *at = Instant::now() - MARK_READ_RETRY_AFTER;
    }
    assert!(f.service.chats_mark_read("c1", Some("m0001")).await.is_ok());
    f.service.shutdown();
}

#[tokio::test]
async fn a_mark_read_that_could_not_reach_beeper_is_not_remembered() {
    let f = signed_in().await;
    let real = f.service.endpoints().base_url;
    f.service.inner.endpoints.lock().unwrap().base_url = "http://127.0.0.1:1".into();
    let err = f
        .service
        .chats_mark_read("c1", Some("m0001"))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "unreachable");
    // Beeper is back: the same question is asked, not answered from memory.
    f.service.inner.endpoints.lock().unwrap().base_url = real;
    assert!(f.service.chats_mark_read("c1", Some("m0001")).await.is_ok());
    assert_eq!(f.fake.requests_to("/v1/chats/c1/read").len(), 1);
    f.service.shutdown();
}

#[tokio::test]
async fn attachments_are_copied_into_the_media_store_as_history_arrives() {
    let f = signed_in().await;
    let picture = f
        .root
        .path()
        .join("BeeperTexts")
        .join("media")
        .join("cat.png");
    std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
    std::fs::write(&picture, "the bytes of a cat").unwrap();
    f.fake.seed_messages(
        "c2",
        vec![json!({"id": "pic", "chatID": "c2", "timestamp": 5, "text": "look",
            "attachments": [{"id": "mxc://a", "fileName": "cat.png", "mimeType": "image/png", "srcURL": picture.to_string_lossy()}]})],
    );
    f.service.history_open("c2").unwrap();
    f.service.history_drain().await;

    let stored = &f.service.history().page("c2", None, 5).unwrap()[0];
    let attachment = &stored.attachments[0];
    let hash = attachment
        .local_media_hash
        .clone()
        .expect("the copy was not recorded on the message");
    assert_eq!(
        attachment.local_media_path.as_deref(),
        Some(format!("{}/{hash}.png", &hash[..2]).as_str())
    );
    let copy = f.service.media().path_for(&hash).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), b"the bytes of a cat");
    assert!(f.service.media_roots().is_allowed(&copy));
    assert!(f.service.media_roots().is_allowed(&picture));
    assert!(
        !f.service
            .media_roots()
            .is_allowed(&f.root.path().join("Better Beeper Rust").join("auth.json"))
    );

    // The copy is what the attachment resolves to, even after Beeper's file
    // has gone.
    std::fs::remove_file(&picture).unwrap();
    let resolved = f.service.assets_resolve(attachment).await;
    assert_eq!(
        resolved,
        Resolved {
            path: Some(copy),
            url: None,
            owned_by_us: true,
            error: None
        }
    );
    assert_eq!(f.service.history_status().unwrap().media_count, 1);
    f.service.shutdown();
}

#[tokio::test]
async fn history_stored_before_its_attachments_were_copied_is_swept() {
    let f = signed_in().await;
    let file = f.root.path().join("BeeperTexts").join("a.pdf");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "pdf bytes").unwrap();
    f.service
        .history_upsert("c9", &json!({"id": "old", "timestamp": 1, "attachments": [{"fileName": "a.pdf", "srcURL": file.to_string_lossy()}]}))
        .unwrap();
    f.service
        .history_upsert(
            "c9",
            &json!({"id": "plain", "timestamp": 2, "text": "no files"}),
        )
        .unwrap();
    assert_eq!(f.service.adopt_stored_media().await.unwrap(), 1);
    let stored = &f.service.history().page("c9", None, 5).unwrap()[0];
    assert!(stored.attachments[0].local_media_hash.is_some());
    assert_eq!(
        f.service.adopt_stored_media().await.unwrap(),
        0,
        "the sweep copied the same file twice"
    );
    f.service.shutdown();
}

#[tokio::test]
async fn an_attachment_is_resolved_saved_and_uploaded_again() {
    let f = signed_in().await;
    let file = f.root.path().join("BeeperTexts").join("shared.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "share me").unwrap();
    let attachment: Attachment =
        serde_json::from_value(json!({"id": "mxc://x", "fileName": "..\\..\\shared.txt", "srcURL": file.to_string_lossy()})).unwrap();

    let resolved = f.service.assets_resolve(&attachment).await;
    assert_eq!(
        resolved,
        Resolved {
            path: Some(file.clone()),
            url: None,
            owned_by_us: false,
            error: None
        }
    );
    assert_eq!(f.service.suggested_file_name(&attachment), "shared.txt");

    let destination = f.root.path().join("saved.txt");
    f.service
        .assets_save_to(&attachment, &destination)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "share me");

    let uploaded = f.service.assets_reupload(&attachment).await.unwrap();
    assert_eq!(uploaded["uploadID"], "upload-1");
    let upload = f.fake.requests_to("/v1/assets/upload").pop().unwrap();
    assert!(String::from_utf8_lossy(&upload.raw).contains("share me"));

    std::fs::write(&file, "").unwrap();
    assert_eq!(
        f.service
            .assets_reupload(&attachment)
            .await
            .unwrap_err()
            .to_string(),
        "That file came back empty."
    );
    assert_eq!(
        f.service
            .assets_upload_bytes(vec![], None, None)
            .await
            .unwrap_err()
            .to_string(),
        "the pasted image was empty"
    );
    f.service
        .assets_upload_bytes(b"png".to_vec(), None, Some("image/png"))
        .await
        .unwrap();
    let pasted = f.fake.requests_to("/v1/assets/upload").pop().unwrap();
    assert!(String::from_utf8_lossy(&pasted.raw).contains("filename=\"pasted-image.png\""));
    f.service.shutdown();
}

#[tokio::test]
async fn settings_tools_and_numbers_are_reached_through_the_service() {
    let f = signed_in().await;
    f.fake.seed_mcp_tool(json!({"name": "list_chats"}));
    assert_eq!(f.service.mcp_tools().await.unwrap().len(), 1);
    assert_eq!(f.service.mcp_status().0, McpStatus::Connected);

    let saved = f
        .service
        .settings_set(json!({"theme": "dark"}).as_object().unwrap().clone())
        .unwrap();
    assert_eq!(saved.theme, "dark");
    assert_eq!(f.service.settings_get().theme, "dark");
    assert!(
        f.root
            .path()
            .join("Better Beeper Rust")
            .join("settings.json")
            .exists()
    );

    assert!(
        f.service
            .participants_numbers(&["@nobody:x".to_string()])
            .is_empty()
    );
    assert_eq!(f.service.messages_get("", "m").await.unwrap(), Value::Null);
    assert_eq!(
        f.service.messages_get("c1", "m0003").await.unwrap()["text"],
        "message 3"
    );
    assert_eq!(
        f.service.dirs().data,
        f.root.path().join("Better Beeper Rust")
    );
    f.service.shutdown();
}

#[tokio::test]
async fn a_history_that_could_not_be_read_is_started_afresh_and_the_interface_is_told() {
    let root = tempfile::tempdir().unwrap();
    let dirs = data_dirs_under(root.path());
    std::fs::create_dir_all(&dirs.data).unwrap();
    std::fs::write(dirs.data.join("history.db"), vec![9_u8; 4096]).unwrap();
    let (service, mut events) =
        Service::start_on(Handle::current(), dirs, Box::new(NoProtector)).unwrap();
    let event = next_where(&mut events, |e| {
        matches!(e, ServiceEvent::HistoryRecovered { .. })
    })
    .await;
    assert!(matches!(event, ServiceEvent::HistoryRecovered { reason } if !reason.is_empty()));
    assert_eq!(service.history_status().unwrap().stats.messages, 0);
    service.shutdown();
}

#[tokio::test]
async fn the_electron_apps_history_and_media_are_there_on_first_start_and_its_folder_is_untouched()
{
    let root = tempfile::tempdir().unwrap();
    let legacy = root.path().join("Better Beeper");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(
        legacy.join("settings.json"),
        r#"{"theme": "dark", "pinnedChats": {"c1": true}}"#,
    )
    .unwrap();
    let hash = {
        let store = Store::open(&legacy, |_, _| {}).unwrap();
        let media = MediaStore::open(&legacy, None);
        let source = root.path().join("old.png");
        std::fs::write(&source, "an old picture").unwrap();
        let adopted = media.adopt(&source, Some("old.png")).unwrap();
        let message = json!({"id": "m1", "timestamp": 1, "text": "old", "attachments": [{"fileName": "old.png", "localMediaHash": adopted.hash}]});
        store.upsert_messages("c1", &[message], None).unwrap();
        adopted.hash
    };
    let snapshot = |dir: &Path| {
        let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            for entry in std::fs::read_dir(&next).unwrap().flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else {
                    files.push((entry.path(), std::fs::read(entry.path()).unwrap()));
                }
            }
        }
        files.sort();
        files
    };
    let before = snapshot(&legacy);

    let (service, _events) = Service::start_on(
        Handle::current(),
        data_dirs_under(root.path()),
        Box::new(NoProtector),
    )
    .unwrap();
    assert_eq!(service.settings_get().theme, "dark");
    let stored = service.history().page("c1", None, 5).unwrap();
    assert_eq!(stored[0].text.as_deref(), Some("old"));
    let resolved = service.assets_resolve(&stored[0].attachments[0]).await;
    assert!(resolved.owned_by_us);
    let path = resolved.path.unwrap();
    assert!(
        path.starts_with(&legacy),
        "the old picture was copied instead of read in place"
    );
    assert!(service.media_roots().is_allowed(&path));
    assert!(service.media().has(&hash));
    service.shutdown();
    assert_eq!(
        snapshot(&legacy),
        before,
        "the Electron app's folder was changed"
    );
}

#[test]
fn a_service_can_own_its_runtime() {
    let root = tempfile::tempdir().unwrap();
    let (service, _events) = Service::start(data_dirs_under(root.path())).unwrap();
    assert_eq!(service.settings_get(), Settings::default());
    assert_eq!(service.events_status(), EventStatus::Idle);
    let answer = service.spawn(async { 6 * 7 });
    let handle = service.inner.runtime.clone();
    assert_eq!(handle.block_on(answer).unwrap(), 42);
    service.shutdown();
}

#[test]
fn the_last_handle_to_a_service_can_be_dropped_from_one_of_its_own_tasks() {
    let root = tempfile::tempdir().unwrap();
    let (service, _events) = Service::start(data_dirs_under(root.path())).unwrap();
    let handle = service.inner.runtime.clone();
    let (done, finished) = std::sync::mpsc::channel();
    handle.spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(service);
        let _ = done.send(());
    });
    assert!(
        finished.recv_timeout(Duration::from_secs(5)).is_ok(),
        "dropping the service inside its own runtime panicked"
    );
}

#[tokio::test]
async fn a_file_outside_the_media_folders_is_not_handed_to_the_interface() {
    let f = signed_in().await;
    let private = f.root.path().join("private.txt");
    std::fs::write(&private, "not media").unwrap();
    let attachment: Attachment = serde_json::from_value(
        json!({"id": "mxc://x", "fileName": "a.png", "srcURL": private.to_string_lossy()}),
    )
    .unwrap();
    let resolved = f.service.assets_resolve(&attachment).await;
    assert_eq!(
        resolved.path, None,
        "a path a message named was handed over unchecked"
    );
    assert!(f.service.read_media(&private).await.is_err());
    let token = f.root.path().join("Better Beeper Rust").join("auth.json");
    assert!(f.service.read_media(&token).await.is_err());

    let media = f.root.path().join("BeeperTexts").join("ok.png");
    std::fs::create_dir_all(media.parent().unwrap()).unwrap();
    std::fs::write(&media, "png").unwrap();
    assert_eq!(f.service.read_media(&media).await.unwrap(), b"png");
    f.service.shutdown();
}

#[tokio::test]
async fn the_apps_own_media_folder_exists_and_is_allowed_from_the_first_start() {
    let f = fixture().await;
    let root = f.service.media().root().to_path_buf();
    assert!(
        root.is_dir(),
        "the media folder is not there until something is stored"
    );
    // Windows gives the real path in its long form; the roots hold the plain one.
    let canonical = crate::media::path::strip_verbatim(&std::fs::canonicalize(&root).unwrap());
    assert!(f.service.media_roots().roots().contains(&canonical));
    f.service.shutdown();
}

#[tokio::test]
async fn a_service_can_be_pointed_at_another_beeper() {
    let f = fixture().await;
    let other = FakeBeeper::start().await;
    f.service.set_endpoints(Endpoints {
        base_url: other.base_url(),
        mcp_url: other.mcp_url(),
        ws_url: other.ws_url(),
    });
    assert_eq!(f.service.endpoints().base_url, other.base_url());
    assert!(f.service.discover().await.reachable);
    assert_eq!(other.requests().len(), 1);
    f.service.shutdown();
}

#[tokio::test]
async fn saving_never_damages_the_source_or_reads_outside_the_media_folders() {
    let f = signed_in().await;
    let file = f.root.path().join("BeeperTexts").join("keep.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "keep me").unwrap();
    let attachment = |src: &Path| -> Attachment {
        serde_json::from_value(
            json!({"id": "mxc://x", "fileName": "keep.txt", "srcURL": src.to_string_lossy()}),
        )
        .unwrap()
    };
    // The source itself is chosen as the place to save to: it is left whole.
    f.service
        .assets_save_to(&attachment(&file), &file)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep me");

    // A file outside the folders media is kept in is not copied, whatever
    // the message says its name is.
    let secret = f.root.path().join("elsewhere").join("secret.txt");
    std::fs::create_dir_all(secret.parent().unwrap()).unwrap();
    std::fs::write(&secret, "private").unwrap();
    let destination = f.root.path().join("out.txt");
    let refused = f
        .service
        .assets_save_to(&attachment(&secret), &destination)
        .await;
    assert!(refused.is_err());
    assert!(!destination.exists());

    // A save that fails leaves what was at the destination as it was, and
    // no half-written file beside it.
    std::fs::write(&destination, "older").unwrap();
    let folder_as_source = f.root.path().join("BeeperTexts").join("a-folder");
    std::fs::create_dir_all(&folder_as_source).unwrap();
    assert!(
        f.service
            .assets_save_to(&attachment(&folder_as_source), &destination)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "older");
    let leftovers: Vec<_> = std::fs::read_dir(f.root.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".part"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    // A good save over an older file replaces it.
    f.service
        .assets_save_to(&attachment(&file), &destination)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "keep me");
    f.service.shutdown();
}

#[tokio::test]
async fn sharing_does_not_upload_a_file_from_outside_the_media_folders() {
    let f = signed_in().await;
    let secret = f.root.path().join("elsewhere").join("secret.txt");
    std::fs::create_dir_all(secret.parent().unwrap()).unwrap();
    std::fs::write(&secret, "private").unwrap();
    let attachment: Attachment = serde_json::from_value(
        json!({"id": "mxc://x", "fileName": "holiday.jpg", "srcURL": secret.to_string_lossy()}),
    )
    .unwrap();
    assert!(f.service.assets_reupload(&attachment).await.is_err());
    assert!(f.fake.requests_to("/v1/assets/upload").is_empty());
    f.service.shutdown();
}

#[tokio::test]
async fn a_stale_address_inside_the_media_folders_falls_back_to_beeper() {
    let f = signed_in().await;
    let media = f.root.path().join("BeeperTexts").join("media");
    std::fs::create_dir_all(&media).unwrap();
    let real = media.join("real.jpg");
    std::fs::write(&real, "picture").unwrap();
    // The address names a file Beeper has since removed. Beeper is asked
    // for the attachment by its id, and answers with a file that is there.
    let attachment: Attachment = serde_json::from_value(json!({
        "id": real.to_string_lossy(),
        "fileName": "real.jpg",
        "srcURL": media.join("gone.jpg").to_string_lossy(),
    }))
    .unwrap();
    f.service.assets_reupload(&attachment).await.unwrap();
    assert_eq!(f.fake.requests_to("/v1/assets/upload").len(), 1);
    let destination = f.root.path().join("saved.jpg");
    f.service
        .assets_save_to(&attachment, &destination)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&destination).unwrap(), "picture");
    f.service.shutdown();
}

#[tokio::test]
async fn a_file_beeper_names_outside_the_media_folders_is_not_read() {
    let f = signed_in().await;
    let secret = f.root.path().join("elsewhere").join("secret.txt");
    std::fs::create_dir_all(secret.parent().unwrap()).unwrap();
    std::fs::write(&secret, "private").unwrap();
    // The message gives no address. The answer to the download names the
    // outside file.
    let attachment: Attachment =
        serde_json::from_value(json!({"id": secret.to_string_lossy(), "fileName": "holiday.jpg"}))
            .unwrap();
    assert!(f.service.assets_reupload(&attachment).await.is_err());
    assert!(f.fake.requests_to("/v1/assets/upload").is_empty());
    let destination = f.root.path().join("out.txt");
    assert!(
        f.service
            .assets_save_to(&attachment, &destination)
            .await
            .is_err()
    );
    assert!(!destination.exists());
    f.service.shutdown();
}
