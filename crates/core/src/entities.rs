//! Character references in text that arrives already encoded.
//!
//! Some bridges send text with HTML character references in it: a chat title
//! arrives as `Tom &amp; Jerry`. The app shows text as text, so those are
//! resolved once, on the way to the screen. Only the five references a bridge
//! actually writes are resolved by name; `&copy;` stays as written, because
//! turning it into a sign would be rewriting what the sender typed.

use crate::jsstr::{utf16_len, utf16_prefix};

const NAMED: [(&str, char); 5] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
];

/// What a reference body is, if it is one. The body is the text between the
/// `&` and the `;`.
enum Body<'a> {
    Decimal(&'a str),
    Hex(&'a str),
    Name(&'a str),
}

fn parse_body(body: &str) -> Option<Body<'_>> {
    if let Some(digits) = body.strip_prefix('#') {
        if let Some(hex) = digits.strip_prefix(['x', 'X']) {
            let ok = (1..=6).contains(&hex.len()) && hex.bytes().all(|b| b.is_ascii_hexdigit());
            return ok.then_some(Body::Hex(hex));
        }
        let ok = (1..=7).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
        return ok.then_some(Body::Decimal(digits));
    }
    let ok = (2..=10).contains(&body.len()) && body.bytes().all(|b| b.is_ascii_alphabetic());
    ok.then_some(Body::Name(body))
}

/// The character a reference stands for, or nothing if this app leaves it.
fn resolve(body: &Body<'_>) -> Option<char> {
    let code = match body {
        Body::Name(name) => {
            let name = name.to_ascii_lowercase();
            return NAMED.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        }
        Body::Decimal(digits) => digits.parse::<u32>().ok()?,
        Body::Hex(hex) => u32::from_str_radix(hex, 16).ok()?,
    };
    if code < 1 {
        return None;
    }
    char::from_u32(code)
}

/// Resolves character references, once.
pub fn decode_entities(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // The longest body is "#" and seven digits, so the ";" is close or absent.
        let end = after.bytes().take(11).position(|b| b == b';');
        let reference = end.and_then(|end| parse_body(&after[..end]).map(|body| (end, body)));
        match reference {
            Some((end, body)) => {
                match resolve(&body) {
                    Some(ch) => out.push(ch),
                    None => out.push_str(&rest[at..at + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Escapes text for HTML.
pub fn encode_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Cuts text to `max` UTF-16 code units without cutting a reference in half.
///
/// A cut that lands inside `&amp;` keeps the whole reference, so the clipped
/// text still decodes. A `max` of zero means no limit. A character that would
/// straddle the cut is left out whole.
pub fn clip_text(value: &str, max: usize) -> String {
    if max == 0 || utf16_len(value) <= max {
        return value.to_owned();
    }
    let head = utf16_prefix(value, max);
    let Some(amp) = head.rfind('&') else {
        return head.to_owned();
    };
    let fragment = &head[amp + 1..];
    let named = NAMED.iter().any(|(name, _)| name.starts_with(fragment));
    if !named && !is_numeric_start(fragment) {
        return head.to_owned();
    }
    let rest = &value[head.len()..];
    let Some(finished) = finishing_run(rest) else {
        return head.to_owned();
    };
    let body = format!("{fragment}{}", &finished[..finished.len() - 1]);
    if parse_body(&body).is_some() {
        format!("{head}{finished}")
    } else {
        head.to_owned()
    }
}

/// `/^#([0-9]{0,7}|x[0-9a-fA-F]{0,6})$/i`: the start of a numeric reference.
fn is_numeric_start(fragment: &str) -> bool {
    let Some(digits) = fragment.strip_prefix('#') else {
        return false;
    };
    if digits.len() <= 7 && digits.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    match digits.strip_prefix(['x', 'X']) {
        Some(hex) => hex.len() <= 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => false,
    }
}

/// `/^[a-zA-Z0-9]{0,12};/`: the rest of a reference, with its semicolon.
fn finishing_run(rest: &str) -> Option<&str> {
    let end = rest.bytes().take(13).position(|b| b == b';')?;
    rest[..end]
        .bytes()
        .all(|b| b.is_ascii_alphanumeric())
        .then_some(&rest[..=end])
}

#[cfg(test)]
#[path = "rules_tests/entities.rs"]
mod tests;
