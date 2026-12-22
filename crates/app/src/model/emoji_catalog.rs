//! Emoji with the words they are found by, for the picker of the
//! message box. A few hundred would be a font's worth; these are the
//! ones people send.

/// Each emoji and the words that find it: its Unicode name, and for
/// some the words people use for it.
pub const CATALOG: [(&str, &str); 173] = [
    ("\u{1F600}", "grinning face happy smile"),
    ("\u{1F603}", "smiling face with open mouth"),
    ("\u{1F604}", "smiling face with open mouth and smiling eyes"),
    ("\u{1F601}", "grinning face with smiling eyes"),
    (
        "\u{1F606}",
        "smiling face with open mouth and tightly-closed eyes",
    ),
    (
        "\u{1F605}",
        "smiling face with open mouth and cold sweat phew nervous",
    ),
    ("\u{1F602}", "face with tears of joy laugh lol"),
    ("\u{1F923}", "rolling on the floor laughing laugh rofl lol"),
    ("\u{1F60A}", "smiling face with smiling eyes happy smile"),
    ("\u{1F642}", "slightly smiling face"),
    ("\u{1F643}", "upside-down face"),
    ("\u{1F609}", "winking face wink"),
    ("\u{1F60D}", "smiling face with heart-shaped eyes"),
    (
        "\u{1F970}",
        "smiling face with smiling eyes and three hearts",
    ),
    ("\u{1F618}", "face throwing a kiss kiss"),
    ("\u{1F60B}", "face savouring delicious food"),
    ("\u{1F61B}", "face with stuck-out tongue"),
    ("\u{1F61C}", "face with stuck-out tongue and winking eye"),
    (
        "\u{1F92A}",
        "grinning face with one large and one small eye",
    ),
    ("\u{1F914}", "thinking face hmm think"),
    ("\u{1F928}", "face with one eyebrow raised"),
    ("\u{1F610}", "neutral face"),
    ("\u{1F611}", "expressionless face"),
    ("\u{1F636}", "face without mouth"),
    ("\u{1F644}", "face with rolling eyes eye roll"),
    ("\u{1F60F}", "smirking face"),
    ("\u{1F62C}", "grimacing face"),
    ("\u{1F60C}", "relieved face"),
    ("\u{1F614}", "pensive face"),
    ("\u{1F634}", "sleeping face sleep tired"),
    ("\u{1F912}", "face with thermometer"),
    ("\u{1F922}", "nauseated face"),
    ("\u{1F92E}", "face with open mouth vomiting"),
    ("\u{1F975}", "overheated face"),
    ("\u{1F976}", "freezing face"),
    ("\u{1F60E}", "smiling face with sunglasses cool"),
    ("\u{1F913}", "nerd face"),
    ("\u{1F973}", "face with party horn and party hat"),
    ("\u{1F615}", "confused face"),
    ("\u{1F61F}", "worried face"),
    ("\u{1F641}", "slightly frowning face"),
    ("\u{1F62E}", "face with open mouth"),
    ("\u{1F62F}", "hushed face"),
    ("\u{1F632}", "astonished face"),
    ("\u{1F633}", "flushed face"),
    ("\u{1F97A}", "face with pleading eyes"),
    ("\u{1F622}", "crying face sad cry"),
    ("\u{1F62D}", "loudly crying face sad cry sob"),
    ("\u{1F631}", "face screaming in fear scared shock"),
    ("\u{1F624}", "face with look of triumph"),
    ("\u{1F621}", "pouting face angry mad"),
    ("\u{1F92C}", "serious face with symbols covering mouth"),
    ("\u{1F608}", "smiling face with horns"),
    ("\u{1F480}", "skull"),
    ("\u{1F47B}", "ghost"),
    ("\u{1F916}", "robot face"),
    ("\u{1F4A9}", "pile of poo"),
    ("\u{1F648}", "see-no-evil monkey"),
    ("\u{1F649}", "hear-no-evil monkey"),
    ("\u{1F64A}", "speak-no-evil monkey"),
    ("\u{2764}\u{FE0F}", "red heart love"),
    ("\u{1F9E1}", "orange heart"),
    ("\u{1F49B}", "yellow heart"),
    ("\u{1F49A}", "green heart"),
    ("\u{1F499}", "blue heart"),
    ("\u{1F49C}", "purple heart"),
    ("\u{1F5A4}", "black heart"),
    ("\u{1F90D}", "white heart"),
    ("\u{1F494}", "broken heart"),
    ("\u{1F495}", "two hearts"),
    ("\u{1F496}", "sparkling heart"),
    ("\u{1F4AF}", "hundred points symbol hundred perfect"),
    ("\u{1F4A5}", "collision symbol"),
    ("\u{1F4AB}", "dizzy symbol"),
    ("\u{1F4A6}", "splashing sweat symbol"),
    ("\u{1F44D}", "thumbs up sign yes ok like good"),
    ("\u{1F44E}", "thumbs down sign no dislike bad"),
    ("\u{1F44C}", "ok hand sign"),
    ("\u{270C}\u{FE0F}", "victory hand"),
    ("\u{1F91E}", "hand with index and middle fingers crossed"),
    ("\u{1F91F}", "i love you hand sign"),
    ("\u{1F918}", "sign of the horns"),
    ("\u{1F44B}", "waving hand sign hello bye wave hi"),
    ("\u{1F91A}", "raised back of hand"),
    ("\u{270B}\u{FE0F}", "raised hand"),
    ("\u{1F44F}", "clapping hands sign clap bravo"),
    ("\u{1F64C}", "person raising both hands in celebration"),
    ("\u{1F64F}", "person with folded hands thanks please pray"),
    ("\u{1F4AA}", "flexed biceps"),
    ("\u{1F440}", "eyes look see"),
    ("\u{1F9E0}", "brain"),
    ("\u{1F476}", "baby"),
    ("\u{1F389}", "party popper party celebrate congrats"),
    ("\u{1F38A}", "confetti ball"),
    ("\u{1F381}", "wrapped present"),
    ("\u{1F382}", "birthday cake"),
    ("\u{1F388}", "balloon"),
    ("\u{1F3C6}", "trophy"),
    ("\u{26BD}\u{FE0F}", "soccer ball"),
    ("\u{1F3C0}", "basketball and hoop"),
    ("\u{1F3AE}", "video game"),
    ("\u{1F3B5}", "musical note"),
    ("\u{1F3B6}", "multiple musical notes"),
    ("\u{1F525}", "fire fire lit hot"),
    ("\u{2B50}\u{FE0F}", "white medium star"),
    ("\u{1F31F}", "glowing star"),
    ("\u{2728}\u{FE0F}", "sparkles"),
    ("\u{26A1}\u{FE0F}", "high voltage sign"),
    ("\u{2600}\u{FE0F}", "black sun with rays"),
    ("\u{1F319}", "crescent moon"),
    ("\u{1F308}", "rainbow"),
    ("\u{2601}\u{FE0F}", "cloud"),
    ("\u{2614}\u{FE0F}", "umbrella with rain drops"),
    ("\u{2744}\u{FE0F}", "snowflake"),
    ("\u{1F339}", "rose"),
    ("\u{1F33B}", "sunflower"),
    ("\u{1F332}", "evergreen tree"),
    ("\u{1F34E}", "red apple"),
    ("\u{1F355}", "slice of pizza"),
    ("\u{1F354}", "hamburger"),
    ("\u{1F35F}", "french fries"),
    ("\u{1F32E}", "taco"),
    ("\u{1F363}", "sushi"),
    ("\u{1F370}", "shortcake"),
    ("\u{1F36A}", "cookie"),
    ("\u{2615}\u{FE0F}", "hot beverage coffee tea"),
    ("\u{1F37A}", "beer mug"),
    ("\u{1F377}", "wine glass"),
    ("\u{1F942}", "clinking glasses"),
    ("\u{1F697}", "automobile"),
    ("\u{2708}\u{FE0F}", "airplane"),
    ("\u{1F680}", "rocket rocket launch ship"),
    ("\u{1F3E0}", "house building"),
    ("\u{1F4BC}", "briefcase"),
    ("\u{1F4BB}", "personal computer"),
    ("\u{1F4F1}", "mobile phone"),
    ("\u{1F4F7}", "camera"),
    ("\u{1F4DE}", "telephone receiver"),
    ("\u{1F4E7}", "e-mail symbol"),
    ("\u{1F4C5}", "calendar"),
    ("\u{1F4CC}", "pushpin"),
    ("\u{1F4CE}", "paperclip"),
    ("\u{270F}\u{FE0F}", "pencil"),
    ("\u{1F4DD}", "memo"),
    ("\u{1F4DA}", "books"),
    ("\u{1F4A1}", "electric light bulb"),
    ("\u{1F512}", "lock"),
    ("\u{1F511}", "key"),
    ("\u{1F4B0}", "money bag"),
    ("\u{2705}\u{FE0F}", "white heavy check mark done yes check"),
    ("\u{274C}\u{FE0F}", "cross mark no wrong cross"),
    ("\u{2753}\u{FE0F}", "black question mark ornament question"),
    (
        "\u{2757}\u{FE0F}",
        "heavy exclamation mark symbol exclamation important",
    ),
    ("\u{26A0}\u{FE0F}", "warning sign warning careful"),
    ("\u{1F6AB}", "no entry sign"),
    ("\u{23F0}\u{FE0F}", "alarm clock"),
    ("\u{23F3}\u{FE0F}", "hourglass with flowing sand"),
    ("\u{1F436}", "dog face"),
    ("\u{1F431}", "cat face"),
    ("\u{1F42D}", "mouse face"),
    ("\u{1F43B}", "bear face"),
    ("\u{1F43C}", "panda face"),
    ("\u{1F438}", "frog face"),
    ("\u{1F435}", "monkey face"),
    ("\u{1F984}", "unicorn face"),
    ("\u{1F41D}", "honeybee"),
    ("\u{1F41B}", "bug bug"),
    ("\u{1F98B}", "butterfly"),
    ("\u{1F422}", "turtle"),
    ("\u{1F40D}", "snake"),
    ("\u{1F419}", "octopus"),
    ("\u{1F42C}", "dolphin"),
    ("\u{1F433}", "spouting whale"),
];

/// As many as the picker shows at once.
pub const SHOWN_MOST: usize = 40;

/// The emoji whose words hold every word that was typed, in the
/// catalog's order. With nothing typed, the first ones.
pub fn search(query: &str) -> Vec<&'static str> {
    let wanted: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    CATALOG
        .iter()
        .filter(|(emoji, words)| {
            wanted
                .iter()
                .all(|word| words.contains(word.as_str()) || *emoji == word.as_str())
        })
        .map(|(emoji, _)| *emoji)
        .take(SHOWN_MOST)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_are_found_by_the_words_for_them() {
        assert_eq!(search("thumbs up"), ["\u{1F44D}"]);
        assert!(search("heart").len() > 5);
        assert_eq!(search("heart").first(), Some(&"\u{1F60D}"));
        assert!(search("LOL").contains(&"\u{1F602}"));
        assert!(search("party").contains(&"\u{1F389}"));
        assert_eq!(search("red heart"), ["\u{2764}\u{FE0F}"]);
        assert!(search("no such thing").is_empty());
        // Nothing typed: the first ones, and no more than are shown.
        assert_eq!(search("").len(), SHOWN_MOST);
        assert_eq!(search("  ")[0], CATALOG[0].0);
        assert!(search("face").len() <= SHOWN_MOST);
    }

    #[test]
    fn the_catalog_has_no_emoji_twice_and_only_small_words() {
        let mut seen = std::collections::HashSet::new();
        for (emoji, words) in CATALOG {
            assert!(seen.insert(emoji), "{emoji} twice");
            assert!(!emoji.is_empty() && !words.is_empty());
            assert_eq!(words, words.to_lowercase(), "{words}");
            assert!(words.is_ascii(), "{words}");
        }
    }
}
