use super::*;
use crate::testing::FakeBeeper;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(5);

fn stream(url: String, token: Option<&str>) -> (Events, UnboundedReceiver<Event>) {
    let token = token.map(str::to_owned);
    Events::with_retry(
        Handle::current(),
        move || Some(url.clone()),
        move || token.clone(),
        Duration::from_millis(20),
        Duration::from_millis(80),
    )
}

/// Waits for an event the predicate accepts and returns it.
async fn next_where(
    events: &mut UnboundedReceiver<Event>,
    accept: impl Fn(&Event) -> bool,
) -> Event {
    timeout(SOON, async {
        loop {
            let event = events.recv().await.expect("the event stream ended");
            if accept(&event) {
                return event;
            }
        }
    })
    .await
    .expect("timed out waiting for an event")
}

async fn until_status(events: &mut UnboundedReceiver<Event>, wanted: EventStatus) {
    next_where(
        events,
        |e| matches!(e, Event::Status { status, .. } if *status == wanted),
    )
    .await;
}

async fn until<T>(what: &str, check: impl Fn() -> Option<T>) -> T {
    let started = std::time::Instant::now();
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(started.elapsed() < SOON, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn the_socket_connects_and_becomes_ready() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    assert_eq!(events.status(), EventStatus::Idle);
    events.connect();
    until_status(&mut rx, EventStatus::Connecting).await;
    until_status(&mut rx, EventStatus::Connected).await;
    let ready = next_where(&mut rx, |e| matches!(e, Event::Ready(_))).await;
    assert_eq!(
        ready,
        Event::Ready(json!({"type": "ready", "version": 1, "chatIDs": []}))
    );
    assert_eq!(events.status(), EventStatus::Ready);
    assert_eq!(events.debug_state()["status"], "ready");
    events.disconnect();
}

#[tokio::test]
async fn a_pushed_frame_arrives_with_its_kind() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    let frame = json!({"type": "message.upserted", "chatID": "c1", "ids": ["m1", "m2"], "entries": [{"id": "m1"}]});
    fake.push_event(frame.clone());
    let got = next_where(&mut rx, |e| matches!(e, Event::Frame { .. })).await;
    assert_eq!(
        got,
        Event::Frame {
            kind: "message.upserted".into(),
            frame
        }
    );
    // The answer to the subscription can arrive after the pushed frame, so
    // the frame is looked for by its type, not by its place.
    let recent = &events.debug_state()["recentFrames"];
    let last = recent
        .as_array()
        .unwrap()
        .iter()
        .rfind(|f| f["type"] == "message.upserted")
        .expect("the pushed frame is not among the recent frames");
    assert_eq!(
        (&last["type"], &last["chatID"], &last["ids"]),
        (&json!("message.upserted"), &json!("c1"), &json!(2))
    );
    events.disconnect();
}

#[tokio::test]
async fn protocol_errors_are_kept_apart_from_events() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    fake.push_event(json!({"type": "error", "message": "bad frame"}));
    let got = next_where(&mut rx, |e| matches!(e, Event::ProtocolError(_))).await;
    assert_eq!(
        got,
        Event::ProtocolError(json!({"type": "error", "message": "bad frame"}))
    );
    assert_eq!(
        events.debug_state()["lastProtocolError"]["message"],
        "bad frame"
    );
    events.disconnect();
}

#[tokio::test]
async fn subscriptions_set_before_connecting_are_sent_when_the_socket_opens() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.set_subscriptions(vec!["c1".into(), "".into(), "c2".into(), "c1".into()]);
    events.connect();
    let ack = next_where(&mut rx, |e| matches!(e, Event::Subscriptions(_))).await;
    let Event::Subscriptions(ack) = ack else {
        unreachable!()
    };
    assert_eq!(ack["chatIDs"], json!(["c1", "c2"]));
    let sent = fake.ws_subscriptions();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["app"], json!({"state": true}));
    assert!(sent[0]["requestID"].as_str().unwrap().starts_with("sub-"));
    assert_eq!(events.debug_state()["subscribed"], json!(["c1", "c2"]));
    events.disconnect();
}

#[tokio::test]
async fn a_change_of_subscriptions_is_sent_at_once_and_the_same_set_is_not_resent() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    until("the first subscription frame", || {
        (fake.ws_subscriptions().len() == 1).then_some(())
    })
    .await;

    events.set_subscriptions(vec!["c1".into(), "c2".into()]);
    until("the changed subscriptions", || {
        (fake.ws_subscriptions().len() == 2).then_some(())
    })
    .await;
    assert_eq!(fake.ws_subscriptions()[1]["chatIDs"], json!(["c1", "c2"]));
    assert_eq!(fake.subscribed(), ["c1", "c2"]);

    // The same set in another order is the same set.
    events.set_subscriptions(vec!["c2".into(), "c1".into()]);
    events.set_subscriptions(vec!["c3".into()]);
    until("the third subscription frame", || {
        (fake.ws_subscriptions().len() == 3).then_some(())
    })
    .await;
    assert_eq!(fake.ws_subscriptions()[2]["chatIDs"], json!(["c3"]));
    events.disconnect();
}

#[tokio::test]
async fn at_most_a_hundred_chats_are_subscribed() {
    let (events, _rx) = stream("ws://127.0.0.1:1/v1/ws".into(), Some("t"));
    events.set_subscriptions((0..150).map(|i| format!("c{i}")).collect());
    assert_eq!(
        events.debug_state()["subscribed"].as_array().unwrap().len(),
        100
    );
}

#[tokio::test]
async fn only_the_last_fifty_frames_are_kept_and_twenty_shown() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    for i in 0..70 {
        fake.push_event(json!({"type": "chat.upserted", "chatID": format!("c{i}")}));
    }
    next_where(
        &mut rx,
        |e| matches!(e, Event::Frame { frame, .. } if frame["chatID"] == "c69"),
    )
    .await;
    assert_eq!(events.inner.state().recent_frames.len(), 50);
    let shown = events.debug_state()["recentFrames"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(shown.len(), 20);
    assert_eq!(shown[19]["chatID"], "c69");
    assert_eq!(shown[0]["chatID"], "c50");
    events.disconnect();
}

#[tokio::test]
async fn with_no_token_nothing_is_attempted() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), None);
    events.connect();
    let status = next_where(&mut rx, |e| matches!(e, Event::Status { .. })).await;
    assert_eq!(
        status,
        Event::Status {
            status: EventStatus::Unauthenticated,
            detail: "Connect to Beeper to receive live messages.".into()
        }
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(fake.ws_connections().is_empty());
}

#[tokio::test]
async fn a_lost_connection_is_retried_with_a_growing_delay_and_never_in_a_tight_loop() {
    let fake = FakeBeeper::start().await;
    let port = fake.port();
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.set_subscriptions(vec!["c1".into()]);
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;

    fake.stop().await;
    until_status(&mut rx, EventStatus::Disconnected).await;
    let retry = next_where(&mut rx, |e| {
        matches!(
            e,
            Event::Status {
                status: EventStatus::Reconnecting,
                ..
            }
        )
    })
    .await;
    let Event::Status { detail, .. } = retry else {
        unreachable!()
    };
    assert!(detail.starts_with("Retrying in "), "{detail}");

    // Nobody is listening for a while. Count the attempts: with delays of
    // 20, 40, 80, 80... ms there can be only a handful in 400 ms.
    // Windows takes about two seconds to report that nothing is listening,
    // so each attempt is that much longer there.
    let window = Duration::from_millis(if cfg!(windows) { 6000 } else { 400 });
    let mut connecting = 0;
    let _ = timeout(window, async {
        loop {
            if let Some(Event::Status {
                status: EventStatus::Connecting,
                ..
            }) = rx.recv().await
            {
                connecting += 1;
            }
        }
    })
    .await;
    assert!(
        (2..=8).contains(&connecting),
        "{connecting} attempts in {window:?} at the 80 ms maximum delay"
    );

    // Beeper comes back on the same port: the stream recovers on its own and
    // sends its subscriptions again.
    let back = FakeBeeper::start_on(Some(port)).await;
    until_status(&mut rx, EventStatus::Ready).await;
    let sent = until("the subscriptions after the reconnect", || {
        back.ws_subscriptions().first().cloned()
    })
    .await;
    assert_eq!(sent["chatIDs"], json!(["c1"]));
    events.disconnect();
}

#[tokio::test]
async fn the_delay_starts_at_the_minimum_again_after_a_connection_that_worked() {
    let fake = FakeBeeper::start().await;
    let port = fake.port();
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    fake.stop().await;
    // Let the delay grow to its maximum.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let back = FakeBeeper::start_on(Some(port)).await;
    until_status(&mut rx, EventStatus::Ready).await;
    back.stop().await;
    let retry = next_where(&mut rx, |e| {
        matches!(
            e,
            Event::Status {
                status: EventStatus::Reconnecting,
                ..
            }
        )
    })
    .await;
    let started = std::time::Instant::now();
    until_status(&mut rx, EventStatus::Connecting).await;
    assert!(
        started.elapsed() < Duration::from_millis(70),
        "the first retry after a working connection waited {:?} ({retry:?})",
        started.elapsed()
    );
    events.disconnect();
}

#[tokio::test]
async fn disconnect_stops_the_retries() {
    let (events, mut rx) = stream("ws://127.0.0.1:1/v1/ws".into(), Some("t"));
    events.connect();
    until_status(&mut rx, EventStatus::Reconnecting).await;
    events.disconnect();
    until_status(&mut rx, EventStatus::Idle).await;
    assert_eq!(events.status(), EventStatus::Idle);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut after = Vec::new();
    while let Ok(event) = rx.try_recv() {
        after.push(event);
    }
    assert!(
        !after.iter().any(|e| matches!(
            e,
            Event::Status {
                status: EventStatus::Connecting,
                ..
            }
        )),
        "a connection was attempted after disconnect: {after:?}"
    );
}

#[tokio::test]
async fn connect_twice_opens_one_socket_and_connect_after_disconnect_opens_another() {
    let fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.ws_connections().len(), 1);
    events.disconnect();
    until_status(&mut rx, EventStatus::Idle).await;
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    assert_eq!(fake.ws_connections().len(), 2);
    events.disconnect();
}

#[tokio::test]
async fn a_fake_that_is_shut_drops_its_connections() {
    let mut fake = FakeBeeper::start().await;
    let (events, mut rx) = stream(fake.ws_url(), Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    fake.shut();
    until_status(&mut rx, EventStatus::Disconnected).await;
    events.disconnect();
}

#[tokio::test]
async fn an_address_given_with_the_http_scheme_still_connects() {
    // Beeper's /v1/info can name the event stream as http://.../v1/ws.
    let fake = FakeBeeper::start().await;
    let address = format!("{}/v1/ws", fake.base_url());
    assert!(address.starts_with("http://"));
    let (events, mut rx) = stream(address, Some("test-token"));
    events.connect();
    until_status(&mut rx, EventStatus::Ready).await;
    assert_eq!(fake.ws_connections().len(), 1);
    events.disconnect();
}
