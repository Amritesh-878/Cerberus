//! Reads a transcript in pieces, so neither its size nor one endless line decides how much memory a search takes.

use std::io::{self, Read};

use memchr::memchr;
use memchr::memmem::{self, Finder};

use crate::findchat::read::{Query, forgives, one_edit, plain_pieces};

/// Read at a time, and as often as this a search looks whether it is still wanted.
pub const PIECE: usize = 256 * 1024;

/// What a word needs in the raw file to be in one of its messages.
struct Needed<'q> {
    word: &'q [u8],
    /// Its runs of plain letters and digits, all of which are somewhere in a file that holds it.
    pieces: Vec<Finder<'q>>,
    /// Set for a word that also matches one edit away.
    near: Option<Near<'q>>,
    /// Letters beyond ASCII that turn into one of the word's own in lower case.
    folding: Vec<&'static str>,
}

/// The only two that do so: the Turkish capital I with a dot, and the sign for kelvin.
const FOLDING: [(char, &str); 2] = [('i', "\u{130}"), ('k', "\u{212a}")];

/// The two parts of a word of which one edit leaves one whole.
struct Near<'q> {
    left: Finder<'q>,
    right: Finder<'q>,
}

impl<'q> Needed<'q> {
    fn of(word: &'q str) -> Self {
        let bytes = word.as_bytes();
        let half = bytes.len() / 2;
        Self {
            word: bytes,
            pieces: plain_pieces(word).map(Finder::new).collect(),
            near: forgives(word).then(|| Near {
                left: Finder::new(&bytes[..half]),
                right: Finder::new(&bytes[half + 1..]),
            }),
            folding: FOLDING
                .iter()
                .filter(|(plain, _)| word.contains(*plain))
                .map(|(_, letter)| *letter)
                .collect(),
        }
    }

    /// Whether `lower` holds a run one edit from the word.
    fn is_near(&self, lower: &[u8]) -> bool {
        self.near
            .as_ref()
            .is_some_and(|near| near.is_in(lower, self.word))
    }

    /// Whether `lower` holds a letter that only turns into one of the word's own in full lower case.
    fn may_fold(&self, lower: &[u8]) -> bool {
        self.folding.iter().any(|letter| has(lower, letter))
    }
}

impl Near<'_> {
    fn is_in(&self, lower: &[u8], word: &[u8]) -> bool {
        let half = word.len() / 2;
        let sizes = word.len() - 1..=word.len() + 1;
        // Half a word is everywhere, so the two letters beside it are looked at before anything is compared.
        every(&self.left, lower).any(|start| {
            let after = &lower[start + half..];
            may_go_on(after.first(), after.get(1), word[half], word.get(half + 1))
                && sizes.clone().any(|size| {
                    lower
                        .get(start..start + size)
                        .is_some_and(|run| one_edit(word, run))
                })
        }) || every(&self.right, lower).any(|at| {
            let before = &lower[..at];
            let end = at + (word.len() - half - 1);
            may_go_on(
                before.last(),
                before.len().checked_sub(2).map(|i| &before[i]),
                word[half],
                half.checked_sub(1).map(|i| &word[i]),
            ) && sizes.clone().any(|size| {
                end.checked_sub(size)
                    .is_some_and(|start| one_edit(word, &lower[start..end]))
            })
        })
    }
}

/// Where `part` is in `lower`, also where two of them overlap, as in "hahaha".
fn every<'a>(part: &'a Finder, lower: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + part.find(lower.get(from..)?)?;
        from = at + 1;
        Some(at)
    })
}

/// Whether a run can still be one edit from its word, by the first two letters next to the half that is whole:
/// the letter there is right, or one was changed, added, left out or swapped with its neighbour.
fn may_go_on(first: Option<&u8>, second: Option<&u8>, wanted: u8, then: Option<&u8>) -> bool {
    let Some(&first) = first else {
        // The word's last letter can be the one left out.
        return true;
    };
    first == wanted
        || then
            .is_none_or(|&then| first == then || second.is_none_or(|&s| s == then || s == wanted))
}

/// A search's words, made ready once for all files.
pub struct Words<'q>(Vec<Needed<'q>>);

impl<'q> Words<'q> {
    pub fn of(query: &'q Query) -> Self {
        Self(query.words().iter().map(|w| Needed::of(w)).collect())
    }

    /// Which words the raw file or the chat's `folder` could hold, exactly or by one edit; `None` once it is cancelled.
    /// It stops at the first place where all of them could be.
    pub fn could_be_in(
        &self,
        mut file: impl Read,
        folder: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Option<Vec<bool>>> {
        // A chat moved to another folder may not name it anywhere, so the folder is looked at as well.
        let folder = folder.unwrap_or_default().to_ascii_lowercase();
        let mut could: Vec<bool> = self
            .0
            .iter()
            .map(|w| {
                w.pieces.iter().all(|p| p.find(folder.as_bytes()).is_some())
                    || w.is_near(folder.as_bytes())
                    || w.may_fold(folder.as_bytes())
            })
            .collect();
        let mut missing: Vec<Vec<&Finder>> =
            self.0.iter().map(|w| w.pieces.iter().collect()).collect();
        // So much of a piece is looked at again with the next one that no word is lost between them.
        let kept = self.0.iter().map(|w| w.word.len() + 1).max().unwrap_or(0);
        let mut buffer = vec![0; PIECE.max(kept * 4)];
        let mut held = 0;
        while !could.iter().all(|&could| could) {
            if cancelled() {
                return Ok(None);
            }
            let read = fill(&mut file, &mut buffer[held..])?;
            if read == 0 {
                break;
            }
            buffer[held..held + read].make_ascii_lowercase();
            let lower = &buffer[..held + read];
            for ((word, could), missing) in self.0.iter().zip(&mut could).zip(&mut missing) {
                if !*could {
                    missing.retain(|piece| piece.find(lower).is_none());
                    *could = missing.is_empty() || word.is_near(lower) || word.may_fold(lower);
                }
            }
            let end = held + read;
            let from = end.saturating_sub(kept);
            buffer.copy_within(from..end, 0);
            held = end - from;
        }
        Ok(Some(could))
    }

    /// Whether word `at` could be in this one line, in lower case; `typo` also takes a word one edit away.
    pub fn could_be_on(&self, at: usize, lower: &[u8], typo: bool) -> bool {
        self.0.get(at).is_some_and(|word| {
            word.pieces.iter().all(|piece| piece.find(lower).is_some())
                || (typo && word.is_near(lower))
                || word.may_fold(lower)
        })
    }
}

/// Fills as much of `buffer` as there is to read.
fn fill(file: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < buffer.len() {
        match file.read(&mut buffer[read..]) {
            Ok(0) => break,
            Ok(more) => read += more,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(read)
}

/// A file's lines, one at a time. One longer than `most` is passed over without being kept.
pub struct Lines<'c, R> {
    file: R,
    most: usize,
    cancelled: &'c dyn Fn() -> bool,
    buffer: Vec<u8>,
    /// Where the next line starts in the buffer, and where what was read ends.
    from: usize,
    end: usize,
    /// The line at `from` was too long, and its rest is still to be passed over.
    skipping: bool,
    piece: usize,
    done: bool,
}

/// What a file read for its ends alone takes at a time.
const FIRST_PIECE: usize = 64 * 1024;

impl<'c, R: Read> Lines<'c, R> {
    pub fn new(file: R, most: usize, cancelled: &'c dyn Fn() -> bool) -> Self {
        Self {
            file,
            most,
            cancelled,
            buffer: Vec::new(),
            from: 0,
            end: 0,
            skipping: false,
            piece: FIRST_PIECE,
            done: false,
        }
    }

    /// The next line without its end; `None` after the last one, or once it is cancelled.
    pub fn next(&mut self) -> io::Result<Option<&[u8]>> {
        let mut looked = 0;
        while !(self.cancelled)() {
            let left = &self.buffer[self.from..self.end];
            if let Some(at) = memchr(b'\n', &left[looked..]).map(|at| at + looked) {
                let line = self.from..self.from + at;
                self.from = line.end + 1;
                looked = 0;
                if std::mem::take(&mut self.skipping) || line.len() > self.most {
                    continue;
                }
                return Ok(Some(&self.buffer[line]));
            }
            if self.done {
                let line = self.from..self.end;
                self.from = self.end;
                let kept = !self.skipping && !line.is_empty() && line.len() <= self.most;
                self.skipping = false;
                return Ok(kept.then(|| &self.buffer[line]));
            }
            if self.skipping || left.len() > self.most {
                self.skipping = true;
                self.from = self.end;
            }
            looked = self.end - self.from;
            self.more()?;
        }
        Ok(None)
    }

    /// Reads on behind what is still needed.
    fn more(&mut self) -> io::Result<()> {
        self.buffer.copy_within(self.from..self.end, 0);
        self.end -= self.from;
        self.from = 0;
        let room = self.end + self.piece;
        if self.buffer.len() < room {
            self.buffer.resize(room, 0);
        }
        // Only a file that needs more than its first records is read in larger pieces.
        self.piece = PIECE;
        let read = fill(&mut self.file, &mut self.buffer[self.end..room])?;
        self.end += read;
        self.done = read == 0;
        Ok(())
    }
}

/// Whether a record has `part` in it somewhere, which costs far less than parsing it.
pub fn has(line: &[u8], part: &str) -> bool {
    memmem::find(line, part.as_bytes()).is_some()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn never() -> bool {
        false
    }

    /// Counts what is read, as a file would be.
    struct Counted<'a> {
        left: &'a [u8],
        read: &'a Cell<usize>,
    }

    impl Read for Counted<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.left.read(buf)?;
            self.read.set(self.read.get() + n);
            Ok(n)
        }
    }

    fn could(file: &[u8], query: &str) -> Vec<bool> {
        let query = Query::new(query);
        Words::of(&query)
            .could_be_in(file, None, &never)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_word_cut_by_the_edge_of_a_piece_is_found_wherever_it_is_cut() {
        let word = "Dashboard";
        for before in 0..=word.len() + 2 {
            for edge in [PIECE, PIECE * 2] {
                let mut file = vec![b' '; PIECE * 3];
                let at = edge - before;
                file[at..at + word.len()].copy_from_slice(word.as_bytes());

                assert_eq!(could(&file, "dashboard"), [true], "{before} before {edge}");
                assert_eq!(could(&file, "dashbaord"), [true], "a typo, {before}");
                assert_eq!(could(&file, "dxshbaord"), [false], "two typos, {before}");
            }
        }
    }

    #[test]
    fn a_half_that_overlaps_itself_is_found_at_every_place() {
        for text in ["hahahaxha", "xhahahaxha", "aaaaaaab", "aaaaaaaab"] {
            let near = if text.contains('h') {
                "hahahah"
            } else {
                "aaabb"
            };
            assert_eq!(could(text.as_bytes(), near), [true], "{near} in {text}");
        }
    }

    #[test]
    fn a_words_pieces_may_be_far_apart_and_each_word_is_told_alone() {
        let mut file = vec![b' '; PIECE * 3];
        file[10..14].copy_from_slice(b"auth");
        file[PIECE * 2 + 50..PIECE * 2 + 55].copy_from_slice(b"token");

        assert_eq!(could(&file, "auth.token giraffe"), [true, false]);
    }

    #[test]
    fn a_letter_that_folds_into_the_word_counts_in_every_piece() {
        for at in [10, PIECE - 1, PIECE * 2 + 50] {
            let mut file = vec![b' '; PIECE * 3];
            let kelvin = "\u{212a}elv";
            file[at..at + kelvin.len()].copy_from_slice(kelvin.as_bytes());

            assert_eq!(could(&file, "kelv giraffe"), [true, false], "at {at}");
        }
    }

    #[test]
    fn a_raw_look_ends_where_all_words_could_be_and_soon_after_a_cancel() {
        let file = [&b"login"[..], &vec![b' '; PIECE * 20]].concat();
        let look = |query: &str, cancelled: &dyn Fn() -> bool| {
            let query = Query::new(query);
            let read = Cell::new(0);
            let counted = Counted {
                left: &file,
                read: &read,
            };
            let could = Words::of(&query).could_be_in(counted, None, cancelled);
            (could.unwrap(), read.get())
        };
        let asked = Cell::new(0);

        let (found, read) = look("login", &never);
        let (stopped, read_on) = look("giraffe", &|| asked.replace(asked.get() + 1) == 3);

        assert_eq!(found, Some(vec![true]));
        assert!(read <= PIECE, "{read} bytes read");
        assert_eq!(stopped, None);
        assert!(read_on <= PIECE * 3, "{read_on} bytes read");
    }

    #[test]
    fn lines_come_whole_and_one_too_long_is_passed_over() {
        let sizes = [
            0,
            1,
            FIRST_PIECE - 2,
            FIRST_PIECE,
            3,
            PIECE + 7,
            900_000,
            900_001,
            5,
            PIECE * 9,
            0,
            20,
        ];
        let file: Vec<Vec<u8>> = (b'a'..).zip(sizes).map(|(b, n)| vec![b; n]).collect();
        for end in [&b""[..], b"\n"] {
            let bytes = [&file.join(&b'\n'), end].concat();
            let mut lines = Lines::new(&bytes[..], 900_000, &never);
            let mut came = Vec::new();
            while let Some(line) = lines.next().unwrap() {
                came.push(line.to_vec());
            }

            let kept: Vec<_> = file.iter().filter(|l| l.len() <= 900_000).collect();
            assert!(came.iter().eq(kept), "lines of the wrong size or order");
        }
    }

    #[test]
    fn a_line_without_an_end_takes_no_more_memory_than_the_longest_kept_one() {
        let most = PIECE * 2;
        let endless = vec![b'x'; PIECE * 60];
        let mut lines = Lines::new(&endless[..], most, &never);

        assert_eq!(lines.next().unwrap(), None);
        assert!(
            lines.buffer.len() <= most + PIECE * 2,
            "{}",
            lines.buffer.len()
        );

        let asked = Cell::new(0);
        let read = Cell::new(0);
        let counted = Counted {
            left: &endless,
            read: &read,
        };
        let stop = || asked.replace(asked.get() + 1) == 5;
        assert_eq!(Lines::new(counted, most, &stop).next().unwrap(), None);
        assert!(read.get() <= PIECE * 6, "{} bytes read", read.get());
    }
}
