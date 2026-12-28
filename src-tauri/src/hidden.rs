//! Characters a reader can't see, so what a chat gives the user to read or approve holds none of them.

const ZWNJ: char = '\u{200C}';
const ZWJ: char = '\u{200D}';
/// Asks for the coloured form of the character before it.
const EMOJI_FORM: char = '\u{FE0F}';
/// Enough to find them by; a whole hidden sentence would only fill the answer.
const MOST_NAMED: usize = 5;

/// What a text may hold besides characters that show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One line of a command or a name, where even an unusual space could mislead.
    Line,
    /// Words: lines, tabs, any space, and the marks that emoji and some scripts join with.
    Prose,
}

/// What a joining mark would stand after.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Blank,
    Shown,
    EmojiForm,
    Joiner,
}

/// Each character of `text`, and whether a reader can't see it.
fn marked(text: &str, kind: Kind) -> impl Iterator<Item = (char, bool)> {
    let mut before = Before::Blank;
    text.chars().map(move |c| {
        let prose = kind == Kind::Prose;
        // One mark after a character that shows: a run of them could spell out something unseen.
        let (hides, now) = match c {
            ZWNJ | ZWJ if prose => (
                !matches!(before, Before::Shown | Before::EmojiForm),
                Before::Joiner,
            ),
            EMOJI_FORM if prose => (before != Before::Shown, Before::EmojiForm),
            '\n' | '\t' if prose => (false, Before::Blank),
            _ if shows_nothing(c) => (true, before),
            _ if c.is_whitespace() || c == '\u{2800}' => (!prose && c != ' ', Before::Blank),
            _ => (false, Before::Shown),
        };
        if !hides {
            before = now;
        }
        (c, hides)
    })
}

/// The code points in `text` that a reader can't see, such as "U+200B, U+202E"; `None` when all of it shows.
pub fn codes(text: &str, kind: Kind) -> Option<String> {
    let mut found: Vec<char> = Vec::new();
    for (c, _) in marked(text, kind).filter(|&(_, hides)| hides) {
        if found.contains(&c) {
            continue;
        }
        if found.len() == MOST_NAMED {
            return Some(format!("{} and others", listed(&found)));
        }
        found.push(c);
    }
    (!found.is_empty()).then(|| listed(&found))
}

fn listed(found: &[char]) -> String {
    let codes: Vec<String> = found
        .iter()
        .map(|&c| format!("U+{:04X}", u32::from(c)))
        .collect();
    codes.join(", ")
}

/// `text` as one line of words, with everything hidden taken out.
pub fn one_line(text: &str) -> String {
    // A break or a control character parts two words, so it becomes a space rather than nothing.
    let spaced = text.replace(|c: char| c.is_control() || c.is_whitespace(), " ");
    let shown: String = marked(&spaced, Kind::Prose)
        .filter_map(|(c, hides)| (!hides).then_some(c))
        .collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Control characters, and what Unicode says to draw as nothing or uses to turn text around.
fn shows_nothing(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prose_keeps_lines_emoji_and_the_joiners_scripts_need() {
        for text in [
            "one\n\ttwo \u{a0}three",
            "gr\u{fc}n \u{2192} \u{65e5}\u{672c}\u{3000}\u{8a9e}",
            // A technician, a heart on fire, a keycap.
            "\u{1F469}\u{1F3FD}\u{200D}\u{1F4BB} \u{2764}\u{FE0F}\u{200D}\u{1F525} 1\u{FE0F}\u{20E3}",
            // Persian "I want".
            "\u{645}\u{6cc}\u{200C}\u{62e}\u{648}\u{627}\u{647}\u{645}",
        ] {
            assert_eq!(codes(text, Kind::Prose), None, "{text}");
        }
    }

    #[test]
    fn what_a_reader_cant_see_is_named_by_its_code() {
        for (text, code) in [
            ("a\u{E0041}", "U+E0041"),
            ("a\u{E0100}", "U+E0100"),
            ("a\u{FE0E}", "U+FE0E"),
            ("a\u{200B}", "U+200B"),
            ("a\u{2060}", "U+2060"),
            ("a\u{200E}", "U+200E"),
            ("a\u{202E}", "U+202E"),
            ("a\u{2066}", "U+2066"),
            ("a\u{2028}b", "U+2028"),
            ("\u{FEFF}a", "U+FEFF"),
            ("a\u{1b}[8m", "U+001B"),
            ("a\rb", "U+000D"),
            ("a\u{FE0F}\u{FE0F}", "U+FE0F"),
            (" \u{FE0F}", "U+FE0F"),
            ("a\u{200C}\u{200D}\u{200C}", "U+200D, U+200C"),
        ] {
            assert_eq!(codes(text, Kind::Prose).as_deref(), Some(code));
            assert!(codes(text, Kind::Line).is_some());
        }
    }

    #[test]
    fn a_line_takes_plain_spaces_only() {
        assert_eq!(codes("echo 'gr\u{fc}n'", Kind::Line), None);
        for text in [
            "a\nb",
            "a\tb",
            "a\u{a0}b",
            "a\u{2800}b",
            "a\u{200D}b",
            "a\u{FE0F}",
        ] {
            assert!(codes(text, Kind::Line).is_some(), "{text:?}");
        }
    }

    #[test]
    fn a_long_hidden_text_is_named_in_part() {
        let tags: String = ('\u{E0061}'..='\u{E007A}').collect();

        assert_eq!(
            codes(&tags, Kind::Prose).as_deref(),
            Some("U+E0061, U+E0062, U+E0063, U+E0064, U+E0065 and others")
        );
    }

    #[test]
    fn one_line_keeps_the_words_and_the_emoji() {
        assert_eq!(
            one_line("  a\r\nb\u{2028}c\u{200B}\u{E0041}d \u{2764}\u{FE0F} "),
            "a b cd \u{2764}\u{FE0F}"
        );
    }
}
