//! The message box's spell checker on Windows: the system's own, with the
//! user's own dictionary. Not tested and not run here; what does not need
//! Windows is in `model::spelling` and `store::spelling`, which are.
//!
//! The checker is reached through COM and may wait on another process,
//! and Windows hands out window messages to a waiting main thread. The
//! box asks about its text while it is drawn. So the checker lives on a
//! thread of its own, and the box is answered from what that thread last
//! sent back.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Globalization::{
    CORRECTIVE_ACTION_DELETE, GetUserDefaultLocaleName, GetUserPreferredUILanguages, ISpellChecker,
    ISpellCheckerFactory, MUI_LANGUAGE_NAME, SpellCheckerFactory,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::core::{HSTRING, PWSTR};

use crate::model::spelling::{MAX_GUESSES, byte_ranges, languages, multi_string, words_to_guess};
use crate::store::spelling::{Checked, Engine};

enum Request {
    Check(String),
    Learn(String),
}

/// Sends the box's texts to the checker's thread.
pub struct WindowsSpelling {
    requests: Sender<Request>,
}

impl WindowsSpelling {
    /// Starts the checker's thread. Its answers go to `answers`. When the
    /// system has no checker the thread ends and nothing is ever answered,
    /// so nothing is underlined.
    pub fn start(answers: UnboundedSender<Checked>) -> WindowsSpelling {
        let (requests, waiting) = channel();
        let _ = std::thread::Builder::new()
            .name("spelling".to_owned())
            .spawn(move || run(waiting, answers));
        WindowsSpelling { requests }
    }
}

impl Engine for WindowsSpelling {
    fn check(&self, text: String) {
        let _ = self.requests.send(Request::Check(text));
    }

    fn learn(&self, word: String) {
        let _ = self.requests.send(Request::Learn(word));
    }
}

/// The languages the user has set for Windows, then the regional format's.
unsafe fn user_languages() -> Vec<String> {
    unsafe {
        let (mut count, mut size) = (0u32, 0u32);
        let mut preferred = Vec::new();
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size).is_ok()
            && size > 0
        {
            let mut buffer = vec![0u16; size as usize];
            if GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut size,
            )
            .is_ok()
            {
                preferred = multi_string(&buffer);
            }
        }
        // 85 is LOCALE_NAME_MAX_LENGTH.
        let mut name = [0u16; 85];
        let length = GetUserDefaultLocaleName(&mut name);
        let locale = String::from_utf16_lossy(&name[..length.max(0) as usize]);
        languages(&preferred, &locale)
    }
}

unsafe fn checker() -> Option<ISpellChecker> {
    unsafe {
        let factory: ISpellCheckerFactory =
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        for language in user_languages() {
            let tag = HSTRING::from(language.as_str());
            if factory.IsSupported(&tag).is_ok_and(|yes| yes.as_bool())
                && let Ok(checker) = factory.CreateSpellChecker(&tag)
            {
                return Some(checker);
            }
        }
        None
    }
}

unsafe fn check(checker: &ISpellChecker, text: String) -> Checked {
    unsafe {
        let mut found = Vec::new();
        // The checker stops at a zero; a space is as long.
        let asked = HSTRING::from(text.replace('\0', " ").as_str());
        if let Ok(errors) = checker.Check(&asked) {
            loop {
                let mut error = None;
                // S_FALSE, which is not an error, ends the list.
                if errors.Next(&mut error).0 != 0 {
                    break;
                }
                let Some(error) = error else {
                    break;
                };
                // A word said twice is not a misspelled word.
                if error
                    .CorrectiveAction()
                    .is_ok_and(|action| action == CORRECTIVE_ACTION_DELETE)
                {
                    continue;
                }
                if let (Ok(start), Ok(length)) = (error.StartIndex(), error.Length()) {
                    found.push((start, length));
                }
            }
        }
        let ranges = byte_ranges(&text, &found);
        let mut guesses = HashMap::new();
        for word in words_to_guess(&text, &ranges) {
            guesses.insert(word.to_owned(), guesses_for(checker, word));
        }
        Checked {
            text,
            ranges,
            guesses,
        }
    }
}

unsafe fn guesses_for(checker: &ISpellChecker, word: &str) -> Vec<String> {
    unsafe {
        let mut guesses = Vec::new();
        let Ok(suggestions) = checker.Suggest(&HSTRING::from(word)) else {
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
                guesses.push(guess);
            }
        }
        guesses
    }
}

fn run(waiting: Receiver<Request>, answers: UnboundedSender<Checked>) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        let Some(checker) = checker() else {
            return;
        };
        while let Ok(mut request) = waiting.recv() {
            // Typing gets ahead of the checker: only the newest text is
            // worth checking, but every word to learn is learned.
            let mut newest = None;
            loop {
                match request {
                    Request::Check(text) => newest = Some(text),
                    Request::Learn(word) => {
                        // Kept in the user's own dictionary, for every app
                        // that uses the system's checker.
                        let _ = checker.Add(&HSTRING::from(word.as_str()));
                    }
                }
                match waiting.try_recv() {
                    Ok(next) => request = next,
                    Err(_) => break,
                }
            }
            if let Some(text) = newest
                && answers.send(check(&checker, text)).is_err()
            {
                return;
            }
        }
    }
}
