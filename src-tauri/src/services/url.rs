//! Finds a service's address in its output: a tunnel's public URL, else a local dev server's.

use crate::services::lines::EDGE;

/// A line longer than this is not one a server prints its address on; the rest is dropped.
const MOST_LINE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `cloudflared` also prints the local address it forwards to, so only the public one counts.
    Tunnel,
    Local,
}

impl Rule {
    pub fn for_command(command: &str) -> Self {
        let tunnel = command.split_whitespace().any(|word| {
            let word = word.trim_matches(|c| c == '"' || c == '\'');
            let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
            // npm installs it as `.cmd` and `.ps1` shims on Windows.
            let stem = name.rsplit_once('.').map_or(name, |(stem, ext)| {
                if ["exe", "cmd", "bat", "ps1"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
                {
                    stem
                } else {
                    name
                }
            });
            stem.eq_ignore_ascii_case("cloudflared")
        });
        if tunnel { Self::Tunnel } else { Self::Local }
    }
}

/// Reads output as it comes, a chunk at a time, and keeps the first URL of the run.
#[derive(Debug)]
pub struct Finder {
    rule: Rule,
    line: Vec<u8>,
    /// The text of a line that fills the console, whose last word may go on in the next one.
    held: Option<String>,
    found: Option<String>,
}

impl Finder {
    pub fn new(rule: Rule) -> Self {
        Self {
            rule,
            line: Vec::new(),
            held: None,
            found: None,
        }
    }

    /// The URL, the first time one shows; later ones of the same run are ignored.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        if self.found.is_some() {
            return None;
        }
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                if let Some(url) = self.end_line() {
                    self.found = Some(url.clone());
                    return Some(url);
                }
            } else if self.line.len() < MOST_LINE {
                self.line.push(byte);
            }
        }
        None
    }

    fn end_line(&mut self) -> Option<String> {
        let raw = String::from_utf8_lossy(&self.line).into_owned();
        let cut = self.line.len() >= MOST_LINE;
        self.line.clear();
        let held = self.held.take();
        // The second half of a line break says nothing yet.
        if raw.is_empty() && held.is_some() {
            self.held = held;
            return None;
        }
        let rest = held.as_deref().and_then(|held| goes_on(&raw, held));
        let (text, fills) = match (held, rest) {
            (Some(held), Some(rest)) => {
                // Without its first character, which `held` ends with already.
                let mut rest = rest.chars();
                rest.next();
                (held + rest.as_str(), fills_a_row(rest.as_str()))
            }
            (held, _) => {
                if let Some(url) = held.and_then(|held| find(self.rule, &held)) {
                    return Some(url);
                }
                let text = strip_escapes(&raw);
                let fills = fills_a_row(&text);
                (text, fills)
            }
        };
        // The last word can be the first part of an address, which with a port cut short is another one.
        let last = text
            .char_indices()
            .rfind(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, c)| at + c.len_utf8());
        let too_long = cut || text.len() > MOST_LINE;
        if last < text.len() && (fills || too_long) {
            let url = find(self.rule, &text[..last]);
            if url.is_none() && !too_long {
                self.held = Some(text);
            }
            return url;
        }
        find(self.rule, &text)
    }
}

/// Whether a line is as wide as the console, whose wide characters take two columns.
fn fills_a_row(text: &str) -> bool {
    let all = text.chars().count();
    let wide = text.chars().filter(|c| !c.is_ascii()).count();
    all <= EDGE + 1 && all + wide >= EDGE
}

/// The rest of `held` when the console only wrapped it: it jumps back to its edge and writes the character there once more.
fn goes_on(raw: &str, held: &str) -> Option<String> {
    let mut left = raw;
    loop {
        left = left.strip_prefix("\x1b[")?;
        let end = left.find(|c: char| ('@'..='~').contains(&c))?;
        let (params, after) = (&left[..end], &left[end + 1..]);
        match left.as_bytes()[end] {
            b'm' => left = after,
            b'H' => {
                let column: usize = params.split(';').nth(1)?.parse().ok()?;
                let rest = strip_escapes(after);
                let again = rest.chars().next() == held.chars().last();
                return (column >= EDGE && again).then_some(rest);
            }
            _ => return None,
        }
    }
}

/// The first URL in one line of plain text, by the rule.
pub fn find(rule: Rule, text: &str) -> Option<String> {
    match rule {
        Rule::Tunnel => text.match_indices("https://").find_map(|(at, _)| {
            let url = url_at(&text[at..]);
            let authority = url
                .trim_start_matches("https://")
                .split(['/', '?', '#', '\\'])
                .next()?;
            // What stands before an `@` is a sign-in, and the site is the one after it.
            if authority.contains('@') {
                return None;
            }
            let name = authority
                .split(':')
                .next()?
                .strip_suffix(".trycloudflare.com")?;
            // Cloudflare can put a zone of its own after the words, as in `four-words.z1`.
            let part = |part: &str| {
                !part.is_empty()
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            };
            name.split('.')
                .all(part)
                .then(|| format!("https://{name}.trycloudflare.com"))
        }),
        Rule::Local => text.match_indices("http://").find_map(|(at, _)| {
            let url = url_at(&text[at..]);
            let rest = url.trim_start_matches("http://");
            let (host, port) = rest.split('/').next()?.split_once(':')?;
            let local = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
            (local
                && !port.is_empty()
                && port.len() <= 5
                && port.bytes().all(|b| b.is_ascii_digit()))
            .then(|| format!("http://{host}:{port}/"))
        }),
    }
}

// Up to the first character a URL can't hold, then without closing punctuation a log adds after it.
fn url_at(text: &str) -> &str {
    let end = text
        .find(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '|' | '`')
        })
        .unwrap_or(text.len());
    text[..end].trim_end_matches(['.', ',', ';', ')', ']'])
}

/// Drops terminal escapes (colours, cursor moves, titles), so a coloured URL reads as plain text.
pub fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in @..~.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            // OSC: up to BEL or ESC \.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNNEL_BOX: &str = "2026-11-09T10:00:00Z INF |  https://fake-words-here.trycloudflare.com                  |\r\n";

    #[test]
    fn a_tunnel_line_gives_its_public_url_and_never_the_local_one() {
        let mut finder = Finder::new(Rule::Tunnel);

        let local = finder.feed(b"INF Requesting new quick Tunnel on trycloudflare.com...\r\nINF origin http://localhost:5173\r\n");
        let public = finder.feed(TUNNEL_BOX.as_bytes());

        assert_eq!(local, None);
        assert_eq!(
            public.as_deref(),
            Some("https://fake-words-here.trycloudflare.com")
        );
    }

    /// As cloudflared 2026.7.3 prints it, with a zone before its own domain.
    const ZONED_BOX: &str = "2026-12-28T17:14:00Z INF +--------------------------------------------------------------------------------------------+\r\n2026-12-28T17:14:00Z INF |  Your quick Tunnel has been created! Visit it at (it may take some time to be reachable):  |\r\n2026-12-28T17:14:00Z INF |  https://four-fake-words-here.z1.trycloudflare.com                                         |\r\n";

    #[test]
    fn a_tunnels_name_can_have_more_than_one_part() {
        let zoned = "https://four-fake-words-here.z1.trycloudflare.com";
        assert_eq!(
            Finder::new(Rule::Tunnel)
                .feed(ZONED_BOX.as_bytes())
                .as_deref(),
            Some(zoned)
        );
        for printed in [
            format!("{zoned}:8443"),
            format!("{zoned}/login?next=x#y"),
            format!("see {zoned}."),
        ] {
            assert_eq!(
                find(Rule::Tunnel, &printed).as_deref(),
                Some(zoned),
                "{printed}"
            );
        }
        for printed in [
            "https://.trycloudflare.com",
            "https://.z1.trycloudflare.com",
            "https://a..z1.trycloudflare.com",
            "https://a.z1..trycloudflare.com",
            "https://-a.z1.trycloudflare.com",
            "https://a.z1-.trycloudflare.com",
            "https://a.z_1.trycloudflare.com",
            "https://a.z1.trycloudflare.com.evil.example",
            "https://a.z1.trycloudflare.com@evil.example",
            "https://evil.example/a.z1.trycloudflare.com",
            "https://a.z1.nottrycloudflare.com",
        ] {
            assert_eq!(find(Rule::Tunnel, printed), None, "{printed}");
        }
    }

    #[test]
    fn a_tunnels_address_is_its_name_and_nothing_else() {
        for printed in [
            "https://ok-name.trycloudflare.com/",
            "https://ok-name.trycloudflare.com:8443/login?next=x#y",
            "https://ok-name.trycloudflare.com?x=@evil.example",
        ] {
            assert_eq!(
                find(Rule::Tunnel, printed).as_deref(),
                Some("https://ok-name.trycloudflare.com"),
                "{printed}"
            );
        }
        for printed in [
            "https://ok-name.trycloudflare.com:443@evil.example/login",
            "https://ok-name.trycloudflare.com@evil.example",
            "https://me:pass@ok-name.trycloudflare.com",
            "https://evil.example\\@ok-name.trycloudflare.com",
            "https://ok-name.trycloudflare.com.evil.example",
        ] {
            assert_eq!(find(Rule::Tunnel, printed), None, "{printed}");
        }
    }

    #[test]
    fn local_lines_give_localhost_or_127_with_a_port() {
        assert_eq!(
            find(Rule::Local, "  ➜  Local:   http://localhost:5173/"),
            Some("http://localhost:5173/".into())
        );
        assert_eq!(
            find(
                Rule::Local,
                "INFO: Uvicorn running on http://127.0.0.1:8000 (Press CTRL+C to quit)"
            ),
            Some("http://127.0.0.1:8000/".into())
        );
        assert_eq!(
            find(
                Rule::Local,
                "see http://example.com:80/ and http://localhost/"
            ),
            None
        );
        assert_eq!(find(Rule::Local, "http://localhost:99999999/"), None);
    }

    #[test]
    fn an_address_that_the_console_wraps_is_found_whole_and_never_in_part() {
        for (rule, url) in [
            (
                Rule::Tunnel,
                "https://four-fake-words-here.z1.trycloudflare.com",
            ),
            (Rule::Local, "http://localhost:51173/"),
        ] {
            for at in 1..url.len() {
                let line = format!("{}{}", " ".repeat(120 - at), &url[..at]);
                let rest = &url[at - 1..];
                for jump in ["\r\n\x1b[39;120H", "\x1b[m\r\n\x1b[36m\x1b[39;120H\x1b[1m"] {
                    let mut finder = Finder::new(rule);

                    assert_eq!(finder.feed(line.as_bytes()), None, "{at}");
                    assert_eq!(finder.feed(jump.as_bytes()), None, "{at}");
                    let found = finder.feed(format!("{rest} |\r\n").as_bytes());

                    assert_eq!(found.as_deref(), Some(url), "{at} {jump:?}");
                }
            }
        }
    }

    #[test]
    fn a_full_line_holds_an_address_back_only_while_it_may_go_on() {
        let url = "http://localhost:5173/";
        let ends = format!("{}{url}", "x ".repeat(49));
        assert_eq!(ends.len(), 120);
        let mut finder = Finder::new(Rule::Local);
        assert_eq!(finder.feed(format!("{ends}\r\n").as_bytes()), None);
        assert_eq!(finder.feed(b"ready\r\n").as_deref(), Some(url));

        // Nothing of it can be in the next line here.
        let inside = format!("{url} {}", "x".repeat(97));
        assert_eq!(inside.len(), 120);
        for line in [
            inside,
            format!("{}{url}", "x ".repeat(90)),
            format!("  {url}"),
        ] {
            let found = Finder::new(Rule::Local).feed(format!("{line}\r\n").as_bytes());
            assert_eq!(found.as_deref(), Some(url), "{line}");
        }
    }

    #[test]
    fn a_wide_space_before_an_address_is_no_trouble() {
        for space in ['\u{a0}', '\u{3000}', '\u{2003}'] {
            let line = format!("{}{space}http://localhost:5173/\nready\n", "x".repeat(97));

            let found = Finder::new(Rule::Local).feed(line.as_bytes());

            assert_eq!(
                found.as_deref(),
                Some("http://localhost:5173/"),
                "{space:?}"
            );
        }
    }

    #[test]
    fn an_address_cut_by_the_longest_line_is_not_taken() {
        let line = format!("{}http://localhost:5173/\n", " ".repeat(MOST_LINE - 19));

        assert_eq!(Finder::new(Rule::Local).feed(line.as_bytes()), None);
    }

    #[test]
    fn colour_codes_around_a_url_are_dropped() {
        let line = "\x1b[32m  ➜\x1b[39m  \x1b[1mLocal\x1b[22m:   \x1b[36mhttp://localhost:\x1b[1m5173\x1b[22m/\x1b[39m\n";
        let mut finder = Finder::new(Rule::Local);

        assert_eq!(
            finder.feed(line.as_bytes()).as_deref(),
            Some("http://localhost:5173/")
        );
    }

    #[test]
    fn a_title_escape_is_not_text() {
        assert_eq!(
            strip_escapes("\x1b]0;http://localhost:1/\x07ok \x1b]2;t\x1b\\done"),
            "ok done"
        );
    }

    #[test]
    fn a_url_split_across_chunks_is_still_found_and_only_the_first_counts() {
        let mut finder = Finder::new(Rule::Local);

        assert_eq!(finder.feed(b"ready on http://local"), None);
        assert_eq!(
            finder
                .feed(b"host:3000\nalso http://localhost:4000\n")
                .as_deref(),
            Some("http://localhost:3000/")
        );
        assert_eq!(finder.feed(b"http://localhost:5000\n"), None);
    }

    #[test]
    fn a_new_run_finds_a_new_url() {
        let mut first = Finder::new(Rule::Tunnel);
        first.feed(TUNNEL_BOX.as_bytes());
        let mut restarted = Finder::new(Rule::Tunnel);

        let again = restarted.feed(b"| https://other-fake-name.trycloudflare.com |\n");

        assert_eq!(
            again.as_deref(),
            Some("https://other-fake-name.trycloudflare.com")
        );
    }

    #[test]
    fn the_rule_follows_the_program_not_a_word_inside_an_argument() {
        assert_eq!(
            Rule::for_command("cloudflared tunnel --url http://localhost:5173"),
            Rule::Tunnel
        );
        assert_eq!(
            Rule::for_command(r#""C:\Tools\cloudflared.exe" tunnel --url x"#),
            Rule::Tunnel
        );
        assert_eq!(
            Rule::for_command("& 'C:/nodejs/cloudflared.cmd' tunnel --url x"),
            Rule::Tunnel
        );
        assert_eq!(Rule::for_command("cloudflared.yml.bak"), Rule::Local);
        assert_eq!(Rule::for_command("npm run dev"), Rule::Local);
        assert_eq!(Rule::for_command("echo not-cloudflared-here"), Rule::Local);
    }
}
