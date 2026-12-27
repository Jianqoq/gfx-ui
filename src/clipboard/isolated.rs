//! Process-local text clipboard for standalone native automation fixtures.
use std::sync::Mutex;

enum State {
    System,
    Isolated(Option<String>),
}

static CLIPBOARD: Mutex<State> = Mutex::new(State::System);

/// Keeps the text clipboard isolated to a standalone native test process.
pub struct TextClipboardIsolation {
    _private: (),
}

impl Drop for TextClipboardIsolation {
    fn drop(&mut self) {
        *CLIPBOARD.lock().unwrap() = State::System;
    }
}

impl TextClipboardIsolation {
    /// Use an initially empty clipboard for the lifetime of this guard.
    /// Both the UI thread and its automation worker share the process-local clipboard.
    pub fn install() -> anyhow::Result<Self> {
        let mut state = CLIPBOARD.lock().unwrap();
        anyhow::ensure!(
            matches!(*state, State::System),
            "isolated clipboard is already active"
        );
        *state = State::Isolated(None);
        Ok(Self { _private: () })
    }
}

pub(super) fn write(text: String) -> Option<String> {
    match &mut *CLIPBOARD.lock().unwrap() {
        State::System => Some(text),
        State::Isolated(value) => {
            *value = Some(text);
            None
        }
    }
}

pub(super) fn read() -> Option<anyhow::Result<String>> {
    match &*CLIPBOARD.lock().unwrap() {
        State::System => None,
        State::Isolated(value) => Some(
            value
                .clone()
                .ok_or_else(|| anyhow::anyhow!("isolated clipboard is empty")),
        ),
    }
}

#[cfg(test)]
#[test]
fn isolated_clipboard_is_shared_with_the_window_and_retires_after_the_guard() {
    let isolation = TextClipboardIsolation::install().unwrap();
    assert!(super::get_text().is_err());
    assert!(TextClipboardIsolation::install().is_err());
    std::thread::spawn(|| super::set_text("fixture code"))
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(super::get_text().unwrap(), "fixture code");
    drop(isolation);
    let _next = TextClipboardIsolation::install().unwrap();
    assert!(super::get_text().is_err());
}
