//! Signing in to Beeper Desktop.
//!
//! OAuth 2.0 with PKCE (RFC 7636) and dynamic client registration (RFC
//! 7591) against the local Beeper server. The app registers itself as a
//! public client, opens Beeper's consent page in the user's browser, and
//! catches the redirect on a throwaway listener on the loopback interface.
//! The user clicks Approve once.
//!
//! A token made by hand in Beeper's settings can be pasted instead.

use crate::config::{oauth, timing};
use crate::{Error, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// The name Beeper shows on its consent page and under Approved connections.
pub const CLIENT_NAME: &str = "Better Beeper Rust";
pub const CLIENT_URI: &str = "https://developers.beeper.com/desktop-api/";

fn auth_error(code: &str, message: impl Into<String>) -> Error {
    Error::Auth {
        code: code.to_owned(),
        message: message.into(),
    }
}

fn random_base64url(bytes: usize) -> String {
    let mut buffer = vec![0_u8; bytes];
    getrandom::fill(&mut buffer).expect("the operating system has a source of randomness");
    URL_SAFE_NO_PAD.encode(buffer)
}

/// 32 random bytes as 43 characters, inside RFC 7636's 43 to 128.
pub fn create_code_verifier() -> String {
    random_base64url(32)
}

/// The S256 challenge for a verifier.
pub fn create_code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn random_state() -> String {
    random_base64url(16)
}

/// Turns an http(s) address into its ws(s) equivalent.
pub fn to_websocket_url(http_url: &str) -> String {
    let url = http_url.trim();
    let Some((scheme, rest)) = url.split_once(':') else {
        return url.to_owned();
    };
    match scheme.to_ascii_lowercase().as_str() {
        "https" | "wss" => format!("wss:{rest}"),
        "http" | "ws" => format!("ws:{rest}"),
        _ => url.to_owned(),
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(timing::REQUEST_TIMEOUT)
        .build()
        .expect("the HTTP client has no configuration that can fail")
}

fn join(base_url: &str, path: &str) -> Result<reqwest::Url> {
    reqwest::Url::parse(base_url)
        .and_then(|base| base.join(path))
        .map_err(|err| {
            auth_error(
                "bad_address",
                format!("Beeper's address is not usable: {err}"),
            )
        })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn unreachable(base_url: &str, err: reqwest::Error) -> Error {
    Error::Unreachable {
        base_url: base_url.to_owned(),
        cause: err.to_string(),
    }
}

/// Registers this app as a public client. Beeper only supports public
/// clients, which is what a desktop app should be.
async fn register_client(base_url: &str, redirect_uri: &str) -> Result<Value> {
    let response = http()
        .post(join(base_url, oauth::REGISTER_PATH)?)
        .json(&json!({
            "client_name": CLIENT_NAME,
            "client_uri": CLIENT_URI,
            "redirect_uris": [redirect_uri],
            "grant_types": ["authorization_code"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
            "scope": oauth::SCOPE,
        }))
        .send()
        .await
        .map_err(|err| unreachable(base_url, err))?;
    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        return Err(auth_error(
            "register_failed",
            format!("Client registration failed ({}): {detail}", status.as_u16()),
        ));
    }
    Ok(response.json().await.unwrap_or(Value::Null))
}

/// What the redirect carried.
#[derive(Debug, Default)]
struct Callback {
    code: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
    state: Option<String>,
}

fn escape_html(value: &str) -> String {
    crate::entities::encode_entities(value)
}

fn decode(text: &str) -> String {
    percent_encoding::percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// Reads one request from a browser and answers it. Returns the callback
/// when the request was for `/callback`.
async fn answer(mut socket: tokio::net::TcpStream) -> Option<Callback> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 2048];
    while !buffer.windows(4).any(|w| w == b"\r\n\r\n") && buffer.len() < 16 * 1024 {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buffer);
    let target = head.lines().next()?.split_whitespace().nth(1)?.to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));

    let (status, page, callback) = if path == "/callback" {
        let mut callback = Callback::default();
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = Some(decode(value)).filter(|v| !v.is_empty());
            match decode(key).as_str() {
                "code" => callback.code = value,
                "error" => callback.error = value,
                "error_description" => callback.error_description = value,
                "state" => callback.state = value,
                _ => {}
            }
        }
        let body = match &callback.error {
            Some(error) => format!(
                "<h1>Authorization failed</h1><p>{}</p><p>You can close this window.</p>",
                escape_html(callback.error_description.as_deref().unwrap_or(error))
            ),
            None => format!(
                "<h1>Connected</h1><p>Return to {CLIENT_NAME}. You can close this window.</p>"
            ),
        };
        let page = format!(
            "<!doctype html><meta charset=\"utf-8\"><title>{CLIENT_NAME}</title>\n<body style=\"font:16px system-ui;padding:40px\">{body}</body>"
        );
        ("200 OK", page, Some(callback))
    } else {
        ("404 Not Found", "Not found".to_owned(), None)
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
    callback.filter(|c| c.code.is_some() || c.error.is_some())
}

/// How long one connection to the listener is given to send its request.
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Waits for the browser to arrive at the loopback listener.
///
/// Every connection is answered on its own. A browser opens connections
/// ahead of need and may never send anything on them, and one such
/// connection must not keep the real redirect waiting behind it.
async fn wait_for_callback(listener: &TcpListener) -> Callback {
    let (found, mut callbacks) = tokio::sync::mpsc::unbounded_channel();
    loop {
        tokio::select! {
            Some(callback) = callbacks.recv() => return callback,
            accepted = listener.accept() => {
                let Ok((socket, _)) = accepted else { continue };
                let found = found.clone();
                tokio::spawn(async move {
                    let answered = tokio::time::timeout(CONNECTION_READ_TIMEOUT, answer(socket)).await;
                    if let Ok(Some(callback)) = answered {
                        let _ = found.send(callback);
                    }
                });
            }
        }
    }
}

async fn exchange_code(
    base_url: &str,
    client_id: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<Value> {
    let response = http()
        .post(join(base_url, oauth::TOKEN_PATH)?)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", code_verifier),
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
        ])
        .send()
        .await
        .map_err(|err| unreachable(base_url, err))?;
    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        return Err(auth_error(
            "token_failed",
            format!("Token exchange failed ({}): {detail}", status.as_u16()),
        ));
    }
    Ok(response.json().await.unwrap_or(Value::Null))
}

/// Runs the whole approval and returns the credentials to store.
///
/// `open_browser` is given Beeper's consent page to show the user. The call
/// waits up to five minutes for the user to approve.
pub async fn authorize(
    base_url: &str,
    open_browser: impl FnOnce(&str) -> Result<()>,
) -> Result<Value> {
    authorize_within(base_url, open_browser, timing::AUTH_TIMEOUT).await
}

/// `authorize`, with the wait given. Tests use a short one.
pub async fn authorize_within(
    base_url: &str,
    open_browser: impl FnOnce(&str) -> Result<()>,
    wait: Duration,
) -> Result<Value> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let redirect_uri = format!(
        "http://127.0.0.1:{}/callback",
        listener.local_addr()?.port()
    );

    let client = register_client(base_url, &redirect_uri).await?;
    let client_id = client
        .get("client_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let code_verifier = create_code_verifier();
    let state = random_state();

    let mut authorize_url = join(base_url, oauth::AUTHORIZE_PATH)?;
    authorize_url
        .query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", oauth::SCOPE)
        .append_pair("code_challenge", &create_code_challenge(&code_verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state);

    open_browser(authorize_url.as_str()).map_err(|err| {
        auth_error(
            "authorize_failed",
            format!("Could not open the Beeper approval page: {err}"),
        )
    })?;

    let result = tokio::time::timeout(wait, wait_for_callback(&listener))
        .await
        .map_err(|_| {
            auth_error(
                "auth_timeout",
                "Timed out waiting for authorization in Beeper.",
            )
        })?;
    drop(listener);

    if let Some(error) = &result.error {
        return Err(auth_error(
            "access_denied",
            result.error_description.as_deref().unwrap_or(error),
        ));
    }
    if result.state.as_deref() != Some(state.as_str()) {
        return Err(auth_error(
            "state_mismatch",
            "OAuth state mismatch - possible CSRF, aborting.",
        ));
    }
    let Some(code) = result.code else {
        return Err(auth_error(
            "no_code",
            "Beeper did not return an authorization code.",
        ));
    };

    let tokens = exchange_code(base_url, client_id, &code, &code_verifier, &redirect_uri).await?;
    let text = |key: &str, fallback: &str| {
        tokens
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .unwrap_or(fallback)
            .to_owned()
    };
    let Some(access_token) = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    else {
        return Err(auth_error(
            "token_failed",
            "Beeper did not return an access token.",
        ));
    };
    Ok(json!({
        "accessToken": access_token,
        "tokenType": text("token_type", "Bearer"),
        "scope": text("scope", oauth::SCOPE),
        "obtainedAt": now_ms(),
        "expiresIn": tokens.get("expires_in").filter(|v| v.is_number()),
    }))
}

/// Checks a pasted token with Beeper and returns the credentials to store.
pub async fn verify_manual_token(base_url: &str, access_token: &str) -> Result<Value> {
    let response = http()
        .get(join(base_url, oauth::USERINFO_PATH)?)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|err| unreachable(base_url, err))?;
    let status = response.status();
    if !status.is_success() {
        return Err(auth_error(
            "invalid_token",
            format!("Beeper rejected that token ({}).", status.as_u16()),
        ));
    }
    let identity = response.json::<Value>().await.unwrap_or_else(|_| json!({}));
    Ok(json!({
        "accessToken": access_token,
        "tokenType": "Bearer",
        "scope": oauth::SCOPE,
        "obtainedAt": now_ms(),
        "expiresIn": null,
        "identity": identity,
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revoked {
    pub ok: bool,
    /// The HTTP status, or 0 when Beeper could not be reached.
    pub status: u16,
    pub error: Option<String>,
}

/// Tells Beeper to forget the token. Never fails: disconnecting removes the
/// local copy whatever Beeper says.
pub async fn revoke(base_url: &str, access_token: &str) -> Revoked {
    let sent = match join(base_url, oauth::REVOKE_PATH) {
        Ok(url) => http()
            .post(url)
            .bearer_auth(access_token)
            .form(&[("token", access_token)])
            .send()
            .await
            .map_err(|err| err.to_string()),
        Err(err) => Err(err.to_string()),
    };
    match sent {
        Ok(response) => Revoked {
            ok: response.status().is_success(),
            status: response.status().as_u16(),
            error: None,
        },
        Err(error) => Revoked {
            ok: false,
            status: 0,
            error: Some(error),
        },
    }
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
