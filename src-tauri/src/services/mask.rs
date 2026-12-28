//! Hides a service's command where its own output repeats it, since a command can hold a token.

use std::collections::HashSet;

use crate::services::run::RUN_BEGINS;

/// Shown in place of what was hidden.
pub const HIDDEN: &str = "[hidden]";
/// This many characters shared with the command, over more than one of its words, are an echo of it.
const ECHO: usize = 12;
/// A word this long that mixes letters and digits is taken for a token.
const TOKEN: usize = 20;
/// A named secret shorter than this could be an ordinary word of the log.
const SECRET: usize = 6;
/// A secret of this many characters is hidden also inside a longer word: it is no chance match, and an escape such as `%3D` or `\n` can stand right before it.
const LONG: usize = 8;
/// A word of a quoted secret is hidden by itself too, down to this length.
const PART: usize = 3;
/// So many bytes of commands inside one another are searched, far more than any real one needs.
const MOST_SEARCHED: usize = 128 * 1024;

/// Which ends of the output are not where the program's own output began or ended, so a secret can be cut in two there.
#[derive(Debug, Clone, Copy, Default)]
pub struct CutAt {
    pub start: bool,
    pub end: bool,
}

const SECRET_NAMES: [&str; 8] = [
    "token",
    "secret",
    "key",
    "pass",
    "pwd",
    "auth",
    "credential",
    "bearer",
];

/// The output's characters without spaces and line breaks, since a wrapped line moves those.
struct Flat {
    chars: Vec<char>,
    /// Each one's line and place in it.
    at: Vec<(usize, usize)>,
}

impl Flat {
    fn of(lines: &[Vec<char>]) -> Self {
        let (mut chars, mut at) = (Vec::new(), Vec::new());
        for (row, line) in lines.iter().enumerate() {
            for (column, &c) in line.iter().enumerate() {
                if !c.is_whitespace() {
                    chars.push(c);
                    at.push((row, column));
                }
            }
        }
        Self { chars, at }
    }

    /// Whether the characters at `i - 1` and `i` stand side by side in the output.
    fn touching(&self, i: usize) -> bool {
        i > 0
            && i < self.at.len()
            && self.at[i - 1].0 == self.at[i].0
            && self.at[i - 1].1 + 1 == self.at[i].1
    }

    /// Whether a word goes on across the edge between `i - 1` and `i`.
    fn joined(&self, i: usize) -> bool {
        self.touching(i) && self.chars[i - 1].is_alphanumeric() && self.chars[i].is_alphanumeric()
    }

    /// Takes in the rest of a word that an echo starts or ends inside.
    fn whole_words(&self, hidden: &mut [bool]) {
        for i in 1..hidden.len() {
            hidden[i] |= hidden[i - 1] && self.touching(i);
        }
        for i in (1..hidden.len()).rev() {
            hidden[i - 1] |= hidden[i] && self.touching(i);
        }
    }

    /// Marks each place `needle` stands as words of its own, or as a secret when it is one.
    fn mark_each(&self, needle: &[char], is_secret: bool, hidden: &mut [bool]) {
        if needle.is_empty() {
            return;
        }
        for (i, window) in self.chars.windows(needle.len()).enumerate() {
            let alone = !self.joined(i) && !self.joined(i + needle.len());
            if window == needle && (alone || (is_secret && needle.len() >= LONG)) {
                hidden[i..i + needle.len()].fill(true);
            }
        }
    }

    /// Marks the end of `needle` that the output begins with, for one whose start was dropped.
    fn mark_rest(&self, needle: &[char], hidden: &mut [bool]) {
        // A character cut in two reads as this.
        let start = self.chars.iter().take_while(|&&c| c == '\u{FFFD}').count();
        let kept = &self.chars[start..];
        let rest = (1..needle.len()).map(|from| &needle[from..]).find(|rest| {
            kept.starts_with(rest) && (rest.len() >= LONG || !self.joined(start + rest.len()))
        });
        if let Some(rest) = rest {
            hidden[start..start + rest.len()].fill(true);
        }
    }

    /// Where a run may have been stopped halfway through a word: before each next one.
    fn stops(&self) -> Vec<usize> {
        let begins: Vec<char> = RUN_BEGINS.chars().collect();
        let at = self.chars.windows(begins.len()).enumerate();
        at.filter(|(_, window)| *window == begins)
            .map(|(at, _)| at)
            .collect()
    }

    /// Marks the start of `needle` that the output stops in at `stop`, for one whose end isn't there.
    fn mark_begun(&self, needle: &[char], stop: usize, hidden: &mut [bool]) {
        let kept = &self.chars[..stop];
        let begun = (1..needle.len())
            .rev()
            .map(|to| &needle[..to])
            .find(|begun| {
                kept.ends_with(begun) && (begun.len() >= LONG || !self.joined(stop - begun.len()))
            });
        if let Some(begun) = begun {
            hidden[stop - begun.len()..stop].fill(true);
        }
    }

    /// Marks what is shared with the command over more than one of its words.
    fn mark_echoes(&self, command: &str, hidden: &mut [bool]) {
        let mut chars = Vec::new();
        let mut starts = Vec::new();
        for word in command.split_whitespace() {
            starts.push(chars.len());
            chars.extend(word.chars());
        }
        if starts.len() < 2 {
            return;
        }
        if chars.len() < ECHO {
            self.mark_each(&chars, false, hidden);
            return;
        }
        let echoes: HashSet<&[char]> = chars
            .windows(ECHO)
            .enumerate()
            .filter(|(i, _)| starts.iter().any(|&s| s > *i && s < i + ECHO))
            .map(|(_, window)| window)
            .collect();
        for (i, window) in self.chars.windows(ECHO).enumerate() {
            if echoes.contains(window) {
                hidden[i..i + ECHO].fill(true);
            }
        }
        self.whole_words(hidden);
    }
}

/// `lines` with every echo of the commands, and every token in them, replaced; addresses stay.
/// `None` when a command could not be searched to its end, and then nothing of the lines may be shown.
pub fn hide<'a>(
    lines: &[String],
    cut: CutAt,
    commands: impl IntoIterator<Item = &'a str>,
) -> Option<Vec<String>> {
    let lines: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    let flat = Flat::of(&lines);
    let mut stops = flat.stops();
    stops.extend(cut.end.then_some(flat.chars.len()));
    let mut echoed = vec![false; flat.chars.len()];
    let mut secret = echoed.clone();
    for command in commands {
        let words = secrets(command, MOST_SEARCHED)?;
        flat.mark_echoes(command, &mut echoed);
        for word in words {
            let needle: Vec<char> = word.chars().filter(|c| !c.is_whitespace()).collect();
            flat.mark_each(&needle, true, &mut secret);
            if cut.start {
                flat.mark_rest(&needle, &mut secret);
            }
            for &stop in &stops {
                flat.mark_begun(&needle, stop, &mut secret);
            }
        }
    }
    let kept: Vec<Vec<bool>> = lines.iter().map(|l| addresses(l)).collect();
    let mut hidden: Vec<Vec<bool>> = lines.iter().map(|l| vec![false; l.len()]).collect();
    for (i, &(row, column)) in flat.at.iter().enumerate() {
        hidden[row][column] = secret[i] || (echoed[i] && !kept[row][column]);
    }
    let shown = lines.iter().zip(hidden);
    Some(
        shown
            .map(|(line, hidden)| replaced(line, &hidden))
            .collect(),
    )
}

fn replaced(line: &[char], hidden: &[bool]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        if !hidden[i] {
            out.push(line[i]);
            i += 1;
            continue;
        }
        out.push_str(HIDDEN);
        // On to the last hidden one, over the spaces between them.
        while i < line.len() && (hidden[i] || line[i].is_whitespace()) {
            i += 1;
        }
        while line[i - 1].is_whitespace() {
            i -= 1;
        }
    }
    out
}

/// Where a line names an address: `http://host:port`, or `host:port` alone. A path after it isn't kept.
fn addresses(line: &[char]) -> Vec<bool> {
    let mut kept = vec![false; line.len()];
    let mut start = 0;
    while start < line.len() {
        if line[start].is_whitespace() {
            start += 1;
            continue;
        }
        let len = line[start..]
            .iter()
            .position(|c| c.is_whitespace())
            .unwrap_or(line.len() - start);
        let word: String = line[start..start + len].iter().collect();
        if let Some((from, to)) = address_in(&word) {
            let before = word[..from].chars().count();
            let within = word[from..to].chars().count();
            kept[start + before..start + before + within].fill(true);
        }
        start += len;
    }
    kept
}

/// The bytes of `word` that are an address, without a sign-in, which stays a secret.
fn address_in(word: &str) -> Option<(usize, usize)> {
    let scheme = ["http://", "https://"]
        .iter()
        .find_map(|s| word.find(s).map(|at| (at, at + s.len())));
    let (from, host) = scheme.unwrap_or_else(|| {
        let quotes = word.len() - word.trim_start_matches(['"', '\'', '(', '[']).len();
        (quotes, quotes)
    });
    let end = word[host..]
        .find(['/', '?', '#', '"', '\'', ',', ')', ']', '<', '>', '|', ';'])
        .map_or(word.len(), |at| host + at);
    let authority = word[host..end].trim_end_matches('.');
    let (name, port) = match authority.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (authority, None),
    };
    let port_reads =
        port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    let host_reads = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    (host_reads && port_reads && (scheme.is_some() || port.is_some()))
        .then_some((from, host + authority.len()))
}

/// One line with the commands' secrets and echoes hidden, for an address or a reason.
pub fn hide_line<'a>(line: &str, commands: impl IntoIterator<Item = &'a str>) -> String {
    let shown = hide(&[line.to_owned()], CutAt::default(), commands);
    shown.map_or_else(|| HIDDEN.to_owned(), |lines| lines.concat())
}

/// How a command's quotes and escapes are read. All are tried, since a shell can start another one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rules {
    /// Escapes stay as they are written.
    Written,
    /// sh, bash and zsh.
    Posix,
    PowerShell,
}

/// The words of a command as a shell sees them: quotes hold spaces together, and are left out.
fn quoted_words(command: &str, rules: Rules) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, rules) {
            // Escaped, as `\"` in most shells and `` `" `` in PowerShell.
            (Some('"'), Rules::Written)
                if matches!(c, '\\' | '`') && chars.peek() == Some(&'"') =>
            {
                word.extend(chars.next());
            }
            // Inside double quotes a backslash escapes only these.
            (Some('"'), Rules::Posix) if c == '\\' => {
                match chars.next_if(|n| matches!(n, '"' | '\\' | '$' | '`' | '\n')) {
                    Some('\n') => {}
                    Some(escaped) => word.push(escaped),
                    None => word.push(c),
                }
            }
            (None | Some('$'), Rules::Posix) if c == '\\' => match chars.next() {
                Some('\n') if quote.is_none() => {}
                Some('n' | 't') if quote.is_some() => word.push(' '),
                escaped => word.extend(escaped),
            },
            // `$'…'` takes escapes, unlike plain single quotes.
            (None, Rules::Posix) if c == '$' && chars.next_if_eq(&'\'').is_some() => {
                quote = Some('$');
            }
            (Some('$'), Rules::Posix) if c == '\'' => quote = None,
            (None | Some('"'), Rules::PowerShell) if c == '`' => match chars.next() {
                Some('n' | 'r' | 't') => word.push(' '),
                escaped => word.extend(escaped),
            },
            // A quote written twice inside its own kind is one of its text.
            (Some(q), Rules::PowerShell) if c == q && chars.next_if_eq(&q).is_some() => {
                word.push(c);
            }
            (Some(q), _) if c == q => quote = None,
            (None, _) if matches!(c, '"' | '\'') => quote = Some(c),
            (None, _) if c.is_whitespace() || matches!(c, ';' | '|' | '&') => {
                words.push(std::mem::take(&mut word));
            }
            _ => word.push(c),
        }
    }
    words.push(word);
    words.retain(|w| !w.is_empty());
    words
}

fn has_quotes(text: &str) -> bool {
    ['"', '\''].iter().any(|&q| text.matches(q).count() > 1)
}

/// Values that a name or a flag calls secret, whole when quotes hold spaces inside.
fn named_values(words: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |value: &str| {
        if value.contains(char::is_whitespace) {
            found.push(value.to_owned());
            let parts = value.split_whitespace();
            found.extend(
                parts
                    .filter(|p| p.chars().count() >= PART)
                    .map(str::to_owned),
            );
        } else if value.chars().count() >= SECRET {
            found.push(value.to_owned());
        }
    };
    let mut named = false;
    for word in words {
        // `$env:NAME = 'value'` in PowerShell.
        if word == "=" {
            continue;
        }
        if named {
            add(word);
        }
        named = match word.split_once('=') {
            // One with quotes and spaces is a command around the value, read by itself.
            Some((name, value))
                if is_secret_name(name)
                    && !(has_quotes(value) && value.contains(char::is_whitespace)) =>
            {
                add(value);
                value.is_empty()
            }
            _ => !word.contains(char::is_whitespace) && is_secret_name(word),
        };
    }
    found
}

/// The words of a command that are likely tokens or passwords, as written and as a shell passes them on.
/// `None` when that takes reading more than `most` bytes, since a secret may be in what is left.
fn secrets(command: &str, most: usize) -> Option<Vec<String>> {
    let mut found = Vec::new();
    let mut known = HashSet::from([command.to_owned()]);
    let mut left = vec![command.to_owned()];
    let mut searched = 0;
    while let Some(command) = left.pop() {
        searched += command.len();
        if searched > most {
            return None;
        }
        found.extend(plain_values(&command));
        for rules in [Rules::Written, Rules::Posix, Rules::PowerShell] {
            let words = quoted_words(&command, rules);
            found.extend(named_values(&words));
            found.extend(plain_values(&words.join(" ")));
            // A command inside quotes, as after `sh -c`; shorter each time, since its quotes are gone.
            for word in words {
                let inner = word.contains(char::is_whitespace) && word.len() < command.len();
                if inner && known.insert(word.clone()) {
                    left.push(word);
                }
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    Some(found)
}

/// Secrets found by the words alone, whatever quotes stand around them.
fn plain_values(command: &str) -> Vec<String> {
    let mut found = Vec::new();
    // The last word named a secret, so this one is its value: `--token abc`.
    let mut named = false;
    for word in command.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`')) {
        if word.is_empty() || word == "=" {
            continue;
        }
        let mut names_next = false;
        for piece in word
            .split(['=', '?', '&', ';', ','])
            .filter(|piece| !piece.is_empty())
        {
            if (named || names_next) && piece.chars().count() >= SECRET {
                found.push(piece.to_owned());
            }
            names_next = is_secret_name(piece);
        }
        // `Authorization:` and `Bearer` name what follows, as a flag does.
        named = names_next;
        found.extend(tokens(word));
    }
    found
}

fn is_secret_name(word: &str) -> bool {
    let word = word.trim_end_matches(':').to_ascii_lowercase();
    // A path or an address may hold `key` anywhere, and it names nothing.
    let plain = word.chars().count() <= 40 && !word.contains(['/', '\\', '@']);
    plain && SECRET_NAMES.iter().any(|name| word.contains(name))
}

/// The parts of one word that look random, and a sign-in inside an address.
fn tokens(word: &str) -> Vec<String> {
    let mut found = Vec::new();
    if let Some((_, rest)) = word.split_once("://")
        && let Some((sign_in, _)) = rest.split('/').next().and_then(|a| a.rsplit_once('@'))
    {
        found.push(sign_in.to_owned());
        found.extend(sign_in.split_once(':').map(|(_, pass)| pass.to_owned()));
    }
    let random = |part: &str| {
        part.chars().count() >= TOKEN
            && part.chars().any(|c| c.is_ascii_digit())
            && part.chars().any(char::is_alphabetic)
    };
    let value = word.split_once('=').map_or(
        word,
        |(name, value)| {
            if value.is_empty() { name } else { value }
        },
    );
    let file = value.rsplit(['/', '\\']).next().is_some_and(|last| {
        last.rsplit_once('.').is_some_and(|(_, ext)| {
            (1..=5).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphabetic())
        })
    });
    let path = file
        || value.contains("://")
        || value.contains('\\')
        || value.starts_with(['/', '.', '~', '@', '-']);
    if !path && random(value) {
        found.push(value.to_owned());
    }
    found.extend(
        word.split(['/', '\\', ':', '@', '?', '&', '=', ',', ';', '.'])
            .filter(|part| random(part))
            .map(str::to_owned),
    );
    found.retain(|part| !part.is_empty());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNNEL: &str = "cloudflared tunnel --url http://localhost:5173";
    const NAMED: &str = "nosuch-tunnel run --token FAKE-SECRET-token-0000";

    fn hidden(output: &str, command: &str) -> String {
        let lines: Vec<String> = output.lines().map(str::to_owned).collect();
        hide(&lines, CutAt::default(), [command])
            .unwrap()
            .join("\n")
    }

    #[test]
    fn a_shells_error_that_prints_the_command_loses_it() {
        let powershell = "nosuch-tunnel : The term 'nosuch-tunnel' is not recognized\nAt line:1 char:1\n+ nosuch-tunnel run --token FAKE-SECRET-token-0000\n+ ~~~~~~~~~~~~~";

        let shown = hidden(powershell, NAMED);

        assert_eq!(
            shown,
            "nosuch-tunnel : The term 'nosuch-tunnel' is not recognized\nAt line:1 char:1\n+ [hidden]\n+ ~~~~~~~~~~~~~"
        );
    }

    #[test]
    fn an_echo_wrapped_or_cut_by_the_shell_is_still_hidden() {
        let wrapped = hidden(
            "+ nosuch-tunnel run --token FAKE-SEC\nRET-token-0000",
            NAMED,
        );
        let cut = hidden("+ ... tunnel run --token FAKE-SECRET-t ...", NAMED);

        assert_eq!(wrapped, "+ [hidden]\n[hidden]");
        assert!(!cut.contains("FAKE") && !cut.contains("run"), "{cut}");
    }

    #[test]
    fn a_token_is_hidden_wherever_it_stands() {
        for (output, command) in [
            ("bad token FAKE-SECRET-token-0000!", NAMED),
            ("sign-in hunter22 refused", "app --password hunter22"),
            ("sign-in hunter22 refused", "app --password=hunter22"),
            ("sign-in hunter22 refused", "$env:DB_PASS='hunter22'; app"),
            (
                "got Bearer abc123xyz",
                "curl -H 'Authorization: Bearer abc123xyz' x",
            ),
            (
                "dial user:hunter22@db",
                "app postgres://user:hunter22@db:5432/x",
            ),
            (
                "GET /hook?key=abc123xyz",
                "app http://h.example/hook?key=abc123xyz",
            ),
        ] {
            let shown = hidden(output, command);
            assert!(shown.contains(HIDDEN), "{command}: {shown}");
            for secret in ["FAKE", "hunter22", "abc123xyz"] {
                assert!(!shown.contains(secret), "{command}: {shown}");
            }
        }
    }

    #[test]
    fn a_quoted_secret_with_spaces_is_hidden_whole_and_by_its_words() {
        for command in [
            "API_KEY='abc def ghi' app",
            "API_KEY=\"abc def ghi\" app",
            "$env:API_KEY = 'abc def ghi'; app",
            "app --token 'abc def ghi' run",
            "app --token \"abc def ghi\" run",
            "app --token='abc def ghi' run",
            "sh -c 'API_KEY=\"abc def ghi\" app'",
            "sh -c \"API_KEY='abc def ghi' app\"",
        ] {
            assert_eq!(
                hidden("key abc def ghi.", command),
                "key [hidden].",
                "{command}"
            );
            assert_eq!(
                hidden("key abc d\nef ghi.", command),
                "key [hidden]\n[hidden].",
                "{command}"
            );
            assert_eq!(
                hidden("1 abc, 2 ghi", command),
                "1 [hidden], 2 [hidden]",
                "{command}"
            );
            assert_eq!(
                hidden("run app abcdef", command),
                "run app abcdef",
                "{command}"
            );
        }
        assert_eq!(
            hidden("key abcdefghi", "API_KEY=abcdefghi app"),
            "key [hidden]"
        );
    }

    #[test]
    fn a_long_secret_is_hidden_also_right_after_an_escape() {
        let command = "API_KEY=FAKEq7kPw3nXv9sLm2t npm run dev";
        for (output, shown) in [
            (
                "GET /cb?next=token%3DFAKEq7kPw3nXv9sLm2t 200",
                "GET /cb?next=token%3D[hidden] 200",
            ),
            (
                r#"{"err":"bad key:\nFAKEq7kPw3nXv9sLm2t"}"#,
                r#"{"err":"bad key:\n[hidden]"}"#,
            ),
            (
                r#"{"err":"\u001b[31mFAKEq7kPw3nXv9sLm2t\u001b[0m"}"#,
                r#"{"err":"\u001b[31m[hidden]\u001b[0m"}"#,
            ),
        ] {
            assert_eq!(hidden(output, command), shown);
        }
        assert_eq!(
            hidden("the abcdefs", "API_KEY=abcdef app"),
            "the abcdefs",
            "a short one inside a word is a chance match"
        );
    }

    #[test]
    fn a_secret_with_quotes_inside_is_hidden() {
        for command in [
            "DB_PASSWORD='p\"4ss\"w0rd' app",
            "$env:DB_PASSWORD='p\"4ss\"w0rd'; app",
            "app --password 'p\"4ss\"w0rd'",
        ] {
            assert_eq!(
                hidden("login p\"4ss\"w0rd failed", command),
                "login [hidden] failed",
                "{command}"
            );
        }
    }

    #[test]
    fn quoted_words_that_are_no_secret_stay() {
        let command = "app --title 'run the dev server' --greeting \"it's up\"";

        assert_eq!(
            hidden("a dev server, up and run", command),
            "a dev server, up and run"
        );
    }

    #[test]
    fn a_secret_in_an_address_goes_and_the_rest_of_it_stays() {
        let shown = |url: &str| hide_line(url, [NAMED]);

        assert_eq!(
            shown("https://demo.trycloudflare.com/?token=FAKE-SECRET-token-0000&x=1"),
            "https://demo.trycloudflare.com/?token=[hidden]&x=1"
        );
        assert_eq!(
            shown("https://demo.trycloudflare.com/FAKE-SECRET-token-0000/app"),
            "https://demo.trycloudflare.com/[hidden]/app"
        );
        for plain in [
            "https://demo.trycloudflare.com",
            "https://four-fake-words.z1.trycloudflare.com",
            "http://localhost:5173/",
        ] {
            assert_eq!(shown(plain), plain);
        }
    }

    #[test]
    fn an_address_is_never_hidden_even_inside_an_echo() {
        let log = "INF origin url http://localhost:5173 is up\nINF https://fake-words-here.trycloudflare.com";
        assert_eq!(
            hidden(log, TUNNEL),
            log.replace("url http", "[hidden] http")
        );

        let echo = hidden("> cloudflared tunnel --url http://localhost:5173", TUNNEL);
        assert_eq!(echo, "> [hidden] http://localhost:5173");

        let serve = "python manage.py runserver 0.0.0.0:8000";
        let shown = hidden("Starting runserver 0.0.0.0:8000 now", serve);
        assert!(shown.contains("0.0.0.0:8000 now"), "{shown}");
    }

    #[test]
    fn ordinary_words_of_the_command_stay_in_the_log() {
        let log = "> cerberus@1.0.0 dev\n> vite\n\n  VITE ready, run `npm run build` for a dev build\n  12 packages run by npm";

        assert_eq!(hidden(log, "npm run dev"), log);
        assert_eq!(
            hidden("> npm run dev\nready", "npm run dev"),
            "> [hidden]\nready"
        );
        assert_eq!(
            hidden("pnpm run develop", "npm run dev"),
            "pnpm run develop"
        );
        assert_eq!(hidden("vite v8 ready", "vite"), "vite v8 ready");
        assert_eq!(
            hidden("auth basic on, key rotated", "app --auth basic"),
            "auth basic on, key rotated"
        );
    }

    #[test]
    fn a_path_in_a_stack_trace_stays() {
        let command = r"node C:\work\project2\server-main-entry.js";
        let log = r"    at C:\work\project2\server-main-entry.js:10:3";

        assert_eq!(hidden(log, command), log);
    }

    #[test]
    fn a_secret_written_with_an_escape_is_hidden_as_it_is_printed_too() {
        for (command, printed) in [
            (r"API_KEY=demo\$123 app", "demo$123"),
            (r#"API_KEY="demo\$123" app"#, "demo$123"),
            (r#"app --token "de\\mo\`123""#, r"de\mo`123"),
            (r"app --token demo\ one\ 123", "demo one 123"),
            (r"API_KEY='it'\''s-demo' app", "it's-demo"),
            (r"API_KEY=$'demo\'123' app", "demo'123"),
            (r#"sh -c "API_KEY='demo\$123' app""#, "demo$123"),
            ("$env:API_KEY = \"demo`$123\"; app", "demo$123"),
            ("app --token demo`&123", "demo&123"),
            ("$env:API_KEY = 'it''s-demo'; app", "it's-demo"),
            ("$env:API_KEY = \"say\"\"demo\"; app", "say\"demo"),
        ] {
            assert_eq!(
                hidden(&format!("key {printed} refused"), command),
                "key [hidden] refused",
                "{command}"
            );
            let written = hidden(&format!("> {command}"), command);
            assert!(
                !written.contains("123") && !written.contains("demo"),
                "{written}"
            );
        }
    }

    #[test]
    fn a_secret_after_many_quoted_words_is_still_found() {
        let words: String = (0..200).map(|n| format!("'hello world{n}' ")).collect();
        let command = format!("app {words}; sh -c \"API_KEY='abc def ghi' app\"");

        assert_eq!(
            hidden("key abc def ghi refused", &command),
            "key [hidden] refused"
        );
    }

    #[test]
    fn a_command_that_cant_be_searched_to_its_end_shows_nothing() {
        let command = "sh -c \"API_KEY='abc def' app\"";

        assert!(secrets(command, command.len() * 4).is_some());
        assert!(secrets(command, command.len() + 5).is_none());
        // Longer than any command that can be saved.
        let long = "x ".repeat(MOST_SEARCHED);
        assert!(hide(&["ready".to_owned()], CutAt::default(), [long.as_str()]).is_none());
        assert_eq!(hide_line("http://localhost:1/", [long.as_str()]), HIDDEN);
    }

    #[test]
    fn the_longest_commands_people_write_are_searched_whole() {
        let env: String = (0..150)
            .map(|n| format!("NAME_{n}='some value {n}' "))
            .collect();
        let script = format!("{env} app --title \\\"a \\\\\\\"b c\\\\\\\" d\\\"");
        for command in [
            format!("sh -c \"{script}\""),
            format!(
                "powershell -Command \"& {{ sh -c '{}' }}\"",
                script.replace('\'', "''")
            ),
        ] {
            assert!(command.len() > 3_000 && command.len() < 8 * 1024);
            assert!(secrets(&command, MOST_SEARCHED).is_some());
        }
    }
}
