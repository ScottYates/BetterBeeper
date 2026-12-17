//! The app window on made-up data, with no Beeper Desktop needed.
//!
//! A fake Beeper is started inside this process and filled with a few
//! chats. Nothing is read from or written to the real data folders.
//!
//!     cargo run -p better-beeper-app --example demo
//!
//! `BB_DEMO_OPEN=<chat id>` opens a chat at start (`family`, `sam`, `work`).
//! `BB_DEMO_THEME=light` or `dark` picks the theme. `BB_DEMO_SCALE=1.3` sets
//! the text size, `BB_DEMO_SETTINGS=1` opens the settings, `BB_DEMO_MENU=0`
//! opens the first menu, `BB_DEMO_VIEWER=1` opens the picture viewer, and `BB_DEMO_UPDATE=1` has a newer build to find.
#![cfg_attr(windows, windows_subsystem = "windows")]

use bb_core::Service;
use bb_core::paths::data_dirs_under;
use bb_core::service::Endpoints;
use bb_core::testing::FakeBeeper;
use bb_core::token_store::NoProtector;
use better_beeper_app::store::backend::Backend;
use serde_json::{Value, json};

const ME: &str = "@me:beeper.com";

fn at(minutes_ago: i64) -> Value {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    json!(now - minutes_ago * 60_000)
}

fn seed(fake: &FakeBeeper, picture: &std::path::Path) {
    for (id, name, user) in [
        ("@ana:x", "Ana Keller", "ana.k"),
        ("@andre:x", "Andre Silva", "+1 555 0177"),
        ("@tom:x", "Tom Reed", "tom"),
    ] {
        fake.seed_contact(json!({"id": id, "fullName": name, "username": user}));
    }
    fake.seed_account(json!({"accountID": "signal-1", "network": "Signal",
        "user": {"id": ME, "fullName": "Scott"}, "status": "connected"}));
    let me = json!({"id": ME, "fullName": "Scott", "isSelf": true});

    fake.seed_chat(json!({"id": "family", "title": "Family", "type": "group", "network": "WhatsApp",
        "accountID": "signal-1", "unreadCount": 3, "lastActivity": at(2),
        "participants": {"total": 5, "items": [me, {"id": "@ana:x", "fullName": "Ana", "isAdmin": true, "username": "ana.k"}, {"id": "@tom:x", "fullName": "Tom", "phoneNumber": "+1 555 0142"}]}}));
    fake.seed_chat(json!({"id": "sam", "title": "Sam Lee", "type": "single", "network": "Signal",
        "accountID": "signal-1", "isPinned": true, "lastActivity": at(40),
        "participants": {"items": [me, {"id": "@sam:x", "fullName": "Sam Lee", "phoneNumber": "+1 555 0100"}]}}));
    fake.seed_chat(
        json!({"id": "work", "title": "Platform team", "type": "group", "network": "Slack",
        "accountID": "signal-1", "isMuted": true, "unreadCount": 120, "lastActivity": at(60 * 26),
        "draft": {"text": "I can take the on-call swap"},
        "participants": {"total": 42, "items": [me, {"id": "@priya:x", "fullName": "Priya"}]}}),
    );
    fake.seed_chat(
        json!({"id": "note", "title": "Note to self", "type": "single", "network": "Signal",
        "accountID": "signal-1", "lastActivity": at(60 * 24 * 3), "participants": {"items": [me]}}),
    );
    for i in 0..30 {
        fake.seed_chat(json!({"id": format!("old-{i}"), "title": format!("Older chat {}", i + 1), "type": "single",
            "network": "Telegram", "accountID": "signal-1", "lastActivity": at(60 * 24 * (8 + i * 9))}));
    }
    fake.seed_chat(
        json!({"id": "archived", "title": "Old project", "type": "group", "isArchived": true,
        "accountID": "signal-1", "lastActivity": at(60 * 24 * 400)}),
    );

    let msg = |id: &str, chat: &str, who: (&str, &str), minutes_ago: i64, text: &str| {
        json!({"id": id, "chatID": chat, "accountID": "signal-1", "senderID": who.0, "senderName": who.1,
            "isSender": who.0 == ME, "timestamp": at(minutes_ago), "text": text})
    };
    let (ana, tom, scott) = (("@ana:x", "Ana"), ("@tom:x", "Tom"), (ME, "Scott"));
    let mut family = vec![
        msg(
            "f1",
            "family",
            ana,
            60 * 30,
            "Is everyone still coming on Saturday?",
        ),
        msg(
            "f2",
            "family",
            tom,
            60 * 29,
            "Yes. I will bring the **big** cooler and the folding chairs.",
        ),
        msg(
            "f3",
            "family",
            scott,
            60 * 28,
            "Count me in. Directions are here: https://example.com/park/north-entrance",
        ),
        msg(
            "f4",
            "family",
            ana,
            60 * 5,
            "<p>Shopping list:</p><ul><li>Charcoal</li><li>Corn</li><li>Lemonade</li></ul><blockquote>and <em>no</em> more paper plates</blockquote>",
        ),
        msg(
            "f5",
            "family",
            ana,
            60 * 5 - 1,
            "A long one to check wrapping: Supercalifragilisticexpialidocious_and_a_file_name_with_no_spaces_at_all_that_keeps_going_and_going_and_going_past_the_edge.tar.gz and then normal words follow so the line has to wrap more than once inside the bubble.",
        ),
        msg(
            "f6",
            "family",
            tom,
            12,
            "Failed to download attachment\n\nhere is the map",
        ),
        msg("f7", "family", scott, 10, "Got it, thanks."),
        msg("f8", "family", scott, 9, "I will be there at 5."),
        msg("f9", "family", tom, 3, "See you then"),
        msg(
            "f10",
            "family",
            ana,
            2,
            "`code` and ~~struck~~ and _italic_",
        ),
    ];
    family[1]["reactions"] =
        json!([{"key": "\u{1F44D}", "userIDs": [ME, "@ana:x"]}, {"key": "\u{2764}", "count": 1}]);
    family[2]["seen"] = json!({"@ana:x": at(60 * 27), "@tom:x": at(60 * 26)});
    family[2]["editedTimestamp"] = at(60 * 27);
    family[6]["linkedMessageID"] = json!("f6");
    family[6]["seen"] = json!({"@tom:x": at(8)});
    family[3]["attachments"] = json!([{"id": "a1", "fileName": "list.pdf", "fileSize": 48_213, "mimeType": "application/pdf"}]);
    family[1]["attachments"] = json!([{"id": "a2", "type": "img", "fileName": "garden.png", "mimeType": "image/png",
        "srcURL": picture.to_string_lossy(), "size": {"width": 480, "height": 300}}]);
    // An animated GIF, which the app plays itself.
    family[9]["attachments"] = json!([{"id": "a3", "type": "img", "fileName": "wave.gif", "mimeType": "image/gif",
        "srcURL": picture.with_file_name("wave.gif").to_string_lossy(), "size": {"width": 240, "height": 150}}]);
    family[8]["isDeleted"] = json!(true);
    fake.seed_messages("family", family);

    let sam = ("@sam:x", "Sam Lee");
    fake.seed_messages(
        "sam",
        (0..60)
            .map(|i| {
                let who = if i % 3 == 0 { scott } else { sam };
                msg(
                    &format!("s{i}"),
                    "sam",
                    who,
                    60 * 24 * 2 - i * 45,
                    &format!("Message number {} in this chat", i + 1),
                )
            })
            .collect(),
    );
    fake.seed_messages(
        "work",
        vec![msg(
            "w1",
            "work",
            ("@priya:x", "Priya"),
            60 * 26,
            "Who can swap on-call this weekend?",
        )],
    );
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("the demo's runtime could not start");
    let fake = runtime.block_on(FakeBeeper::start());

    let root = std::env::temp_dir().join(format!("better-beeper-rust-demo-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("the demo's folder could not be made");
    // A made-up picture, in the folder Beeper keeps media in.
    let picture = root.join("BeeperTexts").join("media").join("garden.png");
    std::fs::create_dir_all(picture.parent().unwrap())
        .expect("the demo's media folder could not be made");
    image::RgbImage::from_fn(480, 300, |x, y| {
        let sky = y < 170;
        let sun = (x as i32 - 360).pow(2) + (y as i32 - 70).pow(2) < 34 * 34;
        match (sun, sky) {
            (true, _) => image::Rgb([250, 214, 90]),
            (false, true) => image::Rgb([96, 160 + (y / 4) as u8, 232]),
            (false, false) => image::Rgb([60 + (x % 40) as u8, 150 - ((y - 170) / 3) as u8, 70]),
        }
    })
    .save(&picture)
    .expect("the demo's picture could not be written");
    // A made-up animation of four frames: a bar that moves across.
    {
        let file = std::fs::File::create(picture.with_file_name("wave.gif"))
            .expect("the demo's animation could not be made");
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .expect("the demo's animation could not be written");
        for n in 0..4u32 {
            let frame = image::RgbaImage::from_fn(240, 150, |x, _| {
                if x / 60 == n {
                    image::Rgba([250, 214, 90, 255])
                } else {
                    image::Rgba([40, 90, 160, 255])
                }
            });
            encoder
                .encode_frame(image::Frame::from_parts(
                    frame,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(400, 1),
                ))
                .expect("the demo's animation could not be written");
        }
    }
    seed(&fake, &picture);
    // A newer build to find, so the update bar can be seen.
    fake.serve_json(
        "/releases",
        json!([{"tag_name": "rust-v99.0.0", "html_url": "https://github.com/ScottYates/BetterBeeper/releases"}]),
    );
    let releases = if std::env::var("BB_DEMO_UPDATE").is_ok() {
        "/releases"
    } else {
        "/no-releases"
    };
    fake.serve_json("/no-releases", json!([]));
    let update_url = format!("{}{releases}", fake.base_url());
    let (service, events) = Service::start_on(
        runtime.handle().clone(),
        data_dirs_under(&root),
        Box::new(NoProtector),
    )
    .expect("the service could not start");
    service.set_endpoints(Endpoints {
        base_url: fake.base_url(),
        mcp_url: fake.mcp_url(),
        ws_url: fake.ws_url(),
    });
    if std::env::var("BB_DEMO_SIGNED_OUT").is_err() {
        runtime
            .block_on(service.auth_manual(&fake.token()))
            .expect("the fake refused its own token");
    }
    let mut patch = serde_json::Map::new();
    if let Ok(theme) = std::env::var("BB_DEMO_THEME") {
        patch.insert("theme".to_owned(), Value::from(theme));
    }
    if let Some(scale) = std::env::var("BB_DEMO_SCALE")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        patch.insert("textScale".to_owned(), Value::from(scale));
    }
    let _ = service.settings_set(patch);

    better_beeper_app::run_with(
        Backend::from_service(service).with_update_url(update_url),
        events,
        better_beeper_app::Launch {
            open_chat: std::env::var("BB_DEMO_OPEN").ok(),
            open_settings: std::env::var("BB_DEMO_SETTINGS").is_ok(),
            open_menu: std::env::var("BB_DEMO_MENU")
                .ok()
                .and_then(|n| n.parse().ok()),
            open_viewer: std::env::var("BB_DEMO_VIEWER")
                .is_ok()
                .then(|| picture.clone()),
            message_menu: std::env::var("BB_DEMO_MESSAGE_MENU").ok(),
            attach: std::env::var("BB_DEMO_ATTACH").is_ok(),
            edit: std::env::var("BB_DEMO_EDIT").is_ok(),
            fold: std::env::var("BB_DEMO_FOLD").ok(),
            filter: std::env::var("BB_DEMO_FILTER").ok(),
            search: std::env::var("BB_DEMO_SEARCH").ok(),
            find: std::env::var("BB_DEMO_FIND").ok(),
            members: std::env::var("BB_DEMO_MEMBERS").is_ok(),
            new_chat: std::env::var("BB_DEMO_NEW_CHAT").ok(),
            jobs: std::env::var("BB_DEMO_JOBS").is_ok(),
            views: std::env::var("BB_DEMO_VIEWS").is_ok(),
            share: std::env::var("BB_DEMO_SHARE").ok(),
            ..Default::default()
        },
    );
    let _ = std::fs::remove_dir_all(&root);
}
