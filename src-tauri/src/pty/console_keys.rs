//! The Windows console's own form of a key press, `ESC [ Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`, for what it would turn into something else.

use std::borrow::Cow;
use std::fmt::Write;

/// Esc, pressed and let go.
const ESC: &[u8] = b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";

/// What Option types on a Mac, which `agy` reads as its Alt shortcuts, here too, unless it comes in a paste.
const OPTION_KEYS: [char; 12] = ['®', '¯', 'µ', 'ß', 'ƒ', '∂', '∆', '√', '∫', '≈', '≤', '≥'];

/// The longest paste that is changed for an `agy`: whole keys are up to eight times as long, and a longer paste then more often never shows, which is worse than lost symbols.
const MOST_FOR_AGY: usize = 20 * 1024;

/// Everything but ASCII as whole keys; without that, a character that no key has goes as keys held with Alt, which some programs drop.
pub fn whole(text: &str) -> String {
    let mut keys = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            keys.push(c);
            continue;
        }
        for unit in c.encode_utf16(&mut [0; 2]) {
            // Writing to a string never fails.
            let _ = write!(keys, "\x1b[0;0;{unit};1;0;1_");
        }
    }
    keys
}

/// What to write for `data` typed or pasted into an `agy`, one of the programs that drop such characters.
pub fn for_agy(data: &[u8]) -> Cow<'_, [u8]> {
    if data.len() > MOST_FOR_AGY {
        return Cow::Borrowed(data);
    }
    let is_text = |text: &&str| text.starts_with("\x1b[200~") || !text.contains(OPTION_KEYS);
    match str::from_utf8(data).ok().filter(is_text) {
        Some(text) if !text.is_ascii() => Cow::Owned(whole(text).into_bytes()),
        _ => Cow::Borrowed(data),
    }
}

/// Whether the console reads this as keys in that form. From the first one on it takes an Esc alone for the start of another, and holds it back.
pub fn is_in(data: &[u8]) -> bool {
    data.windows(6).any(|part| part == b"\x1b[0;0;")
}

/// What to write for `data` once such keys were written.
pub fn after(data: &[u8]) -> &[u8] {
    if data == b"\x1b" { ESC } else { data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_become_whole_keys_and_plain_text_stays() {
        assert_eq!(whole("a b\n\x1b[201~"), "a b\n\x1b[201~");
        let keys = whole("x\u{b7}\u{1f600}");
        assert_eq!(
            keys,
            "x\x1b[0;0;183;1;0;1_\x1b[0;0;55357;1;0;1_\x1b[0;0;56832;1;0;1_"
        );
        assert!(is_in(keys.as_bytes()) && !is_in(b"\x1b[200~x\x1b[201~"));
    }

    #[test]
    fn an_agy_is_given_symbols_as_whole_keys_and_the_rest_as_it_is() {
        for plain in [&b"\x1b[200~a b\r\x1b[201~"[..], b"\x1b", b"\x1b[A", b"\xff"] {
            assert!(matches!(for_agy(plain), Cow::Borrowed(same) if same == plain));
        }
        let keys = for_agy("\x1b[200~x\u{65e5}\x1b[201~".as_bytes());
        assert_eq!(*keys, *b"\x1b[200~x\x1b[0;0;26085;1;0;1_\x1b[201~");
        assert_eq!(for_agy(&keys), keys, "keys that are whole already stay");
    }

    #[test]
    fn a_paste_too_long_for_whole_keys_goes_to_an_agy_as_it_is() {
        let paste = |symbols| format!("\x1b[200~{}\x1b[201~", "\u{20ac}".repeat(symbols));
        let most = paste((MOST_FOR_AGY - 12) / 3);
        assert!(is_in(&for_agy(most.as_bytes())));
        let longer = paste(MOST_FOR_AGY / 3);
        assert!(matches!(for_agy(longer.as_bytes()), Cow::Borrowed(_)));
    }

    #[test]
    fn typed_into_an_agy_a_symbol_is_whole_unless_that_would_press_a_shortcut() {
        assert_eq!(*for_agy("\u{20ac}".as_bytes()), *b"\x1b[0;0;8364;1;0;1_");
        let typed = "\u{2264}".as_bytes();
        assert_eq!(*for_agy(typed), *typed);
        let pasted = for_agy("\x1b[200~\u{2264}\x1b[201~".as_bytes());
        assert_eq!(*pasted, *b"\x1b[200~\x1b[0;0;8804;1;0;1_\x1b[201~");
    }

    #[test]
    fn only_an_esc_alone_is_written_as_a_whole_key_after_them() {
        assert_eq!(after(b"\x1b"), ESC);
        for other in [&b"\x1b[A"[..], b"\x1bb", b"x", b""] {
            assert_eq!(after(other), other);
        }
    }
}
