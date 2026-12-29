//! One chat's notes: plain text that the user and the chat keep, given to the chat again once it may have lost them.

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::hidden::prose;

/// In characters, not bytes.
pub const MOST_NOTES: usize = 4_000;

/// It never prints in a debug line, a panic or an error.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Notes(String);

impl fmt::Debug for Notes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<text>")
    }
}

impl Notes {
    /// The text without what a reader can't see, or how long it is when that is too much.
    pub fn clean(raw: &str) -> Result<Self, usize> {
        let notes = Self(prose(raw));
        match notes.0.chars().count() {
            n if n > MOST_NOTES => Err(n),
            _ => Ok(notes),
        }
    }

    /// Saved text as it is cleaned now. Never refused, since a stricter rule must not lose what an older one let in.
    pub fn restored(saved: &str) -> Self {
        Self(prose(saved))
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Names this exact text, so a change made on other words is told apart, also after a restart.
    pub fn version(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.0.hash(&mut hasher);
        format!("{:08x}", hasher.finish() & 0xffff_ffff)
    }

    /// `more` below these, when both fit.
    pub fn joined(&self, more: &Self) -> Option<Self> {
        if self.is_empty() {
            return Some(more.clone());
        }
        if more.is_empty() {
            return Some(self.clone());
        }
        Self::clean(&format!("{}\n\n{}", self.0.trim_end(), more.0)).ok()
    }
}

/// What `update_notes` was called with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewrite {
    pub text: String,
    /// The version it was made on; may be left out while there are none.
    pub version: Option<String>,
    /// The chat it comes from, when its helper can tell.
    #[serde(default)]
    pub session: Option<String>,
}

impl fmt::Debug for Rewrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<notes>")
    }
}

/// When Claude Code asks whether there is something for the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Moment {
    /// The chat starts or is resumed.
    Start,
    /// The chat was compacted, so what it was given before is gone.
    Compacted,
    /// The user sends a message, or in Antigravity the model is about to be called.
    Message,
    /// The chat is about to be compacted, so what it was given goes.
    Compacting,
}

/// What a tab's helper asks about the notes; which tab is known by its token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "camelCase")]
pub enum NotesAsk {
    Read,
    Rewrite {
        #[serde(flatten)]
        rewrite: Rewrite,
    },
    /// What the chat `session` should be given without asking; an empty answer is nothing.
    Due {
        session: String,
        moment: Moment,
    },
}

/// What the chat is given without asking for it.
pub fn given(notes: &Notes, changed: bool) -> String {
    let what = if changed {
        "The user changed this chat's session notes in Cerberus. This is all of them now, in place of earlier ones."
    } else {
        "This chat's session notes, which the user keeps beside it in Cerberus. They hold until they are changed."
    };
    format!("{what} Version {}.\n{}", notes.version(), notes.as_str())
}

/// What it is told once, after the user took away notes it was given.
pub const EMPTIED: &str = "The user emptied this chat's session notes in Cerberus. There are none now, and the earlier ones no longer hold.";

/// Why a rewrite didn't happen in the moment between a `/resume` and the tab being seen on that chat.
pub const OTHER_CHAT: &str =
    "Nothing was changed: this tab has just gone on to another chat. Try again in a moment.";

pub fn read(notes: &Notes) -> String {
    if notes.is_empty() {
        return "This chat has no notes yet.".to_owned();
    }
    format!(
        "Version {}. The notes:\n{}",
        notes.version(),
        notes.as_str()
    )
}

pub fn written(notes: &Notes) -> String {
    if notes.is_empty() {
        return "Done. The notes are empty now.".to_owned();
    }
    format!("Done. The notes are version {} now.", notes.version())
}

/// Why a rewrite didn't happen, with the words it would have lost.
pub fn outdated(notes: &Notes) -> String {
    if notes.is_empty() {
        return "Nothing was changed: the notes you started from are gone, and this chat has none now. Write only what the user still wants kept, without a version.".to_owned();
    }
    format!(
        "Nothing was changed: the notes are not the ones you started from, so writing yours would lose words. Put your change into this text and send it with this version.\n{}",
        read(notes)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_names_the_text_and_never_shows_it() {
        let notes = Notes::clean("- cents\u{200B} everywhere\r\n- FAKE-SECRET").unwrap();

        assert_eq!(notes.as_str(), "- cents everywhere\n- FAKE-SECRET");
        assert_eq!(notes.version(), Notes::restored(notes.as_str()).version());
        assert_ne!(notes.version(), Notes::default().version());
        assert_eq!(notes.version().len(), 8);
        assert!(!format!("{notes:?}").contains("FAKE"));
    }

    #[test]
    fn too_long_is_refused_when_written_and_kept_when_read_back() {
        let long = "\u{fc}".repeat(MOST_NOTES + 1);

        assert_eq!(Notes::clean(&long), Err(MOST_NOTES + 1));
        assert_eq!(Notes::restored(&long).as_str(), long);
        assert!(Notes::clean(&long[2..]).is_ok());
    }

    #[test]
    fn two_notes_join_only_when_both_fit() {
        let notes = |text: &str| Notes::clean(text).unwrap();

        let joined = notes("one\n").joined(&notes("two")).unwrap();
        assert_eq!(joined.as_str(), "one\n\ntwo");
        assert_eq!(notes(" ").joined(&notes("two")), Some(notes("two")));
        assert_eq!(notes("one").joined(&notes("\n")), Some(notes("one")));
        let half = notes(&"x".repeat(MOST_NOTES / 2));
        assert_eq!(half.joined(&half), None);
    }
}
