//! Whether a message given to a tab's chat showed up there, and the fallback that types it in.

use crate::hidden::{self, Kind};
use crate::pty::console_keys;
use crate::saved::TabId;

/// What Claude Code prints when a peer message arrives, with spaces removed.
const ARRIVED: &str = "Messagefrom@";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parse {
    Text,
    Escape,
    /// Inside `ESC [`, until a final byte.
    Csi,
    /// Inside `ESC ]` or another string, until BEL or `ESC \`.
    Str,
    StrEscape,
}

/// What opens the text an Antigravity chat gets, which `agy` prints as if the user had typed it. The mark is this message's alone, as earlier ones can be drawn again.
pub fn to_gemini(mark: &str, tab: TabId) -> String {
    format!("[Cerberus: message {mark} from tab \"{tab}\"")
}

/// Reads a tab's terminal output for the line an arriving message prints, across chunk boundaries.
pub struct Sighting {
    /// With its spaces removed.
    line: String,
    parse: Parse,
    tail: String,
}

impl Default for Sighting {
    fn default() -> Self {
        Self::of(ARRIVED)
    }
}

impl Sighting {
    fn of(line: &str) -> Self {
        Self {
            line: line.split_whitespace().collect(),
            parse: Parse::Text,
            tail: String::new(),
        }
    }

    /// Of the message with this mark in an Antigravity chat.
    pub fn to_gemini(mark: &str, tab: TabId) -> Self {
        Self::of(&to_gemini(mark, tab))
    }

    /// True once the arrival line shows; whitespace is dropped, since the terminal may move the cursor instead of printing a space.
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        for &byte in bytes {
            self.parse = match (self.parse, byte) {
                (Parse::Text, 0x1b) => Parse::Escape,
                (Parse::Text, b) => {
                    if b.is_ascii_graphic() {
                        self.tail.push(char::from(b));
                    }
                    Parse::Text
                }
                (Parse::Escape, b'[') => Parse::Csi,
                (Parse::Escape, b']' | b'P' | b'_' | b'^') => Parse::Str,
                (Parse::Escape, _) => Parse::Text,
                (Parse::Csi, 0x40..=0x7e) => Parse::Text,
                (Parse::Csi, _) => Parse::Csi,
                (Parse::Str, 0x07) => Parse::Text,
                (Parse::Str, 0x1b) => Parse::StrEscape,
                (Parse::Str, _) => Parse::Str,
                (Parse::StrEscape, b'\\') => Parse::Text,
                (Parse::StrEscape, _) => Parse::Str,
            };
            if self.tail.ends_with(&self.line) {
                return true;
            }
            if self.tail.len() > 4 * self.line.len() {
                self.tail.drain(..self.tail.len() - self.line.len());
            }
        }
        false
    }
}

/// `text` with one kind of line break, as the popup's box shows it, or the code points in it that the user couldn't see.
pub fn seen_whole(text: &str) -> Result<String, String> {
    let text = plain_breaks(text);
    hidden::codes(&text, Kind::Prose).map_or(Ok(text), Err)
}

fn plain_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The text as a bracketed paste with no Enter; control characters go, so it cannot end the paste and submit itself.
pub fn prefill(text: &str) -> String {
    let clean: String = plain_breaks(text)
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect();
    format!("\x1b[200~{clean}\x1b[201~")
}

/// The same paste for an `agy`. Windows hands it a character that no key has, such as an arrow or an emoji, as keys held with Alt, which it drops, so there each goes as one whole key.
pub fn prefill_agy(text: &str) -> String {
    let paste = prefill(text);
    if cfg!(windows) {
        console_keys::whole(&paste)
    } else {
        paste
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrival_line_is_seen_through_escapes_and_split_chunks() {
        let mut sighting = Sighting::default();

        assert!(!sighting.feed(b"\x1b[38;2;1;2;3m\xe2\x80\xba Message\x1b[1Cfr"));
        assert!(!sighting.feed(b"\x1b]0;title\x07om "));
        assert!(sighting.feed(b"@work-planner: hi"));
    }

    #[test]
    fn a_message_to_gemini_is_seen_by_its_own_tab_also_in_a_narrow_window() {
        let shown = b"\x1b[1m> \x1b[0m[Cerberus: message\r\n  4f2a from tab\r\n  \"4\" (Claude";
        assert!(Sighting::to_gemini("4f2a", 4).feed(shown));
        assert!(!Sighting::to_gemini("4f2a", 5).feed(shown));
        assert!(
            !Sighting::to_gemini("4f2b", 4).feed(shown),
            "an earlier one"
        );
    }

    #[test]
    fn other_output_is_not_an_arrival() {
        let mut sighting = Sighting::default();

        assert!(!sighting.feed(b"A message from the build: ok\r\n"));
        assert!(!sighting.feed("Message from you".as_bytes()));
    }

    #[test]
    fn prefill_never_presses_enter() {
        let typed = prefill("one\r\ntwo\rthree\x1b[201~\r\x03four\u{9b}");

        assert_eq!(typed, "\x1b[200~one\ntwo\nthree[201~\nfour\x1b[201~");
        assert!(!typed.contains('\r'));
        assert!(!prefill_agy("one\rtwo\u{b7}\r").contains('\r'));
    }
}
