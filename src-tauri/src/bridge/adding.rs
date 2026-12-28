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
    /// The helper's call, so its cancel finds this entry.
    call: String,
    draft: Draft,
    waiter: SyncSender<Answer>,
}

enum Answer {
    Added(Added),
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
    pub draft: Draft,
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
                draft: a.draft.clone(),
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

    fn end(&mut self, is: impl Fn(&Asked) -> bool) -> bool {
        let ended = self.take(is);
        if let Some(asked) = &ended {
            let _ = asked.waiter.try_send(Answer::Cancelled);
        }
        ended.is_some()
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
    (tab, token): (TabId, &str),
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
        let ended = state.links.get(token).is_none_or(|link| {
            run_of(&call).is_some_and(|run| link.ended.iter().any(|r| r == run))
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
            call,
            draft: draft.clone(),
            waiter,
        });
        id
    };
    // After it is in the list, so a helper already gone is found there.
    watch(core, id, stream);
    core.changed();
    match decided.recv() {
        Ok(Answer::Added(added)) => core.hooks.service_added(tab, &draft, &added),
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
        peer.gone();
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
        // Held until it is added, so a second click finds nothing to approve twice.
        let asked = core.state().asks.take(|a| a.id == id);
        let asked = asked.ok_or(BridgeError::Gone)?;
        let Verdict::Approve { draft } = verdict else {
            let _ = asked.waiter.try_send(Answer::Rejected);
            core.changed();
            return Ok(());
        };
        match core.hooks.add_service(asked.tab, &asked.draft, &draft) {
            Ok(added) => {
                let _ = asked.waiter.try_send(Answer::Added(added));
                core.changed();
                Ok(())
            }
            Err(why) => {
                put_back(core, asked);
                Err(BridgeError::NotAdded(why))
            }
        }
    }
}

/// Unless the chat gave up on it meanwhile.
fn put_back(core: &Core, asked: Asked) {
    let gone = {
        let mut state = core.state();
        let cancelled = state.early_cancels.remove(&(asked.tab, asked.call.clone()));
        if cancelled || state.closing || !state.links.contains_key(&asked.token) {
            Some(asked)
        } else {
            state.asks.waiting.insert(0, asked);
            None
        }
    };
    if let Some(asked) = gone {
        let _ = asked.waiter.try_send(Answer::Cancelled);
    }
    // A snapshot may have gone out without it meanwhile.
    core.changed();
}
