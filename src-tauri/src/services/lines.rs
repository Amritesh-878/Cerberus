//! A service's raw terminal output as plain lines, for a chat to read.

use std::iter::Peekable;
use std::str::Chars;

/// Past this a line is cut once it is shown, and a cursor that jumps there makes no room.
const MOST_COLUMNS: usize = 4096;
const TAB: usize = 8;
/// So many places in lines are made for one reading. A console of 120 columns can't need more for all the output that is kept, even one that draws a single character at the end of each row.
const MOST_PLACES: usize = 32 * 1024 * 1024;

/// What a service printed, as far as it could be read.
pub struct Plain {
    /// As a person would have seen them, whole and oldest first, without empty ones at the end.
    pub lines: Vec<String>,
    /// False when the rest was left out.
    pub whole: bool,
}

#[derive(Default)]
struct Screen {
    done: Vec<String>,
    line: Vec<char>,
    column: usize,
    places: usize,
}

impl Screen {
    fn put(&mut self, c: char) {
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
        let line: String = self.line.drain(..).collect();
        let line = line.trim_end();
        // One empty line says as much as many.
        if !line.is_empty() || self.done.last().is_some_and(|last| !last.is_empty()) {
            self.done.push(line.to_owned());
        }
        self.column = 0;
    }

    /// The moves a console draws its lines with; colours and modes change no text.
    fn control(&mut self, params: &str, last: char) {
        let mut numbers = params.split(';').map(|n| n.parse::<usize>().ok());
        let first = numbers.next().flatten();
        let steps = first.unwrap_or(1).max(1);
        match last {
            'C' => self.go(self.column.saturating_add(steps)),
            'D' => self.column = self.column.saturating_sub(steps),
            'G' => self.go(steps - 1),
            'A' | 'B' | 'E' | 'F' | 'H' | 'd' | 'f' => {
                self.end_line();
                if matches!(last, 'H' | 'f') {
                    let column = numbers.next().flatten().unwrap_or(1).max(1);
                    self.go(column - 1);
                }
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

/// The lines of `bytes`, up to a bound of work.
pub fn plain(bytes: &[u8]) -> Plain {
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars().peekable();
    let mut screen = Screen::default();
    let mut whole = true;
    while let Some(c) = chars.next() {
        if screen.places > MOST_PLACES {
            // The line it stopped in may have been drawn over next, so it is no line anyone saw.
            screen.line.clear();
            whole = false;
            break;
        }
        match c {
            '\n' => screen.end_line(),
            '\r' => screen.column = 0,
            '\x08' => screen.column = screen.column.saturating_sub(1),
            '\t' => screen.go((screen.column / TAB + 1) * TAB),
            '\x1b' => screen.escape(&mut chars),
            c if c.is_control() => {}
            c => screen.put(c),
        }
    }
    screen.end_line();
    while screen.done.last().is_some_and(String::is_empty) {
        screen.done.pop();
    }
    Plain {
        lines: screen.done,
        whole,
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
