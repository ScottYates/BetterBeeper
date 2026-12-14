//! The marks of the networks, drawn in the badge on a chat's picture. The
//! shapes and the names they answer to are the Electron app's
//! (`network-icons.js`); this file is made from that one.

/// The mark of each network: the inside of a 16 by 16 SVG. A mark is one
/// colour, written `currentColor`, unless it is listed in `own_colours`.
const GLYPHS: &[(&str, &str)] = &[
    (
        "beeper",
        r##"<path d="M5.6 3.4H3.2v9.2h2.4M10.4 3.4h2.4v9.2h-2.4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M6.2 6.2 9.8 9.8M9.8 6.2 6.2 9.8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"##,
    ),
    (
        "signal",
        r##"<path d="M8 2.6c-3.2 0-5.6 2-5.6 4.6 0 1.4.8 2.7 2 3.6v2l2.3-1.3c.4.1.9.1 1.3.1 3.2 0 5.6-2 5.6-4.4S11.2 2.6 8 2.6Z" fill="currentColor"/>"##,
    ),
    (
        "facebook",
        r##"<path d="M13.8 2c-.9-.1-1.6-.2-2.4-.2-2.9 0-4.8 1.8-4.8 4.9v1.7H4.2v2.8h2.4v5.1h3.4V11.2h2.8l.4-2.8H10V6.8c0-1.1.5-1.6 1.7-1.6.6 0 1.4.1 2 .3Z" fill="currentColor"/>"##,
    ),
    (
        "whatsapp",
        r##"<path d="M8 2.4a5.6 5.6 0 0 0-4.8 8.5L2.6 13.9l3.1-.6A5.6 5.6 0 1 0 8 2.4Z" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/><path d="M6.2 5.9c-.2 0-.5.1-.6.4-.2.3-.2.7 0 1 .4.9 1.1 1.6 2.1 2 .4.2.8.1 1-.1l.3-.4-.9-.6-.4.3c-.5-.2-.9-.6-1.1-1.1l.3-.4-.6-.9-.4-.2Z" fill="currentColor"/>"##,
    ),
    (
        "telegram",
        r##"<circle cx="8" cy="8" r="6.1" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M4.9 7.6 11.6 5 9.9 11.6l-1.6-.6-1 .9-.2-1.4 2.9-2.8-3.5 1.4-.6-.5Z" fill="currentColor"/>"##,
    ),
    (
        "instagram",
        r##"<rect x="2.6" y="2.6" width="10.8" height="10.8" rx="3.1" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="8" cy="8" r="2.6" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="11.1" cy="4.9" r="1" fill="currentColor"/>"##,
    ),
    (
        "discord",
        r##"<path d="M8 2.6c2 0 3.4.5 3.4.5l.6 1.2s1.3.5 2 1.6c.6 1 .8 2.6.8 2.6s-.9 2.4-1.7 2.9c-.8.5-2 .6-2 .6l-.5-1.1s-1.3.3-2.6.3-2.6-.3-2.6-.3L4.9 11s-1.2-.1-2-.6C2.1 9.9 1.2 7.5 1.2 7.5s.2-1.6.8-2.6c.7-1.1 2-1.6 2-1.6l.6-1.2s1.4-.5 3.4-.5Z" fill="currentColor"/>"##,
    ),
    (
        "sms",
        r##"<path d="M8 2.9c-3.1 0-5.6 1.9-5.6 4.3 0 1.3.8 2.5 2 3.3v2.1l2.2-1.2c.4.1.9.1 1.4.1 3.1 0 5.6-1.9 5.6-4.3S11.1 2.9 8 2.9Z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"##,
    ),
    (
        "imessage",
        r##"<path d="M8 2.6c-3.3 0-5.9 2.1-5.9 4.7 0 2.6 2.6 4.7 5.9 4.7.6 0 1.2-.1 1.7-.2l2.3 1-.5-1.9c1.5-.8 2.4-2.2 2.4-3.6 0-2.6-2.6-4.7-5.9-4.7Z" fill="currentColor"/>"##,
    ),
    (
        "gmail",
        r##"<rect x="2.4" y="4" width="11.2" height="8" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="m2.9 4.7 5.1 3.9 5.1-3.9" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"##,
    ),
    (
        "google chat",
        r##"<path d="M8 2.8c-3.1 0-5.6 1.9-5.6 4.3s2.5 4.3 5.6 4.3c.5 0 1-.1 1.5-.2l2 1-.4-1.7c1.5-.8 2.5-2 2.5-3.4 0-2.4-2.5-4.3-5.6-4.3Z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M9.9 6.3a2.3 2.3 0 1 0 0 3.4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><path d="M9.5 8h1.8" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"##,
    ),
    (
        "x / twitter",
        r##"<path d="M3.3 3.3 12.7 12.7M12.7 3.3 3.3 12.7" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"##,
    ),
    (
        "linkedin",
        r##"<rect x="2.6" y="2.6" width="10.8" height="10.8" rx="1.8" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="5.4" cy="5.6" r="1" fill="currentColor"/><path d="M4.5 7.3h1.8v4.1H4.5zM7.8 7.3h1.7v.6c.3-.4.8-.7 1.6-.7 1.3 0 1.9.8 1.9 2.2v2h-1.8V9.7c0-.6-.3-1-.8-1s-.9.4-.9 1v2.6H7.8z" fill="currentColor"/>"##,
    ),
    (
        "tiktok",
        r##"<path d="M9.4 2.4h2c.1 1 .5 1.8 1.2 2.3.6.4 1.3.6 2 .6v2c-.7 0-1.4-.2-2-.5v3.6a3.6 3.6 0 1 1-3.6-3.6c.3 0 .6 0 .8.1v2.1a1.6 1.6 0 1 0 1.1 1.5V2.4Z" fill="currentColor"/>"##,
    ),
    (
        "reddit",
        r##"<circle cx="8" cy="9.4" r="3.1" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="6.4" cy="9.2" r="0.85" fill="currentColor"/><path d="M8 5.1c1.9 0 3.5.5 4.6 1.4M6.2 4.1 5.5 2.6M9.8 4.1l.7-1.5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"##,
    ),
    (
        "bluesky",
        r##"<path d="M8 5.4C6.7 3.6 4.3 1.9 2.9 2.2 1.5 2.5 1.2 5.6 1.5 7.2c.3 1.7 1.9 2.2 3.3 2-1.9.3-2.2 1.7-1.2 3 .9 1.2 2.4.2 3.2-1.4.4.8.7 1.5 1.2 2 .5-.5.8-1.2 1.2-2 .8 1.6 2.3 2.6 3.2 1.4 1-1.3.7-2.7-1.2-3 1.4.2 3-.3 3.3-2 .3-1.6 0-4.7-1.4-5-1.4-.3-3.8 1.4-5.1 3.2Z" fill="currentColor"/>"##,
    ),
    (
        "steam",
        r##"<circle cx="8" cy="8" r="6.1" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="10" cy="6" r="1.9" fill="currentColor"/><path d="M2.2 10.4 8 12.4" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/><circle cx="4.6" cy="5.4" r="0.9" fill="currentColor"/>"##,
    ),
    (
        "slack",
        r##"<path d="M6.4 2.5 5.2 13.5M11 2.5 9.8 13.5M3 5.9h11M2.6 10.1h11" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>"##,
    ),
    (
        "zoom",
        r##"<rect x="2.2" y="4.4" width="7.6" height="7.2" rx="1.8" fill="currentColor"/><path d="m10.4 8.4 3.4-2.3v5.8l-3.4-2.3z" fill="currentColor"/>"##,
    ),
    (
        "line",
        r##"<path d="M8 2.9c-3.2 0-5.7 1.9-5.7 4.3 0 2.4 2.5 4.3 5.7 4.3.5 0 1 0 1.4-.2l2.2 1-.5-1.8c1.6-.8 2.6-2 2.6-3.3 0-2.4-2.5-4.3-5.7-4.3Z" fill="currentColor"/>"##,
    ),
    (
        "wechat",
        r##"<path d="M6.2 3.1c-2.6 0-4.7 1.7-4.7 3.8 0 1.2.7 2.3 1.8 3l-.5 1.6 1.9-1c.5.1 1 .2 1.5.2h.4a3.6 3.6 0 0 1-.2-1.2c0-2.1 2.1-3.8 4.7-3.8h.4C11.1 4.4 8.9 3.1 6.2 3.1Z" fill="currentColor"/><path d="M14.5 8.3c0-1.9-1.9-3.4-4.2-3.4S6.1 6.4 6.1 8.3s1.9 3.4 4.2 3.4c.5 0 1-.1 1.4-.2l1.6.9-.4-1.4c.9-.6 1.6-1.6 1.6-2.7Z" fill="currentColor"/>"##,
    ),
    (
        "nextcloud",
        r##"<circle cx="8" cy="8" r="6.1" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M8 4.4a3.6 3.6 0 0 1 3.4 2.4M8 11.6A3.6 3.6 0 0 1 4.6 9.2M8 4.4v7.2" fill="none" stroke="currentColor" stroke-width="1.2"/>"##,
    ),
    (
        "pinterest",
        r##"<path d="M6.7 13.6 8.6 7.8m-.8-1c0-1.2.9-2.1 2.2-2.1s2.1.9 2.1 2.1c0 2-1.3 2.9-2.6 2.9-.8 0-1.3-.5-1.2-1.3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"##,
    ),
    (
        "twitch",
        r##"<path d="M3 2.6h10.2v6.9l-2.6 2.6h-2l-1.9 2v-2H3V2.6Z" fill="currentColor"/><path d="M6.3 5.4v3M9.3 5.4v3" fill="none" stroke="#18181b" stroke-width="1.3" stroke-linecap="round"/>"##,
    ),
];

/// A mark that brings its own colours and the disc it needs to be seen on.
/// Google Voice is green on green on its brand colour.
const OWN_COLOURS: &[(&str, &str, &str)] = &[(
    "google voice",
    "#111614",
    r##"<defs><linearGradient id="nv" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#00c9a7"/><stop offset="0.5" stop-color="#3ed16b"/><stop offset="1" stop-color="#25c55f"/></linearGradient></defs><path d="M4.5 8.3C4.8 4.2 7.4 1.3 10.3 1.3c2.6 0 4.3 1.4 4.3 3.8 0 2.1-1.4 3.6-3.7 3.9Z" fill="url(#nv)"/><path d="M3.1 7.6c-.4 3 1.7 6 5.1 6.4 2.1.2 3.8-.8 4.2-2.4" fill="none" stroke="url(#nv)" stroke-width="2.55" stroke-linecap="round"/>"##,
)];

/// The names a network goes by, each with the mark it gets.
pub(crate) const ALIASES: &[(&str, &str)] = &[
    ("matrix", "beeper"),
    ("beeper (matrix)", "beeper"),
    ("beeper", "beeper"),
    ("messenger", "facebook"),
    ("facebook/messenger", "facebook"),
    ("facebook", "facebook"),
    ("google voice", "google voice"),
    ("googlevoice", "google voice"),
    ("signal", "signal"),
    ("whatsapp", "whatsapp"),
    ("telegram", "telegram"),
    ("instagram", "instagram"),
    ("discord", "discord"),
    ("sms", "sms"),
    ("sms / rcs", "sms"),
    ("rcs", "sms"),
    ("imessage", "imessage"),
    ("apple messages", "imessage"),
    ("gmail", "gmail"),
    ("email", "gmail"),
    ("outlook", "gmail"),
    ("google chat", "google chat"),
    ("x / twitter", "x / twitter"),
    ("twitter", "x / twitter"),
    ("x", "x / twitter"),
    ("linkedin", "linkedin"),
    ("tiktok", "tiktok"),
    ("reddit", "reddit"),
    ("bluesky", "bluesky"),
    ("steam", "steam"),
    ("slack", "slack"),
    ("zoom", "zoom"),
    ("line", "line"),
    ("wechat", "wechat"),
    ("nextcloud", "nextcloud"),
    ("pinterest", "pinterest"),
    ("twitch", "twitch"),
];

fn alias(name: &str) -> Option<&'static str> {
    ALIASES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, glyph)| *glyph)
}

/// Which mark a network gets, by its name as Beeper gives it. Nothing for
/// a network without one: its badge shows letters.
pub fn glyph_for(network: &str) -> Option<&'static str> {
    let raw = network.trim().to_lowercase();
    if raw.is_empty() {
        return None;
    }
    if let Some(glyph) = alias(&raw) {
        return Some(glyph);
    }
    // "Signal (work)" is Signal.
    let stripped = match (raw.ends_with(')'), raw.find('(')) {
        (true, Some(open)) => raw[..open].trim(),
        _ => raw.as_str(),
    };
    if let Some(glyph) = alias(stripped) {
        return Some(glyph);
    }
    // "iMessage, SMS": the first part that is known.
    stripped
        .split(['/', ','])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .find_map(alias)
}

/// The disc a network's badge needs, when its mark brings its own colours.
/// Otherwise the badge is the network's brand colour.
pub fn badge_background(network: &str) -> Option<&'static str> {
    let glyph = glyph_for(network)?;
    OWN_COLOURS
        .iter()
        .find(|(key, _, _)| *key == glyph)
        .map(|(_, disc, _)| *disc)
}

/// The mark of a network as an SVG document, drawn in `colour` (as
/// `#rrggbb`) where the mark has no colours of its own. It is three times
/// the size of the largest badge, so it stays sharp when scaled down.
pub fn svg(network: &str, colour: &str) -> Option<String> {
    let glyph = glyph_for(network)?;
    let body = match OWN_COLOURS.iter().find(|(key, _, _)| *key == glyph) {
        Some((_, _, body)) => (*body).to_owned(),
        None => GLYPHS
            .iter()
            .find(|(key, _)| *key == glyph)?
            .1
            .replace("currentColor", colour),
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" viewBox=\"0 0 16 16\">{body}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_cut_at_its_first_parenthesis() {
        assert_eq!(glyph_for("Signal (a) (b)"), Some("signal"));
        assert_eq!(glyph_for("Signal (a (b))"), Some("signal"));
        assert_eq!(glyph_for("Signal (work)"), Some("signal"));
    }

    #[test]
    fn a_network_is_known_by_any_of_its_names() {
        assert_eq!(glyph_for("WhatsApp"), Some("whatsapp"));
        assert_eq!(glyph_for("Signal (work)"), Some("signal"));
        assert_eq!(glyph_for("Facebook/Messenger"), Some("facebook"));
        assert_eq!(glyph_for("SMS / RCS"), Some("sms"));
        assert_eq!(glyph_for("Google Voice"), Some("google voice"));
        assert_eq!(glyph_for("Unknown Net"), None);
        assert_eq!(glyph_for(""), None);
        assert_eq!(glyph_for("X"), Some("x / twitter"));
        assert_eq!(glyph_for("iMessage, SMS"), Some("imessage"));
        assert_eq!(glyph_for("  TELEGRAM  "), Some("telegram"));
    }

    #[test]
    fn every_name_has_a_mark_and_every_mark_is_a_drawing() {
        for (name, glyph) in ALIASES {
            assert!(
                GLYPHS.iter().any(|(key, _)| key == glyph)
                    || OWN_COLOURS.iter().any(|(key, _, _)| key == glyph),
                "{name} names {glyph}, which has no mark"
            );
        }
        for (name, _) in ALIASES {
            let document = svg(name, "#ffffff").unwrap();
            assert!(document.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\""));
            assert!(document.ends_with("</svg>"));
            assert!(!document.contains("currentColor"), "{name}");
        }
    }

    #[test]
    fn a_mark_is_drawn_in_the_colour_asked_for_unless_it_has_its_own() {
        let signal = svg("Signal", "#ffffff").unwrap();
        assert!(signal.contains("fill=\"#ffffff\""));
        assert_eq!(badge_background("Signal"), None);
        let voice = svg("Google Voice", "#ffffff").unwrap();
        assert!(voice.contains("linearGradient") && !voice.contains("#ffffff"));
        assert_eq!(badge_background("Google Voice"), Some("#111614"));
        assert_eq!(svg("Unknown Net", "#ffffff"), None);
        assert_eq!(badge_background("Unknown Net"), None);
    }
}
