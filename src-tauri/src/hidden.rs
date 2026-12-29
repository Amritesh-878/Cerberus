//! Characters a reader can't see, so what a chat gives the user to read or approve holds none of them.

const ZWNJ: char = '\u{200C}';
const ZWJ: char = '\u{200D}';
/// Asks for the coloured form of the character before it.
const EMOJI_FORM: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';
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
    Shown(char),
    EmojiForm,
    Joiner,
}

/// Each character of `text`, and whether a reader can't see it.
fn marked(text: &str, kind: Kind) -> impl Iterator<Item = (char, bool)> {
    let prose = kind == Kind::Prose;
    let mut before = Before::Blank;
    let mut chars = text.chars().peekable();
    std::iter::from_fn(move || {
        let c = chars.next()?;
        // One mark, and only where it changes how a character is drawn: any other could spell out something unseen.
        let (hides, now) = match c {
            ZWNJ if prose => (
                !matches!(before, Before::Shown(c) if joins(c)),
                Before::Joiner,
            ),
            ZWJ if prose => {
                let joining = match before {
                    Before::Shown(c) => joins(c) || is_emoji(c),
                    Before::EmojiForm => true,
                    Before::Blank | Before::Joiner => false,
                };
                (!joining, Before::Joiner)
            }
            EMOJI_FORM if prose => {
                let has_form = match before {
                    Before::Shown('0'..='9' | '#' | '*') => chars.peek() == Some(&KEYCAP),
                    Before::Shown(c) => is_emoji(c),
                    Before::Blank | Before::EmojiForm | Before::Joiner => false,
                };
                (!has_form, Before::EmojiForm)
            }
            '\n' | '\t' if prose => (false, Before::Blank),
            _ if shows_nothing(c) => (true, before),
            _ if c.is_whitespace() || c == '\u{2800}' => (!prose && c != ' ', Before::Blank),
            _ => (false, Before::Shown(c)),
        };
        if !hides {
            before = now;
        }
        Some((c, hides))
    })
}

/// A letter, or a sign on one, of a script whose letters change shape or part by a joiner.
fn joins(c: char) -> bool {
    let mark_or_digit = c.is_numeric()
        || matches!(
            c,
            // Commas, stops and other signs that stand by themselves.
            '\u{600}'..='\u{60F}'
                | '\u{61B}'..='\u{61F}'
                | '\u{66A}'..='\u{66D}'
                | '\u{6D4}'
                | '\u{700}'..='\u{70D}'
                | '\u{964}'
                | '\u{965}'
                | '\u{970}'
                | '\u{DF4}'
                | '\u{17D4}'..='\u{17DB}'
                | '\u{1800}'..='\u{180A}'
        );
    let script = matches!(
        c,
        // Arabic, Syriac, N'Ko, Mandaic and their extensions.
        '\u{600}'..='\u{77F}'
            | '\u{7C0}'..='\u{7FF}'
            | '\u{840}'..='\u{8FF}'
            // The Indic scripts and Sinhala.
            | '\u{900}'..='\u{DFF}'
            // Tibetan, Myanmar, Khmer and Mongolian.
            | '\u{F40}'..='\u{FBC}'
            | '\u{1000}'..='\u{109F}'
            | '\u{1780}'..='\u{17FF}'
            | '\u{1800}'..='\u{18AF}'
            // Balinese, Sundanese and Batak, then Javanese and other Brahmic ones.
            | '\u{1B00}'..='\u{1BFF}'
            | '\u{A800}'..='\u{A82F}'
            | '\u{A840}'..='\u{A8FF}'
            | '\u{A980}'..='\u{A9DF}'
            // Arabic's older presentation forms.
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFC}'
            | '\u{11000}'..='\u{11DFF}'
    );
    script && !mark_or_digit
}

/// A picture, or a sign with a picture's form; the digits, `#` and `*` are left to their keycaps.
fn is_emoji(c: char) -> bool {
    matches!(
        c,
        '\u{A9}' | '\u{AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
            | '\u{2194}'..='\u{2199}' | '\u{21A9}' | '\u{21AA}' | '\u{231A}' | '\u{231B}'
            | '\u{2328}' | '\u{23CF}' | '\u{23E9}'..='\u{23F3}' | '\u{23F8}'..='\u{23FA}'
            | '\u{24C2}' | '\u{25AA}' | '\u{25AB}' | '\u{25B6}' | '\u{25C0}'
            | '\u{25FB}'..='\u{25FE}' | '\u{2600}'..='\u{2604}' | '\u{260E}' | '\u{2611}'
            | '\u{2614}' | '\u{2615}' | '\u{2618}' | '\u{261D}' | '\u{2620}' | '\u{2622}'
            | '\u{2623}' | '\u{2626}' | '\u{262A}' | '\u{262E}' | '\u{262F}'
            | '\u{2638}'..='\u{263A}' | '\u{2640}' | '\u{2642}' | '\u{2648}'..='\u{2653}'
            | '\u{265F}' | '\u{2660}' | '\u{2663}' | '\u{2665}' | '\u{2666}' | '\u{2668}'
            | '\u{267B}' | '\u{267E}' | '\u{267F}' | '\u{2692}'..='\u{2697}' | '\u{2699}'
            | '\u{269B}' | '\u{269C}' | '\u{26A0}' | '\u{26A1}' | '\u{26A7}' | '\u{26AA}'
            | '\u{26AB}' | '\u{26B0}' | '\u{26B1}' | '\u{26BD}' | '\u{26BE}' | '\u{26C4}'
            | '\u{26C5}' | '\u{26C8}' | '\u{26CE}' | '\u{26CF}' | '\u{26D1}' | '\u{26D3}'
            | '\u{26D4}' | '\u{26E9}' | '\u{26EA}' | '\u{26F0}'..='\u{26F5}'
            | '\u{26F7}'..='\u{26FA}' | '\u{26FD}' | '\u{2702}' | '\u{2705}'
            | '\u{2708}'..='\u{270D}' | '\u{270F}' | '\u{2712}' | '\u{2714}' | '\u{2716}'
            | '\u{271D}' | '\u{2721}' | '\u{2728}' | '\u{2733}' | '\u{2734}' | '\u{2744}'
            | '\u{2747}' | '\u{274C}' | '\u{274E}' | '\u{2753}'..='\u{2755}' | '\u{2757}'
            | '\u{2763}' | '\u{2764}' | '\u{2795}'..='\u{2797}' | '\u{27A1}' | '\u{27B0}'
            | '\u{27BF}' | '\u{2934}' | '\u{2935}' | '\u{2B05}'..='\u{2B07}' | '\u{2B1B}'
            | '\u{2B1C}' | '\u{2B50}' | '\u{2B55}' | '\u{3030}' | '\u{303D}' | '\u{3297}'
            | '\u{3299}'
            // The blocks of pictures, whole, since each new Unicode adds to them.
            | '\u{1F000}'..='\u{1F0FF}' | '\u{1F170}'..='\u{1F19A}' | '\u{1F1E6}'..='\u{1F265}'
            | '\u{1F300}'..='\u{1F6FF}' | '\u{1F7E0}'..='\u{1F7FF}' | '\u{1F900}'..='\u{1FAFF}'
    )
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

/// `text` with its lines and spaces as they are, and everything hidden taken out.
pub fn prose(text: &str) -> String {
    let lines = text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    marked(&lines, Kind::Prose)
        .filter_map(|(c, hides)| (!hides).then_some(c))
        .collect()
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
            ("\u{2764}\u{FE0F}\u{FE0F}", "U+FE0F"),
            (" \u{FE0F}", "U+FE0F"),
            ("\u{645}\u{200C}\u{200D}\u{200C}", "U+200D, U+200C"),
        ] {
            assert_eq!(codes(text, Kind::Prose).as_deref(), Some(code));
            assert!(codes(text, Kind::Line).is_some());
        }
    }

    #[test]
    fn a_mark_passes_only_where_it_joins_something() {
        for text in [
            "a\u{200C}b\u{200D}",
            "a\u{FE0F}b\u{FE0F}",
            "gr\u{fc}\u{200C}n",
            "\u{3b1}\u{200D}\u{3b2}",
            "\u{434}\u{200C}\u{430}",
            "\u{65e5}\u{200D}\u{672c}",
            "1\u{FE0F} 2",
            "1\u{200D}2",
            "#\u{FE0F}",
            "\u{1F600}\u{200C}\u{1F600}",
            "\u{645}\u{FE0F}",
            "\u{60C}\u{200C}",
            "\u{669}\u{200D}",
        ] {
            assert!(codes(text, Kind::Prose).is_some(), "{text:?}");
        }
        for text in [
            // Hindi, Sinhala, Khmer, Mongolian and Syriac, each with a joiner.
            "\u{915}\u{94D}\u{200D}\u{937}",
            "\u{DC1}\u{DCA}\u{200D}\u{DBB}\u{DD3}",
            "\u{1780}\u{200C}\u{1781}",
            "\u{182D}\u{200D}",
            "\u{710}\u{200C}\u{712}",
            // A family, a pirate flag, the copyright sign in colour and a star key.
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\u{1F3F4}\u{200D}\u{2620}\u{FE0F}",
            "\u{A9}\u{FE0F}",
            "*\u{FE0F}\u{20E3}",
        ] {
            assert_eq!(codes(text, Kind::Prose), None, "{text:?}");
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
    fn prose_loses_only_what_is_hidden() {
        assert_eq!(
            prose("- a\r\n\t- b\u{200B}\u{E0041}  \n\n\u{2764}\u{FE0F}\u{1b}[8m "),
            "- a\n\t- b  \n\n\u{2764}\u{FE0F}[8m "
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
