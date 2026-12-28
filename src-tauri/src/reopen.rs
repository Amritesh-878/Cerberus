//! Brings a closed tab's chat, its ended mark and its variables to the new tab opened in its place.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Serialize, Serializer};
use tauri::{AppHandle, Manager};

use crate::blocking::blocking;
use crate::checklist::Checklists;
use crate::findchat::app::open_chats;
use crate::handover::{LAST_LOOK_WAIT, RunningTabs};
use crate::pty::PtyManager;
use crate::saved::{Back, NotBack, Saved, TabId, TypedChat};
use crate::sessions::{ChatId, Cli};

#[derive(Debug, thiserror::Error)]
pub enum ReopenError {
    #[error("its program is still closing, so try again in a moment")]
    StillClosing,
    #[error("the new tab isn't saved, so try again in a moment")]
    NoTab,
    #[error("Cerberus can't save tabs right now")]
    SavingOff,
}

impl From<NotBack> for ReopenError {
    fn from(why: NotBack) -> Self {
        match why {
            NotBack::NoTab => Self::NoTab,
            NotBack::Off => Self::SavingOff,
        }
    }
}

impl Serialize for ReopenError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reopened {
    /// `ended`: the chat had ended, so the tab starts as its shell. `typed`: the page has yet to hear what the tab became.
    Here {
        ended: bool,
        typed: Option<TypedChat>,
    },
    /// Another tab has the chat by now, and nothing was brought anywhere.
    OpenIn { tab: TabId },
}

/// Another tab that has the closed tab's chat.
fn open_in(
    saved: &Saved,
    open: impl FnOnce(Cli) -> HashMap<String, TabId>,
    closed: TabId,
) -> Option<TabId> {
    let ChatId { cli, id } = saved.closed_chat(closed)?;
    open(cli)
        .into_iter()
        .find(|(chat, tab)| *tab != closed && chat.eq_ignore_ascii_case(&id))
        .map(|(_, tab)| tab)
}

/// Whether the closed tab's program has ended and the last look at its chat is over, or a newer chat could still be named.
fn over(
    close: impl FnOnce() -> bool,
    running: &RunningTabs,
    closed: TabId,
    wait: Duration,
) -> bool {
    close() && running.saved_last(closed, wait)
}

fn stop(app: &AppHandle, closed: TabId) -> bool {
    over(
        || app.state::<PtyManager>().close_tab(closed),
        &app.state::<Arc<RunningTabs>>(),
        closed,
        LAST_LOOK_WAIT,
    )
}

/// The tab to go to instead; judged again once `stop` is over, as the closed tab may have gone on to another chat.
fn go_to(
    saved: &Saved,
    stop: impl FnOnce() -> bool,
    open: impl Fn(Cli) -> HashMap<String, TabId>,
    closed: TabId,
) -> Result<Option<TabId>, ReopenError> {
    if open_in(saved, &open, closed).is_none() {
        return Ok(None);
    }
    if !stop() {
        return Err(ReopenError::StillClosing);
    }
    Ok(open_in(saved, &open, closed))
}

/// `stop` ends the closed tab's program and waits for the last look at its chat, which can still name a newer one.
fn bring_back(
    saved: &Saved,
    stop: impl FnOnce() -> bool,
    open: impl FnOnce(Cli) -> HashMap<String, TabId>,
    closed: TabId,
    tab: TabId,
) -> Result<Reopened, ReopenError> {
    if !stop() {
        return Err(ReopenError::StillClosing);
    }
    if let Some(tab) = open_in(saved, open, closed) {
        return Ok(Reopened::OpenIn { tab });
    }
    let Back { ended, typed } = saved.bring_back(closed, tab)?;
    Ok(Reopened::Here { ended, typed })
}

/// The tab that has a closed tab's chat open, so the key can go there and open nothing.
#[tauri::command]
pub async fn closed_tab_open_in(
    app: AppHandle,
    closed: TabId,
) -> Result<Option<TabId>, ReopenError> {
    blocking(move || {
        let open = |cli| open_chats(&app, cli);
        go_to(&app.state::<Saved>(), || stop(&app, closed), open, closed)
    })
    .await
}

/// Gives the saved, not yet started `tab` what the closed one had.
#[tauri::command]
pub async fn tab_bring_back(
    app: AppHandle,
    closed: TabId,
    tab: TabId,
) -> Result<Reopened, ReopenError> {
    blocking(move || {
        let lists = app.state::<Arc<Checklists>>();
        lists.hold(closed);
        let done = bring_back(
            &app.state::<Saved>(),
            || stop(&app, closed),
            |cli| open_chats(&app, cli),
            closed,
            tab,
        );
        let here = matches!(done, Ok(Reopened::Here { .. }));
        lists.came_back(closed, here.then_some(tab));
        done
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testdir::TestDir;
    use crate::saved::tests::{OTHER_SESSION, SESSION, project, tab};
    use crate::saved::{EnvEdit, SavedTree};

    const HERE: Reopened = Reopened::Here {
        ended: false,
        typed: None,
    };

    fn tree(ids: &[TabId]) -> SavedTree {
        SavedTree {
            projects: vec![project(1, "alpha")],
            tabs: ids.iter().map(|id| tab(*id, 1, None, "claude")).collect(),
            next_id: 20,
        }
    }

    /// Tab 3 with a chat and a variable, closed so that it can come back.
    fn closed(dir: &TestDir) -> Saved {
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(tree(&[3, 4])).unwrap();
        saved.set_session(3, Cli::Claude, SESSION);
        let secret = EnvEdit {
            name: "TOKEN".to_owned(),
            value: Some("FAKE-SECRET".to_owned()),
        };
        saved.set_env(3, vec![secret]).unwrap();
        saved.save_keeping(tree(&[4]), &[3]).unwrap();
        saved
    }

    fn nowhere(_: Cli) -> HashMap<String, TabId> {
        HashMap::new()
    }

    #[test]
    fn the_new_tab_has_the_closed_ones_chat_mark_and_variables() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();

        let done = bring_back(&saved, || true, nowhere, 3, 9).unwrap();

        assert_eq!(done, HERE);
        assert_eq!(saved.session_of(9, Cli::Claude).as_deref(), Some(SESSION));
        assert_eq!(saved.env_of(9)[0].value, "FAKE-SECRET");
        assert!(saved.closed_chat(3).is_none(), "once only");
        saved.flush();
        drop(saved);
        let again = Saved::open(&dir.path().join("tree.db"), |_| {});
        assert_eq!(again.session_of(9, Cli::Claude).as_deref(), Some(SESSION));
    }

    #[test]
    fn an_ended_chat_comes_back_ended() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(tree(&[3])).unwrap();
        saved.set_session(3, Cli::Claude, SESSION);
        saved.set_ended(3, true);
        saved.save_keeping(tree(&[]), &[3]).unwrap();
        saved.save_keeping(tree(&[9]), &[3]).unwrap();

        let done = bring_back(&saved, || true, nowhere, 3, 9).unwrap();

        assert_eq!(
            done,
            Reopened::Here {
                ended: true,
                typed: None,
            }
        );
        assert!(saved.is_ended(9));
    }

    #[test]
    fn a_chat_named_while_the_program_ends_is_the_one_that_comes_back() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();
        let last_look = || {
            saved.set_session(3, Cli::Claude, OTHER_SESSION);
            true
        };

        bring_back(&saved, last_look, nowhere, 3, 9).unwrap();

        let chat = saved.session_of(9, Cli::Claude);
        assert_eq!(chat.as_deref(), Some(OTHER_SESSION));
    }

    /// Tab 3 as a shell in `cwd`, closed as the page last knew it.
    fn shell(cwd: &str) -> SavedTree {
        let mut tree = tree(&[3]);
        tree.tabs[0].program = "powershell".to_owned();
        tree.tabs[0].cwd = Some(cwd.to_owned());
        tree
    }

    /// The same shell under its new id.
    fn again(cwd: &str) -> SavedTree {
        let mut tree = shell(cwd);
        tree.tabs[0].id = 9;
        tree
    }

    #[test]
    fn a_chat_typed_in_a_shell_comes_back_as_the_tabs_own_before_or_after_the_close() {
        for (cli, seen_late) in [(Cli::Claude, true), (Cli::Claude, false), (Cli::Agy, true)] {
            let dir = TestDir::new();
            let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
            let folder = dir.path().join("work").to_string_lossy().into_owned();
            saved.save(shell("C:/shell")).unwrap();
            let type_it = || saved.keep_typed(3, ChatId::new(cli, SESSION), Some(&folder));
            if !seen_late {
                type_it();
            }
            saved.save_keeping(tree(&[]), &[3]).unwrap();
            // The page never heard of the chat, so it opens the shell it knew.
            saved.save_keeping(again("C:/shell"), &[3]).unwrap();
            let last_look = || {
                if seen_late {
                    type_it();
                }
                true
            };

            let done = bring_back(&saved, last_look, nowhere, 3, 9).unwrap();

            let typed = Some(TypedChat {
                cli,
                cwd: Some(folder.clone()),
            });
            assert_eq!(
                done,
                Reopened::Here {
                    ended: false,
                    typed
                }
            );
            assert_eq!(saved.session_of(9, cli).as_deref(), Some(SESSION));
            // A save the page sent before it heard changes neither.
            saved.save_keeping(again("C:/shell"), &[]).unwrap();
            let tab = saved.tab(9).unwrap();
            assert_eq!(tab.program, cli.name());
            assert_eq!(tab.cwd, Some(folder));
        }
    }

    #[test]
    fn a_new_chat_typed_in_an_ended_ones_shell_is_the_one_that_comes_back() {
        let dir = TestDir::new();
        let saved = Saved::open(&dir.path().join("tree.db"), |_| {});
        saved.save(tree(&[3])).unwrap();
        saved.set_session(3, Cli::Claude, SESSION);
        saved.set_ended(3, true);
        saved.save_keeping(tree(&[]), &[3]).unwrap();
        saved.save_keeping(tree(&[9]), &[3]).unwrap();
        let last_look = || {
            saved.keep_typed(3, ChatId::new(Cli::Claude, OTHER_SESSION), None);
            true
        };

        let done = bring_back(&saved, last_look, nowhere, 3, 9).unwrap();

        assert_eq!(done, HERE);
        assert!(!saved.is_ended(9));
        let chat = saved.session_of(9, Cli::Claude);
        assert_eq!(chat.as_deref(), Some(OTHER_SESSION));
    }

    #[test]
    fn a_program_that_will_not_end_keeps_the_closed_tab_for_another_try() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();

        let stuck = bring_back(&saved, || false, nowhere, 3, 9);

        assert!(matches!(stuck, Err(ReopenError::StillClosing)));
        assert!(saved.session_of(9, Cli::Claude).is_none());
        assert!(saved.closed_chat(3).is_some());
    }

    #[test]
    fn a_last_look_that_is_not_over_counts_as_still_closing() {
        let running = RunningTabs::default();
        let soon = Duration::from_millis(20);
        assert!(over(|| true, &running, 3, soon));
        assert!(!over(|| false, &running, 3, soon));

        running.started(3);

        assert!(!over(|| true, &running, 3, soon));
    }

    #[test]
    fn a_new_tab_that_never_got_here_or_saving_off_leaves_the_closed_one_whole() {
        let dir = TestDir::new();
        let saved = closed(&dir);

        let lost = bring_back(&saved, || true, nowhere, 3, 9);

        assert!(matches!(lost, Err(ReopenError::NoTab)));
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();
        bring_back(&saved, || true, nowhere, 3, 9).unwrap();
        assert_eq!(saved.session_of(9, Cli::Claude).as_deref(), Some(SESSION));
        assert_eq!(saved.env_of(9)[0].value, "FAKE-SECRET");

        // Another copy holds the file, so this one saves nothing.
        let off = Saved::open(&dir.path().join("tree.db"), |_| {});
        let refused = bring_back(&off, || true, nowhere, 3, 9);
        assert!(matches!(refused, Err(ReopenError::SavingOff)));
    }

    #[test]
    fn the_key_goes_to_another_tab_only_for_the_closed_ones_last_chat() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.set_session(4, Cli::Claude, SESSION);
        let open = |cli| saved.open_sessions(cli);

        assert_eq!(go_to(&saved, || true, open, 3).unwrap(), Some(4));
        let stuck = go_to(&saved, || false, open, 3);
        assert!(matches!(stuck, Err(ReopenError::StillClosing)));
        let went_on = || {
            saved.set_session(3, Cli::Claude, OTHER_SESSION);
            true
        };
        assert_eq!(go_to(&saved, went_on, open, 3).unwrap(), None);
        let unasked = || panic!("nothing has the chat, so nothing is waited for");
        assert_eq!(go_to(&saved, unasked, open, 3).unwrap(), None);
    }

    #[test]
    fn a_chat_open_in_another_tab_is_never_opened_twice() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.set_session(4, Cli::Claude, &SESSION.to_ascii_uppercase());
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();
        let open = |cli| saved.open_sessions(cli);
        assert_eq!(open_in(&saved, open, 3), Some(4));

        let done = bring_back(&saved, || true, open, 3, 9).unwrap();

        assert_eq!(done, Reopened::OpenIn { tab: 4 });
        assert!(saved.session_of(9, Cli::Claude).is_none());
        // Its own program, still closing, is no other tab.
        let itself = |_| HashMap::from([(SESSION.to_owned(), 3)]);
        assert_eq!(open_in(&saved, itself, 3), None);
    }

    #[test]
    fn a_new_tab_closed_meanwhile_can_come_back_with_the_chat() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.save_keeping(tree(&[4, 9]), &[3]).unwrap();
        saved.save_keeping(tree(&[4]), &[3, 9]).unwrap();

        bring_back(&saved, || true, nowhere, 3, 9).unwrap();

        assert_eq!(saved.closed_chat(9).unwrap().id, SESSION);
    }

    #[test]
    fn what_a_closed_tab_had_is_only_in_memory_and_only_while_it_can_come_back() {
        let dir = TestDir::new();
        let saved = closed(&dir);
        saved.flush();
        let bytes = std::fs::read(dir.path().join("tree.db")).unwrap();
        for text in ["FAKE-SECRET", SESSION] {
            let found = bytes.windows(text.len()).any(|b| b == text.as_bytes());
            assert!(!found, "{text}");
        }

        saved.save_keeping(tree(&[4]), &[]).unwrap();

        assert!(saved.closed_chat(3).is_none());
    }
}
