//! The message box's spell checker as the box sees it. The checking is
//! done somewhere else, off the main thread, and takes a moment; the box
//! asks while it draws and needs an answer at once. So this keeps the last
//! answer and gives it for as long as the text is the one it was for.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use gpui::{App, SharedString};
use gpui_component::input::SpellChecker;

/// Does the checking. Its answers come back through `SpellCache::store`.
pub trait Engine {
    /// Asks for `text` to be checked.
    fn check(&self, text: String);
    /// Accepts `word` as spelled right from now on.
    fn learn(&self, word: String);
}

/// What the engine found in a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub text: String,
    /// The misspelled words, as ranges of bytes of the text.
    pub ranges: Vec<Range<usize>>,
    /// The guesses for each of those words.
    pub guesses: HashMap<String, Vec<String>>,
}

#[derive(Default)]
struct Known {
    /// The text last sent to be checked.
    asked: Option<String>,
    /// The answer for it, once it is there.
    answer: Option<Checked>,
}

pub struct SpellCache {
    engine: Box<dyn Engine>,
    known: RefCell<Known>,
}

impl SpellCache {
    pub fn new(engine: Box<dyn Engine>) -> SpellCache {
        SpellCache {
            engine,
            known: RefCell::new(Known::default()),
        }
    }

    /// Takes in an answer. Returns whether it is for the text now in the
    /// box, so the box is only drawn again for an answer that matters.
    pub fn store(&self, checked: Checked) -> bool {
        let mut known = self.known.borrow_mut();
        if known.asked.as_deref() != Some(checked.text.as_str()) {
            return false;
        }
        known.answer = Some(checked);
        true
    }
}

impl SpellChecker for SpellCache {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        let mut known = self.known.borrow_mut();
        if known.asked.as_deref() != Some(text) {
            known.asked = Some(text.to_owned());
            // An empty box needs no checking.
            if text.trim().is_empty() {
                known.answer = Some(Checked {
                    text: text.to_owned(),
                    ..Checked::default()
                });
            } else {
                self.engine.check(text.to_owned());
            }
        }
        match &known.answer {
            Some(answer) if answer.text == text => answer.ranges.clone(),
            // Not checked yet: nothing is underlined until it is.
            _ => Vec::new(),
        }
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        self.known
            .borrow()
            .answer
            .as_ref()
            .and_then(|answer| answer.guesses.get(word))
            .map(|guesses| guesses.iter().map(SharedString::from).collect())
            .unwrap_or_default()
    }

    fn learn(&self, word: &str, _: &mut App) {
        self.engine.learn(word.to_owned());
        // The answer in hand still has the word in it: asked again.
        *self.known.borrow_mut() = Known::default();
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::TestAppContext;

    use super::*;

    #[derive(Default)]
    struct Asked {
        checks: RefCell<Vec<String>>,
        learned: RefCell<Vec<String>>,
    }

    impl Engine for Rc<Asked> {
        fn check(&self, text: String) {
            self.checks.borrow_mut().push(text);
        }
        fn learn(&self, word: String) {
            self.learned.borrow_mut().push(word);
        }
    }

    fn teh(text: &str) -> Checked {
        Checked {
            text: text.to_owned(),
            ranges: vec![Range { start: 0, end: 3 }],
            guesses: HashMap::from([("teh".to_owned(), vec!["the".to_owned(), "ten".to_owned()])]),
        }
    }

    #[gpui::test]
    fn a_text_is_sent_once_and_underlined_when_its_answer_is_in(cx: &mut TestAppContext) {
        let asked = Rc::new(Asked::default());
        let cache = SpellCache::new(Box::new(asked.clone()));
        cx.update(|cx| {
            // Drawn three times before the answer: asked once, nothing yet.
            for _ in 0..3 {
                assert!(cache.misspelled_words("teh cat", cx).is_empty());
            }
            assert_eq!(asked.checks.borrow().as_slice(), ["teh cat"]);
            assert!(cache.guesses("teh", cx).is_empty());
            assert!(cache.store(teh("teh cat")));
            assert_eq!(cache.misspelled_words("teh cat", cx), teh("").ranges);
            assert_eq!(cache.guesses("teh", cx), ["the", "ten"]);
            assert!(cache.guesses("cat", cx).is_empty());
            assert_eq!(asked.checks.borrow().len(), 1);
        });
    }

    #[gpui::test]
    fn an_answer_for_a_text_that_has_changed_is_not_used(cx: &mut TestAppContext) {
        let asked = Rc::new(Asked::default());
        let cache = SpellCache::new(Box::new(asked.clone()));
        cx.update(|cx| {
            cache.misspelled_words("teh", cx);
            cache.misspelled_words("teh c", cx);
            // The answer for the older text comes in late.
            assert!(!cache.store(teh("teh")));
            assert!(cache.misspelled_words("teh c", cx).is_empty());
            assert!(cache.store(teh("teh c")));
            assert_eq!(cache.misspelled_words("teh c", cx).len(), 1);
            // Typing on: the old ranges are not laid over the new text.
            assert!(cache.misspelled_words("teh ca", cx).is_empty());
            assert_eq!(asked.checks.borrow().as_slice(), ["teh", "teh c", "teh ca"]);
        });
    }

    #[gpui::test]
    fn an_empty_box_asks_nothing_and_learning_asks_again(cx: &mut TestAppContext) {
        let asked = Rc::new(Asked::default());
        let cache = SpellCache::new(Box::new(asked.clone()));
        cx.update(|cx| {
            assert!(cache.misspelled_words("", cx).is_empty());
            assert!(cache.misspelled_words("  \n", cx).is_empty());
            assert!(asked.checks.borrow().is_empty());
            cache.misspelled_words("teh", cx);
            cache.store(teh("teh"));
            cache.learn("teh", cx);
            assert_eq!(asked.learned.borrow().as_slice(), ["teh"]);
            // Not underlined while the new answer is on its way.
            assert!(cache.misspelled_words("teh", cx).is_empty());
            assert_eq!(asked.checks.borrow().as_slice(), ["teh", "teh"]);
        });
    }
}
