//! What a chat still has to hear of its messages. It goes along with a tool's result, and is kept until a helper says that it handed that on.

use std::io;
use std::time::Duration;

use crate::bridge::serve::{Caller, write_line};
use crate::bridge::wire::{Answer, MOST_LINE, Outcome, Reply, TOOK};
use crate::bridge::{Core, State, link};
use crate::live::agy_notes::HOOK_WAIT_S;
use crate::saved::TabId;

/// How long a helper has to say that it handed something on: longer than Antigravity waits for its hook, so what comes back after that surely never arrived.
const TOOK_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(6_000)
} else {
    Duration::from_secs(HOOK_WAIT_S as u64 + 2)
};

/// The most one answer brings, as JSON, so that its line stays well under the pipe's limit; the rest comes with the next call.
const MOST_NEWS: usize = MOST_LINE as usize / 2;

/// The chat that wrote a message: its tab, and its id where that is known.
pub(super) type Writer = (TabId, Option<String>);

/// How a send ended.
pub(super) struct Sent {
    pub outcome: Outcome,
    /// Who wrote it and to whom, once the user has seen it.
    pub decided: Option<(Writer, String)>,
}

impl From<Outcome> for Sent {
    fn from(outcome: Outcome) -> Self {
        Self {
            outcome,
            decided: None,
        }
    }
}

pub(super) fn same_chat(one: Option<&str>, other: Option<&str>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => one.eq_ignore_ascii_case(other),
        (one, other) => one == other,
    }
}

/// How a message ended, for a chat that did not hear it as the result of its own call.
pub(super) fn earlier(to: &str, outcome: &Outcome, answer: Answer) -> String {
    let (said, _) = outcome.tool_text(answer);
    format!("Your earlier message to {to}: {said}")
}

/// Whether the helper says that it handed on what it was just given.
pub(super) fn took(stream: &link::Stream) -> bool {
    link::hears(stream, TOOK, TOOK_WAIT)
}

impl State {
    /// Keeps a word for the chat that wrote the message, while its tab is on it.
    pub(super) fn keep_news(&mut self, (tab, chat): &Writer, news: String) {
        for link in self.links.values_mut().filter(|l| l.tab == *tab) {
            if same_chat(link.shows.as_deref(), chat.as_deref()) {
                link.news.push(news.clone());
            }
        }
    }

    /// Takes out what the chat that asks is to hear now, and whose it is.
    pub(super) fn take_news(&mut self, by: Caller) -> (Writer, Vec<String>) {
        // Any program its chat started could ask, so without a name it takes nothing away. The chat is compared here again, as the tab can go on while the ask is on its way.
        let of = self.links.get_mut(by.token);
        let Some(link) =
            of.filter(|l| !l.antigravity || (by.chat.is_some() && !l.is_left(by.chat)))
        else {
            return ((0, None), Vec::new());
        };
        let mut size = 0;
        let fits = link.news.iter().take_while(|word| {
            size += serde_json::to_string(word).map_or(0, |json| json.len());
            size <= MOST_NEWS
        });
        // One alone always fits a line.
        let most = fits.count().max(1).min(link.news.len());
        let news = link.news.drain(..most).collect();
        ((link.tab, link.shows.clone()), news)
    }
}

/// Answers `AskKind::News`.
pub(super) fn answer(core: &Core, by: Caller, stream: &link::Stream) -> io::Result<()> {
    let (writer, news) = core.state().take_news(by);
    let told = write_line(
        stream,
        &Reply::Told {
            text: news.join("\n"),
            error: false,
        },
    );
    if news.is_empty() {
        told?;
        return link::finish(stream);
    }
    if !took(stream) {
        let mut state = core.state();
        for word in news {
            state.keep_news(&writer, word);
        }
    }
    told
}

/// Answers a send. How it ended becomes news if the chat gave up its call meanwhile.
pub(super) fn sent(
    core: &Core,
    stream: &link::Stream,
    sent: Sent,
    answer: Answer,
) -> io::Result<()> {
    let Sent { outcome, decided } = sent;
    // Of one that still waits the end is told anyway.
    let ended = !matches!(outcome, Outcome::Waiting { .. } | Outcome::Cancelled);
    let news = decided
        .filter(|_| ended)
        .map(|(writer, to)| (writer, earlier(&to, &outcome, answer)));
    let told = write_line(stream, &Reply::Outcome { outcome, answer });
    let Some((writer, news)) = news else {
        told?;
        return link::finish(stream);
    };
    if !took(stream) {
        core.state().keep_news(&writer, news);
    }
    told
}
