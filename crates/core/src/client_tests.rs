use super::*;
use crate::testing::{FakeBeeper, RecordedRequest};
use serde_json::json;

fn client_for(fake: &FakeBeeper) -> Client {
    let (base, token) = (fake.base_url(), fake.token());
    Client::new(move || base.clone(), move || Some(token.clone()))
}

async fn fake() -> FakeBeeper {
    let fake = FakeBeeper::start().await;
    fake.seed_chat(json!({"id": "!a b:x", "title": "Ann", "unreadCount": 2}));
    fake.seed_chat(json!({"id": "c2", "title": "Bo"}));
    fake.seed_messages("c2", (0..30).map(|i| json!({"id": format!("m{i:02}"), "timestamp": 1000 + i, "text": format!("message {i}")})).collect());
    fake
}

fn last(fake: &FakeBeeper) -> RecordedRequest {
    fake.requests().pop().expect("a request was made")
}

fn query(request: &RecordedRequest) -> Vec<(&str, &str)> {
    request
        .query
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

#[tokio::test]
async fn info_needs_no_token_and_everything_else_does() {
    let fake = fake().await;
    let base = fake.base_url();
    let client = Client::new(move || base.clone(), || None);
    let info = client.info().await.unwrap();
    assert_eq!(info["server"]["base_url"], fake.base_url());
    assert_eq!(last(&fake).authorization, None);
    assert!(!client.is_authenticated());

    let before = fake.requests().len();
    assert!(matches!(
        client.list_accounts().await,
        Err(Error::Unauthenticated)
    ));
    assert!(matches!(
        client.list_chats(&Paging::default(), &[]).await,
        Err(Error::Unauthenticated)
    ));
    assert!(matches!(
        client.mark_chat_read("c2", None).await,
        Err(Error::Unauthenticated)
    ));
    assert_eq!(
        fake.requests().len(),
        before,
        "a request was sent without a token"
    );
}

#[tokio::test]
async fn the_token_is_sent_as_a_bearer_and_json_is_asked_for() {
    let fake = fake().await;
    client_for(&fake).list_accounts().await.unwrap();
    let request = last(&fake);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("GET", "/v1/accounts")
    );
    assert_eq!(request.authorization.as_deref(), Some("Bearer test-token"));
}

#[tokio::test]
async fn chats_are_listed_with_the_default_page_size() {
    let fake = fake().await;
    let client = client_for(&fake);
    let page = client.list_chats(&Paging::default(), &[]).await.unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(query(&last(&fake)), [("limit", "50")]);

    client
        .list_chats(&Paging::before("c9"), &["acc1".into(), "acc2".into()])
        .await
        .unwrap();
    assert_eq!(
        query(&last(&fake)),
        [
            ("cursor", "c9"),
            ("direction", "before"),
            ("limit", "50"),
            ("accountIDs", "acc1,acc2")
        ]
    );
}

#[tokio::test]
async fn a_chat_id_is_encoded_into_the_path() {
    let fake = fake().await;
    let client = client_for(&fake);
    let chat = client.get_chat("!a b:x", Some(500)).await.unwrap();
    assert_eq!(chat["title"], "Ann");
    let request = last(&fake);
    assert_eq!(request.path, "/v1/chats/!a b:x");
    assert_eq!(query(&request), [("maxParticipantCount", "500")]);
    client.get_chat("c2", None).await.unwrap();
    assert!(last(&fake).query.is_empty());
}

#[tokio::test]
async fn chat_changes_send_the_bodies_the_javascript_client_sent() {
    let fake = fake().await;
    let client = client_for(&fake);

    client
        .patch_chat("c2", &json!({"isMuted": true}))
        .await
        .unwrap();
    let request = last(&fake);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("PATCH", "/v1/chats/c2")
    );
    assert_eq!(request.body, json!({"isMuted": true}));

    client.archive_chat("c2", true).await.unwrap();
    assert_eq!(last(&fake).path, "/v1/chats/c2/archive");
    assert_eq!(last(&fake).body, json!({"archived": true}));
    client.archive_chat("c2", false).await.unwrap();
    assert_eq!(last(&fake).body, json!({"archived": false}));

    client.mark_chat_read("c2", Some("m5")).await.unwrap();
    assert_eq!(last(&fake).path, "/v1/chats/c2/read");
    assert_eq!(last(&fake).body, json!({"messageID": "m5"}));
    client.mark_chat_read("c2", None).await.unwrap();
    assert_eq!(last(&fake).body, json!({}));

    client.mark_chat_unread("c2").await.unwrap();
    let request = last(&fake);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/v1/chats/c2/unread")
    );
    assert!(request.raw.is_empty());
}

#[tokio::test]
async fn creating_a_chat_leaves_out_what_was_not_given() {
    let fake = fake().await;
    let client = client_for(&fake);
    let created = client
        .create_chat(&CreateChat {
            account_id: "acc".into(),
            chat_type: "single".into(),
            participant_ids: vec!["@p:x".into()],
            ..CreateChat::default()
        })
        .await
        .unwrap();
    assert!(created["chatID"].as_str().unwrap().starts_with("!created-"));
    assert_eq!(
        last(&fake).body,
        json!({"accountID": "acc", "type": "single", "participantIDs": ["@p:x"]})
    );
}

#[tokio::test]
async fn a_message_page_is_clamped_to_twenty_by_beeper() {
    let fake = fake().await;
    let client = client_for(&fake);
    let page = client
        .list_messages("c2", &Paging::default())
        .await
        .unwrap();
    assert_eq!(query(&last(&fake)), [("limit", "50")]);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 20);
    assert_eq!(items[0]["id"], "m29");
    assert_eq!(page["hasMore"], true);
    assert_eq!(page["oldestCursor"], "m10");

    let older = client
        .list_messages("c2", &Paging::before("m10"))
        .await
        .unwrap();
    assert_eq!(older["items"].as_array().unwrap().len(), 10);
    assert_eq!(older["hasMore"], false);
}

#[tokio::test]
async fn sending_leaves_out_empty_parts() {
    let fake = fake().await;
    let client = client_for(&fake);
    client
        .send_message(
            "c2",
            &SendMessage {
                text: Some("hi".into()),
                ..SendMessage::default()
            },
        )
        .await
        .unwrap();
    let request = last(&fake);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/v1/chats/c2/messages")
    );
    assert_eq!(request.body, json!({"text": "hi"}));

    let full = SendMessage {
        text: Some(String::new()),
        reply_to_message_id: Some("m3".into()),
        attachment: Some(json!({"uploadID": "u1"})),
    };
    client.send_message("c2", &full).await.unwrap();
    assert_eq!(
        last(&fake).body,
        json!({"replyToMessageID": "m3", "attachment": {"uploadID": "u1"}})
    );
}

#[tokio::test]
async fn messages_are_read_edited_and_deleted() {
    let fake = fake().await;
    let client = client_for(&fake);
    assert_eq!(
        client.get_message("c2", "m03").await.unwrap()["text"],
        "message 3"
    );

    let edited = client.edit_message("c2", "m03", "changed").await.unwrap();
    assert_eq!(edited["text"], "changed");
    let request = last(&fake);
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("PUT", "/v1/chats/c2/messages/m03")
    );
    assert_eq!(request.body, json!({"text": "changed"}));

    // A 204 is nothing, not an error.
    assert_eq!(
        client.delete_message("c2", "m03").await.unwrap(),
        Value::Null
    );
    assert_eq!(last(&fake).method, "DELETE");
}

#[tokio::test]
async fn reactions_use_the_encoded_key() {
    let fake = fake().await;
    let client = client_for(&fake);
    client
        .add_reaction("c2", "m01", "\u{1F44D}", Some("tx1"))
        .await
        .unwrap();
    assert_eq!(last(&fake).path, "/v1/chats/c2/messages/m01/reactions");
    assert_eq!(
        last(&fake).body,
        json!({"reactionKey": "\u{1F44D}", "transactionID": "tx1"})
    );
    client
        .add_reaction("c2", "m01", "heart", None)
        .await
        .unwrap();
    assert_eq!(last(&fake).body, json!({"reactionKey": "heart"}));

    client
        .remove_reaction("c2", "m01", "\u{1F44D}")
        .await
        .unwrap();
    let request = last(&fake);
    assert_eq!(request.method, "DELETE");
    assert_eq!(
        request.path,
        "/v1/chats/c2/messages/m01/reactions/\u{1F44D}"
    );
}

#[tokio::test]
async fn searches_send_their_defaults() {
    let fake = fake().await;
    let client = client_for(&fake);
    client
        .search_chats(&ChatSearch {
            query: Some("an".into()),
            ..ChatSearch::default()
        })
        .await
        .unwrap();
    let request = last(&fake);
    assert_eq!(request.path, "/v1/chats/search");
    assert_eq!(
        query(&request),
        [
            ("query", "an"),
            ("limit", "50"),
            ("type", "any"),
            ("scope", "titles")
        ]
    );

    let search = MessageSearch {
        query: Some("message 1".into()),
        chat_ids: vec!["c2".into()],
        ..MessageSearch::default()
    };
    let found = client.search_messages(&search).await.unwrap();
    assert_eq!(found["items"].as_array().unwrap().len(), 11);
    let request = last(&fake);
    assert_eq!(request.path, "/v1/messages/search");
    assert_eq!(
        query(&request),
        [("query", "message 1"), ("chatIDs", "c2"), ("limit", "20")]
    );
}

#[tokio::test]
async fn contacts_are_listed_for_an_account() {
    let fake = fake().await;
    fake.seed_contact(json!({"id": "@p:x", "fullName": "Pat"}));
    let found = client_for(&fake)
        .list_contacts("acc 1", Some("pa"), &Paging::default())
        .await
        .unwrap();
    assert_eq!(found["items"][0]["fullName"], "Pat");
    let request = last(&fake);
    assert_eq!(request.path, "/v1/accounts/acc 1/contacts/list");
    assert_eq!(query(&request), [("query", "pa"), ("limit", "50")]);
}

#[tokio::test]
async fn an_upload_is_a_multipart_form_with_the_file_under_its_name() {
    let fake = fake().await;
    let client = client_for(&fake);
    let uploaded = client
        .upload_asset_bytes(b"PNGBYTES".to_vec(), "shot.png", Some("image/png"))
        .await
        .unwrap();
    assert_eq!(uploaded["uploadID"], "upload-1");
    let request = last(&fake);
    assert_eq!(request.path, "/v1/assets/upload");
    assert!(
        request
            .content_type
            .as_deref()
            .unwrap()
            .starts_with("multipart/form-data")
    );
    let raw = String::from_utf8_lossy(&request.raw);
    assert!(raw.contains("name=\"file\""), "{raw}");
    assert!(raw.contains("filename=\"shot.png\""), "{raw}");
    assert!(raw.contains("image/png"), "{raw}");
    assert!(raw.contains("PNGBYTES"), "{raw}");

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("from disk.txt");
    std::fs::write(&file, "ON DISK").unwrap();
    client.upload_asset(&file).await.unwrap();
    let raw = String::from_utf8_lossy(&last(&fake).raw).into_owned();
    assert!(
        raw.contains("filename=\"from disk.txt\"") && raw.contains("ON DISK"),
        "{raw}"
    );
}

#[tokio::test]
async fn a_download_names_the_attachment() {
    let fake = fake().await;
    let request = DownloadRequest {
        url: Some("mxc://a/b".into()),
        file_name: Some("a.png".into()),
        ..DownloadRequest::default()
    };
    let answer = client_for(&fake).download_asset(&request).await.unwrap();
    assert_eq!(answer["srcURL"], "mxc://a/b");
    assert_eq!(
        last(&fake).body,
        json!({"url": "mxc://a/b", "fileName": "a.png"})
    );
}

#[tokio::test]
async fn a_refusal_carries_beepers_own_words() {
    let fake = fake().await;
    let client = client_for(&fake);
    fake.fail_next(
        400,
        json!({"message": "URL must start with mxc:// or localmxc://"}),
    );
    let err = client.list_accounts().await.unwrap_err();
    assert_eq!(
        err.to_string(),
        "Beeper error 400: URL must start with mxc:// or localmxc://"
    );
    assert_eq!(err.code(), "http_400");
    let Error::Http { status, body, .. } = err else {
        panic!("not an http error")
    };
    assert_eq!(status, 400);
    assert_eq!(
        body.unwrap()["message"],
        "URL must start with mxc:// or localmxc://"
    );
}

#[tokio::test]
async fn a_refusal_with_no_words_gets_a_plain_sentence() {
    let fake = fake().await;
    let client = client_for(&fake);
    fake.fail_next(404, Value::Null);
    assert_eq!(
        client.list_accounts().await.unwrap_err().to_string(),
        "Not found in Beeper. It may have been deleted or the history not indexed yet."
    );
    fake.fail_next(418, Value::Null);
    assert_eq!(
        client.list_accounts().await.unwrap_err().to_string(),
        "Beeper request failed with status 418."
    );
    fake.fail_next(502, json!("the bridge fell over"));
    assert_eq!(
        client.list_accounts().await.unwrap_err().to_string(),
        "Beeper error 502: the bridge fell over"
    );
}

#[test]
fn every_known_status_has_its_sentence() {
    let plain = |status| describe_error(status, &Value::Null);
    assert_eq!(plain(400), "Beeper rejected the request as invalid.");
    assert_eq!(
        plain(401),
        "The Bearer token was rejected. Please reconnect."
    );
    assert_eq!(
        plain(403),
        "This account or chat does not allow that action."
    );
    assert_eq!(plain(409), "Beeper reported a conflict.");
    assert_eq!(plain(422), "Beeper could not process the request.");
    assert_eq!(
        plain(429),
        "Rate limited by Beeper - slow down and retry shortly."
    );
    assert_eq!(plain(500), "Beeper hit an internal error.");
    assert_eq!(
        plain(502),
        "Beeper could not reach the network bridge for this chat."
    );
    assert_eq!(
        describe_error(400, &json!({"error_description": "bad grant"})),
        "Beeper error 400: bad grant"
    );
    assert_eq!(
        describe_error(400, &json!({"error": "invalid_request"})),
        "Beeper error 400: invalid_request"
    );
    assert_eq!(
        describe_error(400, &json!({"message": ""})),
        "Beeper rejected the request as invalid."
    );
    let long = "x".repeat(500);
    assert_eq!(
        describe_error(500, &json!(long)).len(),
        "Beeper error 500: ".len() + 200
    );
}

#[tokio::test]
async fn a_wrong_token_is_a_401() {
    let fake = fake().await;
    let base = fake.base_url();
    let client = Client::new(move || base.clone(), || Some("wrong".into()));
    let err = client.list_accounts().await.unwrap_err();
    assert_eq!(err.code(), "http_401");
    assert_eq!(err.to_string(), "Beeper error 401: Invalid token");
}

#[tokio::test]
async fn a_server_that_never_answers_is_a_timeout() {
    let fake = fake().await;
    let client = client_for(&fake).with_timeout(Duration::from_millis(200));
    fake.hang_next();
    let started = std::time::Instant::now();
    let err = client.list_accounts().await.unwrap_err();
    assert!(matches!(err, Error::Timeout), "{err:?}");
    assert_eq!(err.to_string(), "Beeper did not respond in time.");
    assert!(started.elapsed() < Duration::from_secs(3));
    // The next request is answered: the hang was one request, not the server.
    assert!(client.list_accounts().await.is_ok());
}

#[tokio::test]
async fn nobody_listening_is_unreachable_with_the_address_in_the_message() {
    let port = {
        let fake = FakeBeeper::start().await;
        let port = fake.port();
        fake.stop().await;
        port
    };
    let base = format!("http://127.0.0.1:{port}");
    let shown = base.clone();
    let client = Client::new(move || base.clone(), || Some("t".into()));
    let err = client.info().await.unwrap_err();
    assert_eq!(err.code(), "unreachable");
    assert_eq!(
        err.to_string(),
        format!(
            "Could not reach Beeper Desktop at {shown}. Is it running with the Desktop API enabled?"
        )
    );
}

#[tokio::test]
async fn the_base_url_and_token_are_asked_on_every_request() {
    let first = fake().await;
    let second = FakeBeeper::start().await;
    second.seed_account(json!({"accountID": "on-the-second"}));
    let target = std::sync::Arc::new(std::sync::Mutex::new(first.base_url()));
    let read = target.clone();
    let client = Client::new(
        move || read.lock().unwrap().clone(),
        || Some("test-token".into()),
    );
    assert_eq!(client.list_accounts().await.unwrap(), json!([]));
    *target.lock().unwrap() = second.base_url();
    assert_eq!(
        client.list_accounts().await.unwrap()[0]["accountID"],
        "on-the-second"
    );
}

#[tokio::test]
async fn seeding_a_chat_again_replaces_it_at_the_fake() {
    let fake = FakeBeeper::start().await;
    fake.seed_chat(json!({"id": "c1", "title": "Before"}));
    fake.seed_chat(json!({"id": "c2", "title": "Other"}));
    fake.seed_chat(json!({"id": "c1", "title": "After"}));
    let client = client_for(&fake);
    let page = client.list_chats(&Paging::default(), &[]).await.unwrap();
    let titles: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"After") && !titles.contains(&"Before"));
}
