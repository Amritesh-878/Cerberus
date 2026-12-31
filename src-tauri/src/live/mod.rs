//! Live cards: each Claude tab's status line reports context and limits to the app over a pipe.

pub mod agy;
pub mod agy_notes;
pub mod agy_work;
pub mod event;
pub mod files;
pub mod helper;
mod hooks;
mod meters;
mod notes;
#[cfg(test)]
mod replay;
pub mod settings;
#[cfg(test)]
pub(crate) mod tests;
mod work;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::accounts::{AccountId, KeptAgyUsage, KeptUsage};
use crate::bridge::link;
use crate::live::agy_work::Said;
use crate::live::event::{Event, Line, MOST_LINE, PIPE_VAR, Status, TOKEN_VAR, Tasks};
use crate::live::meters::{AGY, LastReply, Meters, Warner, agy_kept, agy_restored, worth_keeping};
pub use crate::live::meters::{DEFAULT_WARN_AT, Meter, Pool, Warning};
pub use crate::live::settings::Shell;
use crate::live::work::{Output, Running, Work};
use crate::saved::TabId;

// A status line runs a few times a minute per tab; more at once than this is not Cerberus.
const MOST_CONNECTIONS: usize = 64;

/// What the live cards need from the rest of the app.
pub trait Sink: Send + Sync + 'static {
    /// Every account a chat could move to, in the app's order.
    fn accounts(&self) -> Vec<AccountId>;
    fn warn_at(&self) -> u8;
    fn changed(&self, view: View);
    /// Once per account per 5-hour window, for the desktop notification.
    fn warned(&self, warning: Warning);
    /// The limits the last run kept, shown until new reports replace them.
    fn restored(&self) -> Vec<KeptUsage> {
        Vec::new()
    }
    /// The latest limits changed; called outside the state lock.
    fn keep(&self, _usage: Vec<KeptUsage>) {}
    /// Once per 5-hour window of Antigravity's, for the desktop notification.
    fn agy_warned(&self, _warning: Warning) {}
    fn restored_agy(&self) -> Option<KeptAgyUsage> {
        None
    }
    /// False when it could not be saved, so the next report tries again.
    fn keep_agy(&self, _usage: KeptAgyUsage) -> bool {
        true
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabLive {
    pub tab: TabId,
    /// `None` in an Antigravity tab.
    pub account: Option<AccountId>,
    /// A Claude chat's own name, for the tab's; chat text, so it is held in memory only.
    pub chat_name: Option<String>,
    /// Share in use, 0 to 100, as Claude Code gives it; `None` until the first reply.
    pub context: Option<f64>,
    /// Tokens in the context window, which the next reply rereads once the cache has expired.
    pub context_tokens: Option<u64>,
    /// Unix seconds when the prompt cache expires; `None` while Claude Code hasn't said.
    pub cache_expires_at: Option<u64>,
    pub model: Option<String>,
    /// His own status line runs where Cerberus cannot wrap it, so this tab reports no context.
    pub kept_theirs: bool,
    /// An Antigravity tab whose `agy` runs without Cerberus's hooks, so nothing tells its files.
    pub untold: bool,
    /// Files the chat wrote, newest first.
    pub outputs: Vec<Output>,
    /// Background shells and subagents still running, oldest first.
    pub tasks: Vec<Running>,
    /// The last finished ones, newest first.
    pub done: Vec<Running>,
    pub finished: u32,
}

/// Everything the live cards show, ready to draw.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub tabs: Vec<TabLive>,
    /// Only accounts that reported; any other is unknown.
    pub meters: Vec<Meter>,
    /// Every account's use of each window, for one bar per window.
    pub pool: Pool,
    pub warnings: Vec<Warning>,
    /// Antigravity's own two windows, one segment each, read or not.
    pub agy: Pool,
    pub agy_warning: Option<Warning>,
}

/// What a tab's `claude` or `agy` is started with so its status line can report.
pub struct Ticket {
    pub token: String,
    pub env: Vec<(&'static str, OsString)>,
    /// `--settings=<file>`, or `None` when his status line has to run alone.
    pub arg: Option<String>,
}

struct Link {
    tab: TabId,
    /// The account a `claude` reports for; an Antigravity tab has none.
    account: Option<AccountId>,
    agy: Option<HearAgy>,
    /// Live cards are on, so its context and limits show too.
    cards: bool,
}

/// Hears each status line and hook of the `agy` in a tab, and says whether it is about the chat shown there now.
pub type HearAgy = Arc<dyn Fn(agy::Word<'_>) -> bool + Send + Sync>;

/// The chat a tab's reports come from, and how new they are: helpers run side by side, so an older one can arrive last.
#[derive(Default)]
struct Heard {
    session: Option<String>,
    /// The newest status line's time, in Unix milliseconds.
    status_at: u64,
    /// The kept reply's.
    reply_at: u64,
    /// When the tab's last chat gave way to this one, so its late reply is not taken for this one's.
    chat_since: u64,
}

impl Heard {
    /// Whether `status` is from another chat than the last one, as after `/clear`.
    fn is_new_chat(&mut self, status: &Status) -> bool {
        let Some(session) = &status.session else {
            return false;
        };
        if self.session.as_ref() == Some(session) {
            return false;
        }
        let had = self.session.replace(session.clone()).is_some();
        if had {
            self.chat_since = status.at;
        }
        had
    }

    /// Nothing reported before now belongs to a chat started after it.
    fn ended(now: u64) -> Self {
        Self {
            session: None,
            status_at: now,
            reply_at: now,
            chat_since: now,
        }
    }
}

/// What a turn ended with, for another tab's `read_tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedReply {
    pub text: String,
    /// The chat that gave it, where its Claude Code says so.
    pub chat: Option<String>,
    /// When its turn ended, in Unix milliseconds.
    pub at: u64,
}

/// A chat's name, kept with the chat it names so no other chat ever shows it.
struct Named {
    session: String,
    name: String,
}

impl TabLive {
    /// Empties what belonged to the last chat, until the next one reports.
    fn forget_chat(&mut self) {
        self.chat_name = None;
        self.context = None;
        self.context_tokens = None;
        self.cache_expires_at = None;
    }
}

#[derive(Default)]
struct State {
    links: HashMap<String, Link>,
    tabs: BTreeMap<TabId, TabLive>,
    /// Kept across the tab's restarts, since a resumed chat is the same session.
    work: HashMap<TabId, (PathBuf, Work)>,
    /// Each tab's last finished reply, only from tabs with messages on, in memory only.
    replies: HashMap<TabId, FinishedReply>,
    heard: HashMap<TabId, Heard>,
    /// Kept across the tab's restarts, so a chat that moves accounts keeps its name until it reports again.
    names: HashMap<TabId, Named>,
    /// The chat each starting tab resumes, until its program is registered.
    resuming: HashMap<TabId, String>,
    meters: Meters,
    /// Per tab, from its running `claude`.
    last_reply: HashMap<TabId, LastReply>,
    /// What the profiles file was last given, so a tick that only moves the report time skips the write.
    written: Vec<KeptUsage>,
    warner: Warner,
    agy: Meters,
    agy_written: Vec<KeptUsage>,
    agy_warner: Warner,
}

impl State {
    fn starts_work(&mut self, tab: TabId, cwd: &Path) {
        let new = || (cwd.to_path_buf(), Work::default());
        let (folder, work) = self.work.entry(tab).or_insert_with(new);
        *folder = cwd.to_path_buf();
        // A restart can register before the old exit lands, and that exit then finds no link to end its tasks.
        work.ended(now_ms());
    }

    /// The tab's chat name after a report; one with no name says nothing new about the same chat.
    fn named(&mut self, tab: TabId, status: &Status) -> Option<String> {
        let Some(session) = &status.session else {
            return self.names.get(&tab).map(|n| n.name.clone());
        };
        if let Some(name) = &status.name {
            let named = Named {
                session: session.clone(),
                name: name.clone(),
            };
            self.names.insert(tab, named);
        }
        self.keep_name(tab, Some(session))
    }

    /// Drops the tab's kept name unless it is `chat`'s.
    fn keep_name(&mut self, tab: TabId, chat: Option<&str>) -> Option<String> {
        let named = self.names.get(&tab)?;
        if chat != Some(named.session.as_str()) {
            self.names.remove(&tab);
            return None;
        }
        Some(named.name.clone())
    }
}

struct Core {
    name: String,
    dir: PathBuf,
    helper: PathBuf,
    shell: Shell,
    sink: Box<dyn Sink>,
    state: Mutex<State>,
    /// Held while an `agy` report is heard, so none is still on its way once `closed` returns.
    hearing: Mutex<()>,
    /// The view the page has, held while the next is made and sent, so an older one never lands on a newer.
    sent: Mutex<Option<View>>,
    /// Held over each save of Antigravity's limits, so an older one never lands on a newer.
    saving: Mutex<()>,
}

/// Off when the helper or the pipe is missing; every tab then starts as it did before.
#[derive(Clone, Default)]
pub struct Live {
    core: Option<Arc<Core>>,
}

impl Live {
    pub fn off() -> Self {
        Self::default()
    }

    /// Listens on a new pipe; `dir` holds the per-tab settings files.
    pub fn start(dir: &Path, helper: PathBuf, shell: Shell, sink: impl Sink) -> io::Result<Self> {
        let restored = sink.restored();
        let restored_agy = agy_restored(sink.restored_agy());
        let core = Arc::new(Core {
            name: link::new_name()?,
            dir: dir.join("live"),
            helper,
            shell,
            state: Mutex::new(State {
                meters: Meters::restored(&restored, now_ms()),
                written: restored,
                agy: Meters::restored(&restored_agy, now_ms()),
                agy_written: restored_agy,
                ..State::default()
            }),
            sink: Box::new(sink),
            hearing: Mutex::default(),
            sent: Mutex::default(),
            saving: Mutex::default(),
        });
        listen(&core)?;
        Ok(Self { core: Some(core) })
    }

    /// The tab's next program is about to start, on `chat` when it resumes one; any other chat's name goes.
    pub fn starting(&self, tab: TabId, chat: Option<&str>) {
        if let Some(core) = &self.core {
            let mut state = core.state();
            state.keep_name(tab, chat);
            match chat {
                Some(chat) => state.resuming.insert(tab, chat.to_owned()),
                None => state.resuming.remove(&tab),
            };
        }
    }

    /// Readies a tab's `claude`; `None` when live cards are off or its settings file can't be written.
    pub fn register(
        &self,
        tab: TabId,
        account: AccountId,
        cwd: &Path,
        config_dir: &Path,
    ) -> Option<Ticket> {
        let theirs = settings::their_line(&settings::their_files(cwd, config_dir));
        self.ready(tab, account, cwd, theirs)
    }

    /// The same for a shell tab, whose `claude` can start in any folder. So the status line of the project the shell
    /// opened in is left out, or it would run in another project, which the user may trust while not trusting this one.
    pub fn register_shell(
        &self,
        tab: TabId,
        account: AccountId,
        cwd: &Path,
        config_dir: &Path,
    ) -> Option<Ticket> {
        let theirs = settings::their_line(&[settings::account_file(config_dir)]);
        self.ready(tab, account, cwd, theirs)
    }

    fn ready(
        &self,
        tab: TabId,
        account: AccountId,
        cwd: &Path,
        theirs: Option<settings::TheirLine>,
    ) -> Option<Ticket> {
        let core = self.core.as_ref()?;
        let token = link::random_hex(16).ok()?;
        let command = settings::command(
            &core.helper,
            core.shell,
            theirs.as_ref().and_then(|t| t.command.as_deref()),
        );
        let hook = settings::hook_command(&core.helper, core.shell);
        let file = core.dir.join(format!("tab-{tab}.json"));
        let mut written = settings::settings(command.as_deref(), &hook, theirs.as_ref());
        if let Some(hooks) = written["hooks"].as_object_mut() {
            notes::add(hooks, &core.helper, core.shell);
        }
        if let Err(e) = settings::write(&file, &written) {
            eprintln!("live: could not write tab {tab}'s settings: {e}");
            return None;
        }
        let arg = Some(format!("--settings={}", file.display()));
        // The last program's line still being heard must not land on this one's card.
        let _heard = core.heard();
        {
            let mut state = core.state();
            state.links.retain(|_, l| l.tab != tab);
            state.last_reply.remove(&tab);
            state.heard.remove(&tab);
            state.links.insert(
                token.clone(),
                Link {
                    tab,
                    account: Some(account),
                    agy: None,
                    cards: true,
                },
            );
            state.starts_work(tab, cwd);
            // Checked again now the old link is gone, since its last line can bring the old chat's name back.
            let resuming = state.resuming.remove(&tab);
            let chat_name = state.keep_name(tab, resuming.as_deref());
            state.tabs.insert(
                tab,
                TabLive {
                    tab,
                    account: Some(account),
                    chat_name,
                    kept_theirs: command.is_none(),
                    ..TabLive::default()
                },
            );
        }
        core.changed();
        Some(core.ticket(token, arg))
    }

    /// Links a tab with no Claude account, which only an `agy` in it then reports through.
    /// Without `cards` it only follows the chat.
    pub fn register_agy(
        &self,
        tab: TabId,
        cwd: &Path,
        hear: HearAgy,
        cards: bool,
    ) -> Option<Ticket> {
        let core = self.core.as_ref()?;
        let token = link::random_hex(16).ok()?;
        let _heard = core.heard();
        {
            let mut state = core.state();
            state.links.retain(|_, l| l.tab != tab);
            state.last_reply.remove(&tab);
            let link = Link {
                tab,
                account: None,
                agy: Some(hear),
                cards,
            };
            state.links.insert(token.clone(), link);
            if cards {
                let empty = TabLive {
                    tab,
                    ..TabLive::default()
                };
                state.tabs.insert(tab, empty);
                state.starts_work(tab, cwd);
            }
        }
        core.changed();
        Some(core.ticket(token, None))
    }

    /// The tab's `agy` was started without the hooks that tell its files and tasks.
    pub fn untold(&self, token: &str) {
        let Some(core) = &self.core else { return };
        {
            let mut state = core.state();
            let Some(tab) = state.links.get(token).map(|link| link.tab) else {
                return;
            };
            if let Some(shown) = state.tabs.get_mut(&tab) {
                shown.untold = true;
            }
        }
        core.changed();
    }

    /// Lets an `agy` typed in a linked shell tab report through the tab's own link.
    pub fn hear_agy(&self, token: &str, hear: HearAgy) {
        if let Some(core) = &self.core
            && let Some(link) = core.state().links.get_mut(token)
        {
            link.agy = Some(hear);
        }
    }

    /// `--settings=<file>` for a `claude` with live cards off, which still gets its notes.
    pub fn notes_arg(&self) -> Option<String> {
        let core = self.core.as_ref()?;
        let file = core.dir.join("notes.json");
        match settings::write(&file, &settings::notes_only(&core.helper, core.shell)) {
            Ok(()) => Some(format!("--settings={}", file.display())),
            Err(e) => {
                eprintln!("live: could not write the settings for notes: {e}");
                None
            }
        }
    }

    /// The folder an `agy` is started with to get its chat's notes; `None` when it can't be written.
    pub fn agy_folder(&self, mcp: &Path) -> Option<PathBuf> {
        let core = self.core.as_ref()?;
        let folder = core.dir.join("antigravity");
        match agy_notes::prepare(&folder, &core.helper, mcp) {
            Ok(folder) => Some(folder),
            Err(e) => {
                eprintln!("live: could not write Antigravity's folder: {e}");
                None
            }
        }
    }

    /// The settings file every `agy` is started with; `None` when live links are off or it can't be written.
    pub fn agy_settings(&self) -> Option<PathBuf> {
        let core = self.core.as_ref()?;
        let file = core.dir.join("agy.json");
        match settings::write(&file, &agy::settings(&core.helper)) {
            Ok(()) => Some(file),
            Err(e) => {
                eprintln!("live: could not write Antigravity's settings: {e}");
                None
            }
        }
    }

    /// The tab's `claude` ended; its card empties, while its account's meters stay.
    pub fn closed(&self, token: &str) {
        let Some(core) = &self.core else { return };
        {
            let _heard = core.heard();
            let mut state = core.state();
            let Some(link) = state.links.remove(token) else {
                return;
            };
            state.tabs.remove(&link.tab);
            state.replies.remove(&link.tab);
            state.last_reply.remove(&link.tab);
            state.heard.remove(&link.tab);
            // Its tasks ended with its `claude`.
            if let Some((_, work)) = state.work.get_mut(&link.tab) {
                work.ended(now_ms());
            }
        }
        core.changed();
    }

    /// A chat started in a shell tab ended while the shell runs on, so its tasks and numbers end with it.
    pub fn chat_ended(&self, tab: TabId) {
        let Some(core) = &self.core else { return };
        // A line of the last `agy` still being heard is shown first, so this empties what it wrote.
        let _heard = core.heard();
        {
            let mut state = core.state();
            let now = now_ms();
            state.last_reply.remove(&tab);
            state.replies.remove(&tab);
            state.names.remove(&tab);
            state.heard.insert(tab, Heard::ended(now));
            if let Some(shown) = state.tabs.get_mut(&tab) {
                shown.forget_chat();
                shown.model = None;
            }
            if let Some((_, work)) = state.work.get_mut(&tab) {
                work.ended(now);
            }
        }
        core.changed();
    }

    /// Whether `path` is a file this tab's chat reported writing; nothing else is ever read for the webview.
    fn wrote(&self, tab: TabId, path: &str) -> bool {
        self.core.as_ref().is_some_and(|core| {
            core.state()
                .work
                .get(&tab)
                .is_some_and(|(_, work)| work.has_output(path))
        })
    }

    /// The files this tab's chat reported writing, newest first; the only source of the repos it wrote into.
    pub fn written(&self, tab: TabId) -> Vec<String> {
        self.core
            .as_ref()
            .and_then(|core| core.state().work.get(&tab).map(|(_, work)| work.paths()))
            .unwrap_or_default()
    }

    /// A written file for the file pane, with its `HEAD` version from `head`.
    pub fn read_output(
        &self,
        tab: TabId,
        path: &str,
        head: impl FnOnce(&Path) -> Option<Vec<u8>>,
    ) -> io::Result<files::FileView> {
        if !self.wrote(tab, path) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "not a file this chat wrote",
            ));
        }
        Ok(files::view(Path::new(path), head))
    }

    /// Changes whenever the written file does, so the pane reloads only then.
    pub fn output_stamp(&self, tab: TabId, path: &str) -> Option<String> {
        self.wrote(tab, path)
            .then(|| files::stamp(Path::new(path)))
            .flatten()
    }

    /// Opens a file the tab's chat wrote in VS Code; without VS Code, shows its folder instead.
    pub fn open_output(&self, tab: TabId, path: &str) -> io::Result<()> {
        // Only a path a hook reported for this tab, never one the webview names.
        if !self.wrote(tab, path) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "not a file this chat wrote",
            ));
        }
        match crate::panel::vscode::find() {
            Some(code) => crate::panel::vscode::open(&code, Path::new(path)),
            None => crate::panel::reveal::open(shown_instead(Path::new(path))?.as_os_str()),
        }
    }

    pub fn view(&self) -> View {
        self.core.as_ref().map(|c| c.view()).unwrap_or_default()
    }

    /// The ids of the background tasks the tab's Claude chat runs; `None` when it reports none of them, running or not.
    pub fn tasks(&self, tab: TabId) -> Option<Vec<String>> {
        let state = self.core.as_ref()?.state();
        state.tabs.get(&tab).filter(|t| t.account.is_some())?;
        let running = state
            .work
            .get(&tab)
            .map(|(_, work)| work.running().into_iter().map(|task| task.id));
        Some(running.into_iter().flatten().collect())
    }

    /// The tab's last finished reply, for another tab's `read_tab`.
    pub fn last_reply(&self, tab: TabId) -> Option<FinishedReply> {
        self.core
            .as_ref()
            .and_then(|core| core.state().replies.get(&tab).cloned())
    }

    /// Accounts other than `from` below the warning line; `None` while live cards are off and no limits are known.
    pub fn offers(&self, from: AccountId) -> Option<Vec<AccountId>> {
        let core = self.core.as_ref()?;
        let accounts = core.sink.accounts();
        let warn_at = core.sink.warn_at();
        let state = core.state();
        Some(crate::live::meters::offers(
            &state.meters,
            &accounts,
            from,
            warn_at,
            now_s(),
        ))
    }

    pub fn dismiss(&self, account: AccountId) {
        if let Some(core) = &self.core {
            core.state().warner.dismiss(account);
            core.changed();
        }
    }

    pub fn dismiss_agy(&self) {
        if let Some(core) = &self.core {
            core.state().agy_warner.dismiss(AGY);
            core.changed();
        }
    }

    /// Writes the newest report times that the once-a-minute rule held back, as the app quits.
    pub fn keep_last(&self) {
        let Some(core) = &self.core else { return };
        let kept = {
            let mut state = core.state();
            let now = state.meters.kept();
            (now != state.written).then(|| {
                state.written.clone_from(&now);
                now
            })
        };
        if let Some(kept) = kept {
            core.sink.keep(kept);
        }
        core.save_agy(|written, now| written != now);
    }

    /// The threshold or the accounts changed, so offers and warnings are drawn again.
    pub fn refresh(&self) {
        if let Some(core) = &self.core {
            core.changed();
        }
    }
}

impl Core {
    fn ticket(&self, token: String, arg: Option<String>) -> Ticket {
        Ticket {
            env: vec![
                (PIPE_VAR, OsString::from(&self.name)),
                (TOKEN_VAR, OsString::from(&token)),
            ],
            token,
            arg,
        }
    }

    fn heard(&self) -> MutexGuard<'_, ()> {
        self.hearing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Every change leaves the state whole, so a panic elsewhere does not spoil it.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn view(&self) -> View {
        let now = now_s();
        let accounts = self.sink.accounts();
        let warn_at = self.sink.warn_at();
        let mut state = self.state();
        let State {
            tabs,
            heard,
            warner,
            ..
        } = &mut *state;
        warner.follow(
            |tab, account| {
                // A tab starting again has reported nothing yet and keeps its warning; one whose chat ended doesn't.
                let ended = heard.get(&tab).is_some_and(|h| h.session.is_none());
                !ended && tabs.get(&tab).is_some_and(|t| t.account == Some(account))
            },
            |account| {
                let chats = |tab: &TabId| heard.get(tab).is_some_and(|h| h.session.is_some());
                let on = |t: &&TabLive| t.account == Some(account) && chats(&t.tab);
                tabs.values().find(on).map(|t| t.tab)
            },
        );
        View {
            tabs: state
                .tabs
                .values()
                .map(|shown| {
                    let mut shown = shown.clone();
                    if let Some((folder, work)) = state.work.get(&shown.tab) {
                        shown.outputs = work.outputs(folder);
                        shown.tasks = work.running();
                        shown.done = work.recent();
                        shown.finished = work.finished();
                    }
                    shown
                })
                .collect(),
            meters: state.meters.view(now),
            pool: state.meters.pool(&accounts, now),
            warnings: state.warner.view(&state.meters, &accounts, warn_at, now),
            agy: state.agy.pool(&[AGY], now),
            agy_warning: state.agy_warner.view(&state.agy, &[], warn_at, now).pop(),
        }
    }

    fn changed(&self) {
        self.show();
    }

    /// Sends the view to the page, unless that is the one it has.
    fn show(&self) -> View {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        let view = self.view();
        if sent.as_ref() != Some(&view) {
            self.sink.changed(view.clone());
            *sent = Some(view.clone());
        }
        view
    }

    fn receive(&self, line: Line) {
        let Some(event) = hooks::checked(line.event) else {
            return;
        };
        let status = match event {
            Event::Status(status) => status.checked(),
            Event::Agy(report) => {
                let mut report = report.checked();
                // A time still to come would beat every real line until then.
                report.at = report.at.min(now_ms());
                self.agy(&line.token, &report);
                return;
            }
            Event::AgyWork(mut said) => {
                said.at = said.at.min(now_ms());
                self.agy_work(&line.token, &said);
                return;
            }
            hooked => {
                self.hooked(&line.token, &hooked);
                return;
            }
        };
        let warn_at = self.sink.warn_at();
        let warned = {
            let mut state = self.state();
            let Some(&Link {
                tab,
                account: Some(account),
                ..
            }) = state.links.get(&line.token)
            else {
                // A wrong token learns nothing, not even that the pipe is Cerberus.
                return;
            };
            let heard = state.heard.entry(tab).or_default();
            if status.at < heard.status_at {
                return;
            }
            heard.status_at = status.at;
            let new_chat = heard.is_new_chat(&status);
            if new_chat && heard.reply_at <= status.at {
                state.replies.remove(&tab);
            }
            let chat_name = state.named(tab, &status);
            if let Some(shown) = state.tabs.get_mut(&tab) {
                if new_chat {
                    shown.forget_chat();
                }
                shown.chat_name = chat_name;
                shown.context = status.context.or(shown.context);
                shown.context_tokens = status.context_tokens.or(shown.context_tokens);
                shown.cache_expires_at = status.cache_expires_at.or(shown.cache_expires_at);
                shown.model = status.model.clone().or(shown.model.take());
            }
            let replied = state.last_reply.entry(tab).or_default().replied(&status);
            if replied {
                state.meters.report(account, &status);
            }
            let after = state.meters.kept();
            let keep = worth_keeping(&state.written, &after).then(|| {
                state.written.clone_from(&after);
                after
            });
            let crossed = status
                .five_hour
                .filter(|_| replied)
                .is_some_and(|w| state.warner.check(account, tab, w, status.at, warn_at));
            (crossed.then_some(account), keep)
        };
        let (warned, kept) = warned;
        if let Some(kept) = kept {
            self.sink.keep(kept);
        }
        let view = self.show();
        let warning = warned.and_then(|a| view.warnings.into_iter().find(|w| w.account == a));
        if let Some(warning) = warning {
            self.sink.warned(warning);
        }
    }
}

/// The folder to show for a file when no editor is there: a double-click on the file could run it.
fn shown_instead(path: &Path) -> io::Result<&Path> {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the file has no folder"))
}

impl Core {
    /// Saves Antigravity's limits as they are now, if `worth` says so of the last saved and these.
    fn save_agy(&self, worth: impl Fn(&[KeptUsage], &[KeptUsage]) -> bool) {
        let _saving = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let now = {
            let state = self.state();
            let now = state.agy.kept();
            if !worth(&state.agy_written, &now) {
                return;
            }
            now
        };
        if agy_kept(&now).is_some_and(|kept| self.sink.keep_agy(kept)) {
            self.state().agy_written = now;
        }
    }

    /// An `agy`'s status line: its chat goes to the tab, and with live cards on its context and limits to the cards.
    fn agy(&self, token: &str, report: &agy::Report) {
        let warn_at = self.sink.warn_at();
        let warning = {
            let _hearing = self.heard();
            let link = {
                let state = self.state();
                let Some(link) = state.links.get(token) else {
                    return;
                };
                (link.tab, link.agy.clone(), link.cards)
            };
            let (tab, Some(hear), cards) = link else {
                return;
            };
            if !hear(agy::Word::Line(report)) || !cards {
                return;
            }
            let mut state = self.state();
            if let Some(shown) = state.tabs.get_mut(&tab) {
                // Every line is whole, so what it leaves out is not known any more.
                shown.context = report.context;
                shown.model.clone_from(&report.model);
            }
            let own = state.tabs.get(&tab).is_some_and(|t| t.account.is_none());
            // In a shell tab the rows are a Claude chat's.
            if let Some((_, work)) = state.work.get_mut(&tab).filter(|_| own) {
                work.counted(report.commands, report.at);
                if report.subagents == 0 {
                    work.no_subagents(report.at);
                }
            }
            // An idle tab repeats its old numbers with a new time, and another tab may have newer ones.
            let last = state.last_reply.entry(tab).or_default();
            let limits = last.news(report.limits());
            if limits.five_hour.is_some() || limits.seven_day.is_some() {
                state.agy.report(AGY, &limits);
            }
            // Only a reading the meter took: an older one from another tab says nothing about now.
            let current = state.agy.five_hour(AGY, now_s());
            let warned = limits
                .five_hour
                .filter(|&w| current == Some(w))
                .is_some_and(|w| state.agy_warner.check(AGY, tab, w, limits.at, warn_at));
            drop(state);
            // Still held, so a chat's end or a new start is never followed by this older view.
            self.show().agy_warning.filter(|_| warned)
        };
        self.save_agy(worth_keeping);
        if let Some(warning) = warning {
            self.sink.agy_warned(warning);
        }
    }

    /// A hook of an `agy`: its turn goes to the tab, and with live cards on its files and tasks to the cards.
    fn agy_work(&self, token: &str, said: &Said) {
        let _hearing = self.heard();
        let (tab, hear, cards) = {
            let state = self.state();
            let Some(link) = state.links.get(token) else {
                return;
            };
            let Some(hear) = link.agy.clone() else { return };
            (link.tab, hear, link.cards && link.account.is_none())
        };
        if !hear(agy::Word::Hook(said)) || !cards {
            return;
        }
        if let Some((_, work)) = self.state().work.get_mut(&tab) {
            work.agy(said);
        }
        self.changed();
    }

    fn hooked(&self, token: &str, event: &Event) {
        {
            let mut state = self.state();
            let Some(&Link {
                tab,
                account: Some(account),
                ..
            }) = state.links.get(token)
            else {
                return;
            };
            // Only the Stop hook lists tasks, so this is a finished reply; a tab on his own status line can't report usage, so it proves nothing.
            let reports = state.tabs.get(&tab).is_some_and(|t| !t.kept_theirs);
            if matches!(event, Event::Tasks(_)) && reports {
                state.meters.replied(account);
            }
            if let Event::Tasks(Tasks {
                reply: Some(reply),
                chat,
                at,
                ..
            }) = event
            {
                let heard = state.heard.entry(tab).or_default();
                if *at >= heard.reply_at && *at >= heard.chat_since {
                    heard.reply_at = *at;
                    let reply = FinishedReply {
                        text: reply.clone(),
                        chat: chat.clone(),
                        at: *at,
                    };
                    state.replies.insert(tab, reply);
                }
            }
            let Some((_, work)) = state.work.get_mut(&tab) else {
                return;
            };
            match event {
                Event::Wrote(wrote) => work.wrote(wrote),
                Event::Tasks(tasks) => work.listed(tasks),
                Event::Subagent(subagent) => work.subagent(subagent),
                Event::Status(_) | Event::Agy(_) | Event::AgyWork(_) => return,
            }
        }
        self.changed();
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn listen(core: &Arc<Core>) -> io::Result<()> {
    let mut listener = link::Listener::bind(&core.name)?;
    let core = Arc::clone(core);
    let open = Arc::new(AtomicUsize::new(0));
    thread::Builder::new().spawn(move || {
        loop {
            let stream = match listener.accept() {
                Ok(Ok(stream)) => stream,
                Ok(Err(_)) => continue,
                Err(e) => {
                    eprintln!("live: stopped listening: {e}");
                    return;
                }
            };
            if open.fetch_add(1, Ordering::AcqRel) >= MOST_CONNECTIONS {
                open.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let core = Arc::clone(&core);
            let done = Arc::clone(&open);
            // A helper that never finishes its line holds only its own thread.
            let started = thread::Builder::new().spawn(move || {
                if let Some(line) = read_line(stream) {
                    core.receive(line);
                }
                done.fetch_sub(1, Ordering::AcqRel);
            });
            if started.is_err() {
                // The thread never ran, so its slot is given back here.
                open.fetch_sub(1, Ordering::AcqRel);
                eprintln!("live: no thread for a report");
            }
        }
    })?;
    Ok(())
}

fn read_line(stream: link::Stream) -> Option<Line> {
    let mut text = String::new();
    BufReader::new((&stream).take(MOST_LINE))
        .read_line(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

/// Claude Code runs status line commands through Git Bash when it is installed, else PowerShell.
#[cfg(windows)]
pub fn claude_shell() -> Shell {
    let named = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").is_some();
    if named || crate::programs::Finder::from_env().git_bash().is_some() {
        Shell::Posix
    } else {
        Shell::PowerShell
    }
}

#[cfg(not(windows))]
pub fn claude_shell() -> Shell {
    Shell::Posix
}

/// The helper that ships beside the app, if it is there.
pub fn helper_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let helper = exe.with_file_name(format!("cerberus-live{}", std::env::consts::EXE_SUFFIX));
    helper.is_file().then_some(helper)
}
