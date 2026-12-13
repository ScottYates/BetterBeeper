use super::*;
use crate::testing::FakeBeeper;
use std::sync::{Arc, Mutex};

#[test]
fn the_challenge_is_the_one_rfc_7636_gives() {
    assert_eq!(
        create_code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn a_verifier_is_43_url_safe_characters_and_never_the_same_twice() {
    let a = create_code_verifier();
    let b = create_code_verifier();
    assert_eq!(a.len(), 43);
    assert!(
        a.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
        "{a}"
    );
    assert_ne!(a, b);
    assert_eq!(random_state().len(), 22);
}

#[test]
fn an_http_address_becomes_a_websocket_address() {
    assert_eq!(
        to_websocket_url("http://localhost:23373/v1/ws"),
        "ws://localhost:23373/v1/ws"
    );
    assert_eq!(
        to_websocket_url("https://beeper.example/v1/ws"),
        "wss://beeper.example/v1/ws"
    );
    assert_eq!(to_websocket_url("ws://already/v1/ws"), "ws://already/v1/ws");
    // The scheme is read whatever its case, and stray spaces are dropped.
    assert_eq!(
        to_websocket_url(" HTTP://localhost:23373/v1/ws "),
        "ws://localhost:23373/v1/ws"
    );
    assert_eq!(to_websocket_url("Https://h/v1/ws"), "wss://h/v1/ws");
    assert_eq!(to_websocket_url("WS://h/v1/ws"), "ws://h/v1/ws");
}

/// Plays the user: opens the consent page, which the fake approves by
/// redirecting to the loopback listener.
fn approving_browser() -> impl FnOnce(&str) -> Result<()> {
    |url: &str| {
        let url = url.to_owned();
        tokio::spawn(async move {
            let page = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .unwrap();
            assert!(page.text().await.unwrap().contains("<h1>Connected</h1>"));
        });
        Ok(())
    }
}

#[tokio::test]
async fn the_whole_approval_ends_with_credentials() {
    let fake = FakeBeeper::start().await;
    let credentials = authorize(&fake.base_url(), approving_browser())
        .await
        .unwrap();
    assert_eq!(credentials["accessToken"], fake.token());
    assert_eq!(credentials["tokenType"], "Bearer");
    assert_eq!(credentials["scope"], "read write");
    assert!(credentials["obtainedAt"].as_u64().unwrap() > 1_700_000_000_000);
    assert!(credentials["expiresIn"].is_null());

    let register = &fake.requests_to("/oauth/register")[0];
    assert_eq!(register.body["client_name"], "Better Beeper Rust");
    assert_eq!(register.body["token_endpoint_auth_method"], "none");
    assert_eq!(register.body["grant_types"], json!(["authorization_code"]));
    assert_eq!(register.body["scope"], "read write");
    let redirect = register.body["redirect_uris"][0].as_str().unwrap();
    assert!(
        redirect.starts_with("http://127.0.0.1:") && redirect.ends_with("/callback"),
        "{redirect}"
    );

    let consent = &fake.requests_to("/oauth/authorize")[0];
    assert_eq!(consent.query_value("client_id"), Some("client-1"));
    assert_eq!(consent.query_value("response_type"), Some("code"));
    assert_eq!(consent.query_value("code_challenge_method"), Some("S256"));
    assert_eq!(consent.query_value("redirect_uri"), Some(redirect));
    assert_eq!(consent.query_value("scope"), Some("read write"));

    // The fake checks the PKCE verifier against the challenge, so reaching
    // here means the two matched.
    let token = &fake.requests_to("/oauth/token")[0];
    assert!(
        token
            .content_type
            .as_deref()
            .unwrap()
            .starts_with("application/x-www-form-urlencoded")
    );
    let form = String::from_utf8_lossy(&token.raw).into_owned();
    assert!(
        form.contains("grant_type=authorization_code") && form.contains("client_id=client-1"),
        "{form}"
    );
}

/// Plays a browser that lands on the loopback listener with whatever query
/// the test wants, instead of the one Beeper would send.
fn forging_browser(
    query: &'static str,
    seen: Arc<Mutex<String>>,
) -> impl FnOnce(&str) -> Result<()> {
    move |url: &str| {
        let consent = reqwest::Url::parse(url).unwrap();
        let redirect = consent
            .query_pairs()
            .find(|(k, _)| k == "redirect_uri")
            .unwrap()
            .1
            .into_owned();
        tokio::spawn(async move {
            let page = reqwest::Client::builder().no_proxy().build().unwrap();
            let body = page
                .get(format!("{redirect}?{query}"))
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap();
            *seen.lock().unwrap() = body;
        });
        Ok(())
    }
}

async fn authorize_with(fake: &FakeBeeper, query: &'static str) -> (Error, String) {
    let seen = Arc::new(Mutex::new(String::new()));
    let err = authorize(&fake.base_url(), forging_browser(query, seen.clone()))
        .await
        .unwrap_err();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let page = seen.lock().unwrap().clone();
    (err, page)
}

#[tokio::test]
async fn a_redirect_with_the_wrong_state_is_refused() {
    let fake = FakeBeeper::start().await;
    let (err, _) = authorize_with(&fake, "code=stolen&state=not-ours").await;
    assert_eq!(err.code(), "state_mismatch");
    assert_eq!(
        err.to_string(),
        "OAuth state mismatch - possible CSRF, aborting."
    );
    assert!(
        fake.requests_to("/oauth/token").is_empty(),
        "a code with the wrong state was exchanged"
    );
}

#[tokio::test]
async fn a_denial_is_reported_in_beepers_words_and_shown_escaped() {
    let fake = FakeBeeper::start().await;
    let (err, page) = authorize_with(
        &fake,
        "error=access_denied&error_description=The+user+said+%3Cno%3E",
    )
    .await;
    assert_eq!(err.code(), "access_denied");
    assert_eq!(err.to_string(), "The user said <no>");
    assert!(
        page.contains("<h1>Authorization failed</h1><p>The user said &lt;no&gt;</p>"),
        "{page}"
    );
}

#[tokio::test]
async fn a_browser_that_cannot_be_opened_is_an_error() {
    let fake = FakeBeeper::start().await;
    let err = authorize(&fake.base_url(), |_| Err(Error::other("no browser")))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "authorize_failed");
    assert_eq!(
        err.to_string(),
        "Could not open the Beeper approval page: no browser"
    );
}

#[tokio::test]
async fn an_approval_that_never_comes_times_out() {
    let fake = FakeBeeper::start().await;
    let err = authorize_within(&fake.base_url(), |_| Ok(()), Duration::from_millis(150))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "auth_timeout");
    assert_eq!(
        err.to_string(),
        "Timed out waiting for authorization in Beeper."
    );
}

#[tokio::test]
async fn a_stray_request_to_the_listener_does_not_end_the_wait() {
    let fake = FakeBeeper::start().await;
    let open = |url: &str| {
        let consent = reqwest::Url::parse(url).unwrap();
        let redirect = consent
            .query_pairs()
            .find(|(k, _)| k == "redirect_uri")
            .unwrap()
            .1
            .into_owned();
        let url = url.to_owned();
        tokio::spawn(async move {
            let browser = reqwest::Client::builder().no_proxy().build().unwrap();
            let stray = browser
                .get(redirect.replace("/callback", "/favicon.ico"))
                .send()
                .await
                .unwrap();
            assert_eq!(stray.status().as_u16(), 404);
            let empty = browser.get(&redirect).send().await.unwrap();
            assert_eq!(empty.status().as_u16(), 200);
            browser.get(url).send().await.unwrap();
        });
        Ok(())
    };
    let credentials = authorize(&fake.base_url(), open).await.unwrap();
    assert_eq!(credentials["accessToken"], fake.token());
}

#[tokio::test]
async fn a_refused_registration_or_exchange_says_why() {
    let fake = FakeBeeper::start().await;
    fake.fail_next(500, json!("registration is closed"));
    let err = authorize(&fake.base_url(), |_| Ok(())).await.unwrap_err();
    assert_eq!(err.code(), "register_failed");
    assert_eq!(
        err.to_string(),
        "Client registration failed (500): registration is closed"
    );
}

#[tokio::test]
async fn a_pasted_token_is_checked_with_beeper() {
    let fake = FakeBeeper::start().await;
    let good = verify_manual_token(&fake.base_url(), &fake.token())
        .await
        .unwrap();
    assert_eq!(good["accessToken"], fake.token());
    assert_eq!(good["identity"]["name"], "Test User");
    assert!(good["expiresIn"].is_null());

    let err = verify_manual_token(&fake.base_url(), "wrong")
        .await
        .unwrap_err();
    assert_eq!(err.code(), "invalid_token");
    assert_eq!(err.to_string(), "Beeper rejected that token (401).");
}

#[tokio::test]
async fn revoking_tells_beeper_and_never_fails() {
    let fake = FakeBeeper::start().await;
    let revoked = revoke(&fake.base_url(), "tok").await;
    assert_eq!(
        revoked,
        Revoked {
            ok: true,
            status: 200,
            error: None
        }
    );
    let request = &fake.requests_to("/oauth/revoke")[0];
    assert_eq!(request.authorization.as_deref(), Some("Bearer tok"));
    assert_eq!(String::from_utf8_lossy(&request.raw), "token=tok");

    let port = fake.port();
    fake.stop().await;
    let gone = revoke(&format!("http://127.0.0.1:{port}"), "tok").await;
    assert!(!gone.ok);
    assert_eq!(gone.status, 0);
    assert!(gone.error.is_some());
}

#[tokio::test]
async fn a_connection_that_says_nothing_does_not_hold_up_the_approval() {
    // Browsers open connections ahead of need and may never use them.
    let fake = FakeBeeper::start().await;
    let open = |url: &str| {
        let consent = reqwest::Url::parse(url).unwrap();
        let redirect = consent
            .query_pairs()
            .find(|(k, _)| k == "redirect_uri")
            .unwrap()
            .1
            .into_owned();
        let port = reqwest::Url::parse(&redirect).unwrap().port().unwrap();
        let url = url.to_owned();
        tokio::spawn(async move {
            let idle = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_secs(2)).await;
            drop(idle);
        });
        Ok(())
    };
    let credentials = authorize_within(&fake.base_url(), open, Duration::from_millis(1500))
        .await
        .unwrap();
    assert_eq!(credentials["accessToken"], fake.token());
}
