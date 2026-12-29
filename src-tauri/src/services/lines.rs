//! A service's raw terminal output as plain lines, for a chat to read.

use std::iter::Peekable;
use std::str::Chars;

use crate::services::run::COLS;

/// Past this a line is cut once it is shown, and a cursor that jumps there makes no room.
const MOST_COLUMNS: usize = 4096;
const TAB: usize = 8;
/// The first column of the console's last two; a wide character that doesn't fit in the last one leaves it empty.
pub(super) const EDGE: usize = COLS as usize - 1;
/// So many places in lines are made for one reading. A console of 120 columns can't need more for all the output that is kept, even one that draws a single character at the end of each row.
const MOST_PLACES: usize = 32 * 1024 * 1024;

/// What a service printed, as far as it could be read.
pub struct Plain {
    /// As a person would have seen them, whole and oldest first, without empty ones at the end.
    pub lines: Vec<String>,
    /// False when the rest was left out.
    pub whole: bool,
    /// Whether the last line may go on in what is still to come.
    pub open: bool,
}

/// So many marks can stand on a character at the console's edge.
const MOST_MARKS: usize = 3;

/// Whether `c` can be drawn on the character before it, in any script.
fn is_mark(c: char) -> bool {
    // The standard library names these only by escaping them, as it does spaces of other widths and private symbols.
    let private = matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..);
    !c.is_ascii() && !c.is_whitespace() && !private && c.escape_debug().len() > 1
}

/// A line that has just ended, in case the console only wrapped it.
struct Ended {
    line: Vec<char>,
    /// The column the console went back to, near its edge.
    back_to: Option<usize>,
}

impl Ended {
    /// Whether it reaches the console's edge, so that the console may have wrapped it. A wide character takes two columns,
    /// and anything but plain letters counts as one, so rather too many lines do than too few: a wrap that isn't joined can
    /// show a secret in two halves, and one line more that is joined loses nothing.
    fn fills(&self) -> bool {
        // So many characters are enough to tell, and a line that was joined many times is not counted anew each time.
        let start = self.line.iter().take(EDGE);
        start
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<usize>()
            >= EDGE
    }

    /// Where the line goes on when `c` comes after a jump back to its edge. Once its rows scroll, a Windows console
    /// wraps a line so: a line break, that jump, and the character at the edge once more, with any accent on it.
    fn edge(&self, c: char) -> Option<usize> {
        let end = self.line.len();
        let at = self.line.iter().rposition(|&last| last == c)?;
        let accents = &self.line[at + 1..];
        (end - at <= 1 + MOST_MARKS && accents.iter().all(|&a| is_mark(a))).then_some(at)
    }
}

#[derive(Default)]
struct Screen {
    done: Vec<String>,
    line: Vec<char>,
    column: usize,
    places: usize,
    ended: Option<Ended>,
    /// The marks of a joined line's last character, the first one last, which the console draws once more after it.
    again: Vec<char>,
    #[cfg(test)]
    copied: usize,
}

impl Screen {
    fn put(&mut self, c: char) {
        if let Some(column) = self.ended.as_ref().and_then(|ended| ended.back_to) {
            match self.ended.take_if(|ended| ended.edge(c).is_some()) {
                // The character is there already. What comes next goes behind its marks, never over them.
                Some(ended) => {
                    let end = ended.line.iter().rev().take(1 + MOST_MARKS);
                    let marks = end.take_while(|&&c| is_mark(c));
                    self.again = marks.copied().collect();
                    self.column = ended.line.len();
                    self.line = ended.line;
                    return;
                }
                None => self.go(column),
            }
        }
        self.finish();
        if self.again.pop_if(|mark| *mark == c).is_some() {
            return;
        }
        self.again.clear();
        if self.line.len() <= self.column {
            self.places += self.column + 1 - self.line.len();
            self.line.resize(self.column + 1, ' ');
        }
        self.line[self.column] = c;
        self.column += 1;
    }

    /// A jump past the text is held short, so a few bytes can't ask for a line of any length.
    fn go(&mut self, column: usize) {
        self.column = column.min(self.line.len().max(MOST_COLUMNS) + TAB);
    }

    fn end_line(&mut self) {
        self.again.clear();
        self.finish();
        self.ended = Some(Ended {
            line: std::mem::take(&mut self.line),
            back_to: None,
        });
        self.column = 0;
    }

    /// Makes the text of the line that ended, once the console can't go on in it, so a line it wraps a thousand times is copied once.
    fn finish(&mut self) {
        let Some(ended) = self.ended.take() else {
            return;
        };
        #[cfg(test)]
        {
            self.copied += ended.line.len();
        }
        let text: String = ended.line.iter().collect();
        let text = text.trim_end();
        // One empty line says as much as many.
        if !text.is_empty() || self.done.last().is_some_and(|last| !last.is_empty()) {
            self.done.push(text.to_owned());
        }
    }

    /// Whether the last line may go on: it has no end yet, or it fills the console, which may have wrapped it.
    fn is_open(&self) -> bool {
        !self.line.is_empty()
            || self
                .ended
                .as_ref()
                .is_some_and(|e| e.back_to.is_some() || e.fills())
    }

    /// The moves a console draws its lines with; colours and modes change no text.
    fn control(&mut self, params: &str, last: char) {
        // Marks are drawn again at once or not at all, with at most a colour between.
        if last != 'm' {
            self.again.clear();
        }
        let mut numbers = params.split(';').map(|n| n.parse::<usize>().ok());
        let first = numbers.next().flatten();
        let steps = first.unwrap_or(1).max(1);
        match last {
            'C' => self.go(self.column.saturating_add(steps)),
            'D' => self.column = self.column.saturating_sub(steps),
            'G' => self.go(steps - 1),
            'A' | 'B' | 'E' | 'F' | 'H' | 'd' | 'f' => {
                let column = match last {
                    'H' | 'f' => numbers.next().flatten().unwrap_or(1).max(1) - 1,
                    _ => 0,
                };
                // Which it is, a wrapped line or a place on its own, shows with the next character.
                if column >= EDGE - 1
                    && self.line.is_empty()
                    && let Some(ended) = self.ended.as_mut().filter(|ended| ended.fills())
                {
                    ended.back_to = Some(column);
                    return;
                }
                self.end_line();
                // Only a line break can be the console's own.
                self.finish();
                self.go(column);
            }
            'K' => match first.unwrap_or(0) {
                0 => self.line.truncate(self.column),
                2 => self.line.clear(),
                _ => {}
            },
            _ => {}
        }
    }

    fn escape(&mut self, chars: &mut Peekable<Chars>) {
        match chars.next() {
            Some('[') => {
                let mut params = String::new();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        self.control(&params, c);
                        return;
                    }
                    params.push(c);
                }
            }
            // A title or a link's target: up to BEL or ESC \.
            Some(']' | 'P' | '_' | '^' | 'X') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                        return;
                    }
                }
            }
            // A character set, which names it in one more character.
            Some('(' | ')') => {
                chars.next();
            }
            _ => {}
        }
    }
}

/// What is shown of a line. Only for one with its secrets hidden, since a cut could leave half of one.
pub fn cut(line: &str) -> String {
    line.chars().take(MOST_COLUMNS).collect()
}

/// Draws `bytes` up to a bound of work, and whether that was all of them.
fn draw(bytes: &[u8]) -> (Screen, bool) {
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars().peekable();
    let mut screen = Screen::default();
    while let Some(c) = chars.next() {
        if screen.places > MOST_PLACES {
            // The line it stopped in may have been drawn over next, so it is no line anyone saw.
            screen.line.clear();
            return (screen, false);
        }
        match c {
            '\n' => screen.end_line(),
            '\r' => {
                screen.again.clear();
                screen.column = 0;
            }
            '\x08' => {
                screen.again.clear();
                screen.column = screen.column.saturating_sub(1);
            }
            '\t' => screen.go((screen.column / TAB + 1) * TAB),
            '\x1b' => screen.escape(&mut chars),
            c if c.is_control() => {}
            c => screen.put(c),
        }
    }
    (screen, true)
}

/// The lines of `bytes`, as far as a bound of work allows.
pub fn plain(bytes: &[u8]) -> Plain {
    let (mut screen, whole) = draw(bytes);
    let open = whole && screen.is_open();
    screen.end_line();
    screen.finish();
    while screen.done.last().is_some_and(String::is_empty) {
        screen.done.pop();
    }
    Plain {
        lines: screen.done,
        whole,
        open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(bytes: &[u8]) -> Vec<String> {
        let read = super::plain(bytes);
        assert!(read.whole);
        read.lines
    }

    /// What ConPTY sent for a console of 120 columns and 40 rows, once it had scrolled.
    fn wrapped(name: &str) -> Vec<String> {
        let (z, y, b) = (|n| "z".repeat(n), |n| "y".repeat(n), |n| "B".repeat(n));
        plain(
            match name {
                "two edges" => format!(
                    "{}\r\n\x1b[39;120H{} key abcd1\r\n\x1b[39;120H1234 end\r\nnext\r\n",
                    z(120),
                    z(111)
                ),
                "wide past the edge" => {
                    format!("{} \r\n\x1b[39;120H \u{65e5}\u{672c} end\r\nnext\r\n", z(119))
                }
                "wide at the edge" => format!(
                    "{}\u{65e5}\r\n\x1b[39;119H\u{65e5}\u{672c} end\r\nnext\r\n",
                    z(118)
                ),
                "colour" => format!(
                    "{}\x1b[31mabcd\x1b[m\r\n\x1b[31m\x1b[39;120Hd1234\x1b[mefgh end\x1b[K\r\nnext\r\n",
                    z(116)
                ),
                "an accent" => format!(
                    "{}e\u{301}\r\n\x1b[39;120He\u{301}f end\r\nnext\r\n",
                    z(119)
                ),
                "a space" => format!("{} \r\n\x1b[39;120H second\r\nnext\r\n", y(119)),
                "own lines" => format!("{0}\x1b[40;1H\n{0}\x1b[40;1H\nnext\r\n", b(120)),
                "own lines before it scrolls" => format!("{0}\r\n{0}\r\nnext\r\n", b(120)),
                // PowerShell ends such a line with the jump and nothing new.
                "own line of PowerShell" => {
                    format!("{}\r\n\x1b[39;120HB\r\nnext\r\n", b(120))
                }
                _ => panic!("{name}"),
            }
            .as_bytes(),
        )
    }

    #[test]
    fn a_line_that_the_console_wrapped_is_one_line_again() {
        for (name, line) in [
            ("two edges", format!("{} key abcd1234 end", "z".repeat(230))),
            (
                "wide past the edge",
                format!("{} \u{65e5}\u{672c} end", "z".repeat(119)),
            ),
            (
                "wide at the edge",
                format!("{}\u{65e5}\u{672c} end", "z".repeat(118)),
            ),
            ("colour", format!("{}abcd1234efgh end", "z".repeat(116))),
            ("an accent", format!("{}e\u{301}f end", "z".repeat(119))),
            ("a space", format!("{} second", "y".repeat(119))),
            ("own line of PowerShell", "B".repeat(120)),
        ] {
            assert_eq!(wrapped(name), [line, "next".to_owned()], "{name}");
        }
    }

    #[test]
    fn a_line_wrapped_ten_thousand_times_is_copied_once() {
        let row = "a".repeat(119);
        let mut bytes = "a".to_owned();
        while bytes.len() < 2 * 1024 * 1024 {
            bytes.push_str(&row);
            bytes.push_str("\r\n\x1b[39;120Ha");
        }
        bytes.push_str(" end\r\nnext\r\n");

        let began = std::time::Instant::now();
        let (screen, whole) = draw(bytes.as_bytes());
        // A second at most even on a slow computer, and minutes when each wrap reads the line anew.
        assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());

        let wraps = bytes.matches('\n').count() - 2;
        assert!(whole && wraps > 10_000);
        assert_eq!(screen.copied, 1 + wraps * 119 + " end".len());
        assert_eq!(plain(bytes.as_bytes()).len(), 2);
    }

    #[test]
    fn a_programs_own_full_line_stays_apart() {
        for name in ["own lines", "own lines before it scrolls"] {
            let mut lines = wrapped(name);
            lines.retain(|line| !line.is_empty());
            assert_eq!(lines, ["B".repeat(120), "B".repeat(120), "next".to_owned()]);
        }
    }

    #[test]
    fn a_short_line_is_never_joined_to_what_is_drawn_at_the_edge() {
        let lines = plain(b"ab\r\n\x1b[9;120Hb end\r\n");
        assert_eq!(
            (lines[0].as_str(), lines[lines.len() - 1].trim()),
            ("ab", "b end")
        );
        let accent = plain("xabcdefe\u{301}\r\n\x1b[9;120He end\r\n".as_bytes());
        assert_eq!(accent[0], "xabcdefe\u{301}");
    }

    #[test]
    fn a_letter_with_a_mark_at_the_edge_is_never_drawn_over() {
        // As many letters as could fill the row if each were a wide one, but the row is not full.
        let half = "\u{e9}".repeat(56);
        for (line, rest) in [
            (format!("{half} xabcdefe\u{301}"), "e end"),
            (format!("{} xabcdef\u{e9}", "z".repeat(111)), "f end"),
        ] {
            let read = plain(format!("{line}\r\n\x1b[9;120H{rest}\r\n").as_bytes());
            assert!(read[0].starts_with(&line), "{read:?}");
        }
        // The console's own wrap draws the letter and its marks once more, and they are there once.
        let line = format!("{}e\u{301}\u{323}", "z".repeat(119));
        let read = plain(format!("{line}\r\n\x1b[39;120He\u{301}\u{323}f\r\n").as_bytes());
        assert_eq!(read, [format!("{line}f")]);
        // A Hebrew point, a Thai vowel and a Devanagari sign are such marks too; a letter with its accent built in is not.
        for mark in ['\u{5b0}', '\u{e34}', '\u{941}', '\u{fe0f}'] {
            assert!(is_mark(mark), "{mark:?}");
            let line = format!("{}e{mark}", "z".repeat(119));
            let read = plain(format!("{line}\r\n\x1b[39;120He{mark}f\r\n").as_bytes());
            assert_eq!(read, [format!("{line}f")], "{mark:?}");
        }
        let drawn = "a\u{e9}\u{65e5}\u{5d0}\u{1f600}\u{2500}\u{a0}\u{202f}\u{3000}\u{e0b0}";
        assert!(!drawn.chars().any(is_mark));
    }

    #[test]
    fn a_wrapped_line_with_spaces_or_symbols_beyond_ascii_is_still_joined() {
        for odd in [
            "\u{a0}\u{a0}",
            "\u{202f}\u{2007}",
            "\u{e0b0}\u{f121}",
            "\u{ad}\u{200b}",
        ] {
            let line = format!("{}{odd}abcde", "z".repeat(113));
            let read = plain(format!("{line}\r\n\x1b[39;120Hefgh end\r\n").as_bytes());
            assert_eq!(read, [format!("{line}fgh end")], "{odd:?}");
        }
    }

    #[test]
    fn a_mark_after_a_move_is_drawn_where_the_move_led() {
        let line = format!("{}e\u{301}", "z".repeat(119));
        let read = plain(format!("{line}\r\n\x1b[39;120He\x1b[3G\u{301}\r\n").as_bytes());
        assert_eq!(read[0].matches('\u{301}').count(), 2, "{read:?}");
    }

    #[test]
    fn many_marks_on_one_letter_cost_no_more_at_each_wrap() {
        let mut text = format!("z{}{}", "\u{301}".repeat(500_000), "z".repeat(119));
        for _ in 0..4_990 {
            text.push_str("\r\n\x1b[39;120Hz");
            text.push_str(&"z".repeat(119));
        }
        let began = std::time::Instant::now();
        assert_eq!(plain(text.as_bytes()).len(), 1);
        assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    }

    #[test]
    fn a_jump_to_the_edge_that_repeats_nothing_starts_a_line() {
        assert_eq!(plain(b"ab\r\n\x1b[9;120Hx\r\n")[0], "ab");
        assert_eq!(plain(b"ab\r\n\x1b[9;120H\r\nc")[2..], ["c"]);
        assert_eq!(plain(b"ab\r\n\x1b[9;3Hb\r\n"), ["ab", "", "  b"]);
        assert_eq!(plain(b"ab\x1b[8;1H\x1b[9;120Hbc\r\n")[0], "ab");
    }

    #[test]
    fn much_ordinary_output_is_read_whole() {
        let row = "\x1b[2K\x1b[38;5;2mrow of a full screen program\x1b[0m\x1b[100Gend\r\n";

        assert_eq!(plain(row.repeat(30_000).as_bytes()).len(), 30_000);
        let spinner = "\x1b[9;119Hx".repeat(2 * 1024 * 1024 / 9);
        assert_eq!(plain(spinner.as_bytes()).len(), 2 * 1024 * 1024 / 9);
        assert_eq!(
            plain(&vec![b'x'; 2 * 1024 * 1024])[0].len(),
            2 * 1024 * 1024
        );
    }

    #[test]
    fn colours_titles_and_empty_runs_go_and_the_words_stay() {
        let out = b"\x1b]0;npm\x07\x1b[2J\x1b[H\x1b[32m> dev\x1b[0m\r\n\r\n\r\n\r\nready\x1b[1Cin\x1b[3C5 ms\r\n\r\n";

        assert_eq!(plain(out), ["> dev", "", "ready in   5 ms"]);
    }

    #[test]
    fn a_progress_line_shows_as_it_last_was() {
        assert_eq!(plain(b"10%\r50%\r100%\r\ndone"), ["100%", "done"]);
        assert_eq!(plain(b"loading...\r\x1b[Kok\n"), ["ok"]);
        assert_eq!(plain(b"abc\x08X\n"), ["abX"]);
    }

    #[test]
    fn a_cursor_move_to_another_row_starts_a_line() {
        assert_eq!(
            plain(b"one\x1b[2;1Htwo\x1b[3;3Hthree"),
            ["one", "two", "  three"]
        );
    }

    #[test]
    fn a_line_without_an_end_is_cut_and_an_unfinished_escape_is_no_text() {
        let long = vec![b'x'; MOST_COLUMNS * 2];

        assert_eq!(cut(&plain(&long)[0]).len(), MOST_COLUMNS);
        let jump = plain(b"a\x1b[999999999Cb\x1b[999999999Gc");
        assert!(jump[0].len() < MOST_COLUMNS * 2);
        assert_eq!(plain(b"ok\x1b[3"), ["ok"]);
        assert!(plain(b"").is_empty());
    }
}
