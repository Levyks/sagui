//! What `WebKit` pages are given, on Linux and macOS: `window.ipc`, and the word
//! that Tab went past an end of the page.
//!
//! A frame inside a page can post to the same handler as the page. So everything
//! the handler hears begins with a token only the script in the page's top frame
//! knows, and the rest is dropped.

use super::page::Handlers;
use sagui_core::tree::NativeEvents;
use std::hash::BuildHasher;

/// The handler the script posts to, `window.webkit.messageHandlers.sagui`.
#[cfg_attr(not(any(x11, target_os = "macos")), allow(dead_code))]
pub(crate) const HANDLER: &str = "sagui";

const BRIDGE: &str = r#"(() => {
  const raw = window.webkit.messageHandlers.sagui;
  const post = raw.postMessage.bind(raw), say = t => post('TOKEN' + t);
  if (LISTENS) Object.defineProperty(window, 'ipc', { value: Object.freeze({
    postMessage: s => { if (typeof s === 'string') say('m' + s); } }) });
  if (CLICKS) addEventListener('mousedown', () => say('focus'), true);
  const list = () => [...document.querySelectorAll(
    'a[href],button,input,select,textarea,iframe,[tabindex],[contenteditable=true]')]
    .filter(e => !e.disabled && e.tabIndex >= 0 && e.getClientRects().length);
  addEventListener('keydown', e => {
    // Shift+Tab has no `key` in `WebKitGTK`.
    if (e.keyCode !== 9) return;
    const all = list(), end = e.shiftKey ? all[0] : all[all.length - 1];
    if (all.length && document.activeElement !== end) return;
    e.preventDefault();
    say(e.shiftKey ? 'back' : 'next');
  }, true);
  Object.defineProperty(window, 'saguiFocus', {value: last => {
    const all = list();
    (last ? all[all.length - 1] : all[0])?.focus();
  }});
})()"#;

/// The script of one view, to run in the top frame only.
pub(crate) struct Bridge {
    token: String,
}

impl Bridge {
    pub fn new() -> Self {
        // Seeded by the system, which is as hard to guess as is needed here.
        let random = std::collections::hash_map::RandomState::new();
        let token = format!(
            "{:016x}{:016x}:",
            random.hash_one(1u8),
            random.hash_one(2u8)
        );
        Self { token }
    }

    /// `listens` gives the page `window.ipc`. `clicks` has it say when it is
    /// pressed, where the engine does not.
    pub fn script(&self, listens: bool, clicks: bool) -> String {
        let flag = |on| if on { "true" } else { "false" };
        BRIDGE
            .replace("TOKEN", &self.token)
            .replace("LISTENS", flag(listens))
            .replace("CLICKS", flag(clicks))
    }

    /// Acts on what the handler heard, from the page at `url`.
    #[cfg_attr(not(any(x11, target_os = "macos")), allow(dead_code))]
    pub fn heard(&self, said: &str, url: String, handlers: &Handlers, events: &NativeEvents) {
        match self.read(said) {
            Some(Said::Focus) => events.focused(),
            Some(Said::Leave { back }) => events.leave(back),
            Some(Said::Message(text)) => {
                handlers.deliver(text.to_owned(), url);
            }
            None => {}
        }
    }

    /// `None` for what did not come from the script: a frame inside the page,
    /// going round `window.ipc`.
    fn read<'a>(&self, said: &'a str) -> Option<Said<'a>> {
        match said.strip_prefix(self.token.as_str())? {
            "focus" => Some(Said::Focus),
            "next" => Some(Said::Leave { back: false }),
            "back" => Some(Said::Leave { back: true }),
            said => said.strip_prefix('m').map(Said::Message),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Said<'a> {
    Focus,
    Leave { back: bool },
    Message(&'a str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_carries_the_token_is_heard() {
        let (bridge, other) = (Bridge::new(), Bridge::new());
        let said = |text: &str| format!("{}{text}", bridge.token);
        assert_eq!(bridge.read(&said("mnext")), Some(Said::Message("next")));
        assert_eq!(
            bridge.read(&said("next")),
            Some(Said::Leave { back: false })
        );
        assert_eq!(bridge.read(&said("focus")), Some(Said::Focus));
        for stranger in ["mhello", "next", "", &format!("{}mhello", other.token)] {
            assert_eq!(bridge.read(stranger), None, "{stranger}");
        }
        let script = bridge.script(true, false);
        assert!(script.contains(&bridge.token));
        assert!(!script.contains("LISTENS") && !script.contains("CLICKS"));
    }
}
