//! Where Beeper Desktop is and how it is asked.
//!
//! Beeper Desktop runs a local HTTP server. The real endpoints are discovered
//! at startup through the unauthenticated `GET /v1/info`; the values here are
//! the fallbacks, so the app can still say "start Beeper" when discovery fails.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

pub const DEFAULT_BASE_URL: &str = "http://localhost:23373";

/// What `encodeURIComponent` leaves alone besides letters and digits.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// `encodeURIComponent`.
pub fn encode_component(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

pub mod endpoints {
    use super::encode_component as enc;

    pub const INFO: &str = "/v1/info";
    pub const ACCOUNTS: &str = "/v1/accounts";
    pub const CHATS: &str = "/v1/chats";
    pub const CHATS_SEARCH: &str = "/v1/chats/search";
    pub const MESSAGES_SEARCH: &str = "/v1/messages/search";
    pub const SEARCH: &str = "/v1/search";
    pub const ASSETS_UPLOAD: &str = "/v1/assets/upload";
    pub const ASSETS_UPLOAD_BASE64: &str = "/v1/assets/upload/base64";
    pub const ASSETS_DOWNLOAD: &str = "/v1/assets/download";
    pub const ASSETS_SERVE: &str = "/v1/assets/serve";

    pub fn accounts_contacts(account_id: &str) -> String {
        format!("/v1/accounts/{}/contacts/list", enc(account_id))
    }
    pub fn chat(chat_id: &str) -> String {
        format!("/v1/chats/{}", enc(chat_id))
    }
    pub fn chat_archive(chat_id: &str) -> String {
        format!("/v1/chats/{}/archive", enc(chat_id))
    }
    pub fn chat_read(chat_id: &str) -> String {
        format!("/v1/chats/{}/read", enc(chat_id))
    }
    pub fn chat_unread(chat_id: &str) -> String {
        format!("/v1/chats/{}/unread", enc(chat_id))
    }
    pub fn messages(chat_id: &str) -> String {
        format!("/v1/chats/{}/messages", enc(chat_id))
    }
    pub fn message(chat_id: &str, message_id: &str) -> String {
        format!("/v1/chats/{}/messages/{}", enc(chat_id), enc(message_id))
    }
    pub fn message_reactions(chat_id: &str, message_id: &str) -> String {
        format!(
            "/v1/chats/{}/messages/{}/reactions",
            enc(chat_id),
            enc(message_id)
        )
    }
    pub fn message_reaction(chat_id: &str, message_id: &str, reaction_key: &str) -> String {
        format!(
            "/v1/chats/{}/messages/{}/reactions/{}",
            enc(chat_id),
            enc(message_id),
            enc(reaction_key)
        )
    }
}

/// OAuth 2.0 with PKCE (RFC 7636). Beeper's local server is a public client:
/// `token_endpoint_auth_method` is "none" and only S256 challenges are offered.
pub mod oauth {
    pub const SCOPE: &str = "read write";
    pub const REGISTER_PATH: &str = "/oauth/register";
    pub const AUTHORIZE_PATH: &str = "/oauth/authorize";
    pub const TOKEN_PATH: &str = "/oauth/token";
    pub const REVOKE_PATH: &str = "/oauth/revoke";
    pub const USERINFO_PATH: &str = "/oauth/userinfo";
    pub const INTROSPECT_PATH: &str = "/oauth/introspect";
}

pub mod timing {
    use std::time::Duration;

    /// The user has to click "approve" inside Beeper, so this is generous.
    pub const AUTH_TIMEOUT: Duration = Duration::from_secs(5 * 60);
    pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
    /// The WebSocket reconnect backoff starts here and doubles to the maximum.
    pub const WS_RETRY_MIN: Duration = Duration::from_secs(1);
    pub const WS_RETRY_MAX: Duration = Duration::from_secs(30);
}

pub mod page {
    pub const CHATS: u32 = 50;
    pub const MESSAGES: u32 = 50;
    pub const SEARCH_CHATS: u32 = 50;
    /// Beeper answers a message search asking for more than 20 with a 400.
    pub const SEARCH_MESSAGES: u32 = 20;
    pub const CONTACTS: u32 = 50;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_encoded_as_encode_uri_component_does() {
        assert_eq!(endpoints::chat("!a b:x"), "/v1/chats/!a%20b%3Ax");
        assert_eq!(encode_component("-_.!~*'()"), "-_.!~*'()");
        assert_eq!(
            encode_component("a/b?c=d&e#f+g@h"),
            "a%2Fb%3Fc%3Dd%26e%23f%2Bg%40h"
        );
    }

    #[test]
    fn an_emoji_reaction_key_is_encoded_as_utf8() {
        assert_eq!(
            endpoints::message_reaction("c", "m", "\u{1F44D}"),
            "/v1/chats/c/messages/m/reactions/%F0%9F%91%8D"
        );
    }

    #[test]
    fn every_path_matches_the_javascript_map() {
        assert_eq!(
            endpoints::accounts_contacts("a 1"),
            "/v1/accounts/a%201/contacts/list"
        );
        assert_eq!(endpoints::chat_archive("c"), "/v1/chats/c/archive");
        assert_eq!(endpoints::chat_read("c"), "/v1/chats/c/read");
        assert_eq!(endpoints::chat_unread("c"), "/v1/chats/c/unread");
        assert_eq!(endpoints::messages("c"), "/v1/chats/c/messages");
        assert_eq!(endpoints::message("c", "m"), "/v1/chats/c/messages/m");
        assert_eq!(
            endpoints::message_reactions("c", "m"),
            "/v1/chats/c/messages/m/reactions"
        );
    }

    #[test]
    fn limits_match_the_javascript_config() {
        assert_eq!(page::SEARCH_MESSAGES, 20);
        assert_eq!(timing::REQUEST_TIMEOUT.as_secs(), 30);
        assert_eq!(timing::AUTH_TIMEOUT.as_secs(), 300);
        assert_eq!(timing::WS_RETRY_MIN.as_secs(), 1);
        assert_eq!(timing::WS_RETRY_MAX.as_secs(), 30);
    }
}
