//! The message box's spell checker on Windows: the system's own, in the
//! user's language, with the user's own dictionary. Not tested and not run
//! here; turning what it finds into ranges of the text is in
//! `model::spelling`, which is.

use std::ops::Range;

use gpui::{App, SharedString};
use gpui_component::input::SpellChecker;
use windows::Win32::Globalization::{
    GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::core::{HSTRING, PWSTR};

use crate::model::spelling::{MAX_GUESSES, byte_ranges, language_candidates};

/// The system's checker for one language.
pub struct WindowsSpellChecker {
    checker: ISpellChecker,
}

impl WindowsSpellChecker {
    /// The checker for the user's language, or the nearest there is one
    /// for. Nothing when the system has none: the box then checks nothing.
    pub fn for_user() -> Option<WindowsSpellChecker> {
        unsafe {
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            // 85 is LOCALE_NAME_MAX_LENGTH.
            let mut name = [0u16; 85];
            let length = GetUserDefaultLocaleName(&mut name);
            let locale = String::from_utf16_lossy(&name[..length.max(0) as usize]);
            for language in language_candidates(&locale) {
                let tag = HSTRING::from(language.as_str());
                if factory.IsSupported(&tag).is_ok_and(|yes| yes.as_bool())
                    && let Ok(checker) = factory.CreateSpellChecker(&tag)
                {
                    return Some(WindowsSpellChecker { checker });
                }
            }
            None
        }
    }
}

impl SpellChecker for WindowsSpellChecker {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        unsafe {
            let Ok(errors) = self.checker.Check(&HSTRING::from(text)) else {
                return Vec::new();
            };
            loop {
                let mut error = None;
                // S_FALSE, which is not an error, ends the list.
                if errors.Next(&mut error).0 != 0 {
                    break;
                }
                let Some(error) = error else {
                    break;
                };
                if let (Ok(start), Ok(length)) = (error.StartIndex(), error.Length()) {
                    found.push((start, length));
                }
            }
        }
        byte_ranges(text, &found)
    }

    fn guesses(&self, word: &str, _: &App) -> Vec<SharedString> {
        let mut guesses = Vec::new();
        unsafe {
            let Ok(suggestions) = self.checker.Suggest(&HSTRING::from(word)) else {
                return guesses;
            };
            while guesses.len() < MAX_GUESSES {
                let mut next = [PWSTR::null()];
                if suggestions.Next(&mut next, None).0 != 0 || next[0].is_null() {
                    break;
                }
                let guess = next[0].to_string();
                // The string is the caller's to free.
                CoTaskMemFree(Some(next[0].0 as *const _));
                if let Ok(guess) = guess
                    && !guess.is_empty()
                {
                    guesses.push(guess.into());
                }
            }
        }
        guesses
    }

    fn learn(&self, word: &str, _: &mut App) {
        unsafe {
            // Kept in the user's own dictionary, for every app that uses
            // the system's checker.
            let _ = self.checker.Add(&HSTRING::from(word));
        }
    }
}
