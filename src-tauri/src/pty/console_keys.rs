//! The Windows console's own form of a key press, `ESC [ Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`, for what it would turn into something else.

/// Esc, pressed and let go.
const ESC: &[u8] = b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";

/// Everything but ASCII as whole keys; without that, a character that no key has goes as keys held with Alt, which some programs drop.
pub fn whole(text: &str) -> String {
    let mut keys = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            keys.push(c);
            continue;
        }
        for unit in c.encode_utf16(&mut [0; 2]) {
            keys.push_str(&format!("\x1b[0;0;{unit};1;0;1_"));
        }
    }
    keys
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
    fn only_an_esc_alone_is_written_as_a_whole_key_after_them() {
        assert_eq!(after(b"\x1b"), ESC);
        for other in [&b"\x1b[A"[..], b"\x1bb", b"x", b""] {
            assert_eq!(after(other), other);
        }
    }
}
