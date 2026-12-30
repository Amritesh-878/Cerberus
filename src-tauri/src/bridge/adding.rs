//! Services that chats ask to add, each one held until the user decides. In memory only.

use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Weak};
use std::thread;

use serde::{Deserialize, Serialize};

use crate::bridge::queue::run_of;
use crate::bridge::{Bridge, BridgeError, Core, link};
use crate::saved::TabId;
use crate::services::chat::{Added, Told, Wanted};
use crate::services::store::Draft;

/// One request, waiting in the popup.
pub(super) struct Asked {
    id: u64,
    tab: TabId,
    /// The chat's link, since a tab can hold a newer chat by the time this one's goes.
    token: String,
    /// The chat that asks, where its program names it.
    chat: Option<String>,
    antigravity: bool,
    /// The helper's call, so its cancel finds this entry.
    call: String,
    draft: Draft,
    waiter: SyncSender<Answer>,
    /// The user approved it and it is being saved.
    busy: bool,
    /// The chat left meanwhile, so it goes once the save is over, however that ends.
    left: bool,
}

enum Answer {
    Added(Added),
    /// The call was cancelled while the service that the user had approved was being saved.
    AddedAnyway(Added),
    Rejected,
    Cancelled,
    Closing,
}

#[derive(Default)]
pub(super) struct Asks {
    next_id: u64,
    waiting: Vec<Asked>,
}

/// What the popup shows; it alone is ever sent the command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AskedView {
    pub id: u64,
    pub tab: TabId,
    /// Asked by the tab's Antigravity chat; a shell in the same tab can run Claude Code.
    pub antigravity: bool,
    pub draft: Draft,
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Verdict {
    /// With whatever the user changed.
    Approve {
        draft: Draft,
    },
    Reject,
}

impl Asks {
    pub(super) fn views(&self) -> Vec<AskedView> {
        self.waiting
            .iter()
            .map(|a| AskedView {
                id: a.id,
                tab: a.tab,
                antigravity: a.antigravity,
                draft: a.draft.clone(),
                busy: a.busy,
            })
            .collect()
    }

    fn take(&mut self, is: impl Fn(&Asked) -> bool) -> Option<Asked> {
        let at = self.waiting.iter().position(is)?;
        Some(self.waiting.remove(at))
    }

    /// Whether the call was waiting here.
    pub(super) fn cancel(&mut self, tab: TabId, call: &str) -> bool {
        self.end(|a| a.tab == tab && a.call == call)
    }

    /// The chat's program ended, or its tab closed.
    pub(super) fn closed(&mut self, token: &str) {
        self.end(|a| a.token == token);
    }

    /// The tab shows `now` instead; Antigravity lets the chat before it go on waiting unseen.
    pub(super) fn chat_left(&mut self, tab: TabId, now: Option<&str>) -> bool {
        self.end(|a| {
            let other = |chat: &str| !now.is_some_and(|now| now.eq_ignore_ascii_case(chat));
            a.tab == tab && a.chat.as_deref().is_some_and(other)
        })
    }

    fn end(&mut self, is: impl Fn(&Asked) -> bool) -> bool {
        let Some(asked) = self.waiting.iter_mut().find(|a| is(a)) else {
            return false;
        };
        // Approved already, so what the save comes to is the answer.
        if !asked.busy {
            let _ = asked.waiter.try_send(Answer::Cancelled);
        }
        asked.left = true;
        self.waiting.retain(|a| a.busy || !a.left);
        true
    }

    #[cfg(test)]
    pub(super) fn left(&self) -> bool {
        self.waiting.iter().any(|a| a.left)
    }

    pub(super) fn closing(&mut self) {
        for asked in self.waiting.drain(..) {
            let _ = asked.waiter.try_send(Answer::Closing);
        }
    }
}

/// Asks the user to add a service and waits, as long as it takes, for the decision and then the start.
pub(super) fn ask(
    core: &Arc<Core>,
    (tab, token, chat): (TabId, &str, Option<String>),
    call: String,
    wanted: &Wanted,
    stream: &link::Stream,
) -> Told {
    let not_added = |why: &str| (format!("Not added: {why}"), true);
    let draft = match core.hooks.service_wanted(tab, wanted) {
        Ok(draft) => draft,
        Err(why) => return not_added(&why),
    };
    let (waiter, decided) = sync_channel(1);
    let id = {
        let mut state = core.state();
        let link = state.links.get(token);
        let antigravity = link.is_some_and(|link| link.antigravity);
        let ended = link.is_none_or(|link| {
            link.is_left(chat.as_deref())
                || run_of(&call).is_some_and(|run| link.ended.iter().any(|r| r == run))
        });
        if state.early_cancels.remove(&(tab, call.clone())) || ended {
            return not_added("the call was cancelled.");
        }
        if state.closing {
            return not_added("Cerberus is closing.");
        }
        if state.asks.waiting.iter().any(|a| a.tab == tab) {
            return not_added(
                "the user is still deciding on another service from this tab. Wait for that answer first.",
            );
        }
        state.asks.next_id += 1;
        let id = state.asks.next_id;
        state.asks.waiting.push(Asked {
            id,
            tab,
            token: token.to_owned(),
            chat,
            antigravity,
            call,
            draft: draft.clone(),
            waiter,
            busy: false,
            left: false,
        });
        id
    };
    // After it is in the list, so a helper already gone is found there.
    watch(core, id, stream);
    core.changed();
    match decided.recv() {
        Ok(Answer::Added(added)) => core.hooks.service_added(tab, &draft, &added, false),
        Ok(Answer::AddedAnyway(added)) => core.hooks.service_added(tab, &draft, &added, true),
        Ok(Answer::Rejected) => not_added("the user rejected it."),
        Ok(Answer::Cancelled) => not_added("the call was cancelled."),
        Ok(Answer::Closing) | Err(_) => not_added("Cerberus closed before the user decided."),
    }
}

/// Takes the request away once the program that made the call is gone; without messages nothing else watches it.
fn watch(core: &Arc<Core>, id: u64, stream: &link::Stream) {
    let peer = match link::Peer::of(stream) {
        Ok(peer) => peer,
        Err(e) => {
            eprintln!("bridge: a caller's exit can't be watched: {e}");
            return;
        }
    };
    let core: Weak<Core> = Arc::downgrade(core);
    let started = thread::Builder::new().spawn(move || {
        peer.gone_while(|| {
            let waits = |core: Arc<Core>| core.state().asks.waiting.iter().any(|a| a.id == id);
            core.upgrade().is_some_and(waits)
        });
        if let Some(core) = core.upgrade()
            && core.state().asks.end(|a| a.id == id)
        {
            core.changed();
        }
    });
    if started.is_err() {
        eprintln!("bridge: no thread to watch a caller");
    }
}

impl Bridge {
    /// Acts on the user's choice. A service that can't be added stays in the popup, which says why.
    pub fn decide_service(&self, id: u64, verdict: Verdict) -> Result<(), BridgeError> {
        let core = self.0.as_ref().ok_or(BridgeError::Gone)?;
        let Verdict::Approve { draft } = verdict else {
            let asked = core.state().asks.take(|a| a.id == id && !a.busy);
            let asked = asked.ok_or(BridgeError::Gone)?;
            let _ = asked.waiter.try_send(Answer::Rejected);
            core.changed();
            return Ok(());
        };
        // Marked before it is saved, so a second click approves nothing twice and the popup keeps it.
        let (tab, shown) = {
            let mut state = core.state();
            let waiting = &mut state.asks.waiting;
            let asked = waiting.iter_mut().find(|a| a.id == id && !a.busy);
            let asked = asked.ok_or(BridgeError::Gone)?;
            asked.busy = true;
            (asked.tab, asked.draft.clone())
        };
        core.changed();
        let done = core.hooks.add_service(tab, &shown, &draft);
        let result = {
            let mut state = core.state();
            match done {
                Ok(added) => {
                    if let Some(asked) = state.asks.take(|a| a.id == id) {
                        let answer = if asked.left {
                            Answer::AddedAnyway(added)
                        } else {
                            Answer::Added(added)
                        };
                        let _ = asked.waiter.try_send(answer);
                    }
                    Ok(())
                }
                Err(why) => {
                    if let Some(asked) = state.asks.take(|a| a.id == id && a.left) {
                        let _ = asked.waiter.try_send(Answer::Cancelled);
                    }
                    for asked in state.asks.waiting.iter_mut().filter(|a| a.id == id) {
                        asked.busy = false;
                    }
                    Err(BridgeError::NotAdded(why))
                }
            }
        };
        core.changed();
        result
    }
}
