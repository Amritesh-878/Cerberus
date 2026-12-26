# Cerberus guide

How each part of Cerberus works, in more detail than the [README](../readme.md).

## First run and accounts

The first launch opens a short walkthrough:

1. **Install.** Lists Claude Code, Antigravity CLI and Codex CLI, each installed (with its path) or
   not. One is enough. A missing one opens to its maker's install command, which **Open in
   PowerShell** (your own shell on macOS and Linux) types in a shell tab but doesn't run: press Enter
   to install, then **Check again**. An Antigravity CLI too old for Cerberus to follow its chats says
   so and shows its update command.
2. **Accounts.** Each account keeps its own sign-in, settings and chats, in its own folder.
   **Found on this computer** lists `~/.claude` (the default) and any `~/.claude-<name>` folder
   Claude Code has used, each with the email of the login it holds (or "not signed in"), read from
   the folder's `.claude.json` only; it is shown here and never sent anywhere. Cerberus runs nothing
   in a found folder, so its plan and organization show once it is an account. **Import** keeps a
   folder's chats and settings, so a folder you already use belongs there.
   **Add** makes a new, empty folder: it needs only a name, its folder is `~/.claude-<name>` unless
   you pick another with **Change…**, and it opens Claude Code under the new account, whose own
   first run signs it in. Each account shows its email and plan, read from `claude auth status`.

   While a sign-in tab is open, Cerberus watches the account's folder. When a login appears there
   (or changes to another one), a popup says "Signed in to Work as user@example.com · Team":
   **Done** closes the tab, and **Keep the tab open** (or Escape) leaves it. It shows once per
   sign-in tab. Claude Code's own welcome screens after the sign-in can be skipped. A sign-in tab
   closed before its login appears asks nothing, and the account stays signed out.

   Accounts are only for Claude Code. Antigravity CLI and Codex CLI sign in by themselves, each in
   its own tab, so with only those installed setup is the Install step alone.
3. **New tabs use.** The one account new tabs and Start a task start on.

Setup ends with **Finish**, or with **Skip setup** at its top right. Finish needs an account, or
Antigravity CLI or Codex CLI installed. Nothing else leaves setup: the sidebar shows only setup's own tabs (such as the installer),
the app's shortcuts do nothing, and a `cerberus open` request waits until setup ends. Closing the
app part way through reopens setup at the same step. After a skip, the start page says what is
missing (a program, or an account) and **Finish setup** reopens it there.

### Accounts and chats

An account is one Claude sign-in, kept in its own folder (`~/.claude`, `~/.claude-work`). Claude Code
saves each chat in the folder of the account it ran on, so a chat id resumes only there. Cerberus
remembers which account has each chat: Find chat and a restart open a chat on its own account, and
`claude --resume <id>` in a shell tab says which account has it.

Accounts are for one person's own use: a plan's limits assume ordinary individual use, and Cerberus
is not a way to share, pool or rotate subscriptions. It never signs in for you and never switches
accounts by itself; a chat moves to another account only when you click.

**Move to `<account>`** copies a chat into another account's folder and resumes it there, for
example when one account hits its limit. The copy left behind is never deleted. Between accounts of
two organizations, Claude can't reuse the chat's earlier thinking, so it rereads the chat and the
first replies are slower.

**A login changed outside Cerberus.** Each account folder holds one login, and every tab on the
account uses it. When `/login` typed in a tab signs the folder in to another login, that account's
tabs show "Main is now signed in to `<email>` · `<plan>` (was `<email>`). All Main tabs use this
login. To use another account for a chat, use Move to." once, with **Dismiss**. Nothing is blocked.
Claude Code then shows "This session belongs to another account" when a chat started on the old
login resumes; **Move to** the account that still has that login avoids it.

**Accounts** (**Settings** in the menu of the gear at the bottom of the sidebar, or Ctrl+, and Cmd+, on
macOS) adds, renames or removes accounts,
and sets **New tabs use** (the account New tab and Start a task pick unless you choose another
there), **New tabs open** (the program a new tab opens in one click, or **Ask every time**), the shell the **Shell** button
opens, where **New project** opens its folder picker, and whether alerts and shell suggestions are
on.

- **Colours.** Each account has a colour. Click the round swatch beside its name here to pick one of
  eight. A tab's icon in the sidebar takes its account's colour, and a small Claude icon in that
  colour marks the account by its name elsewhere: the account pill, the new tab box and the menus. A
  new account gets the first colour no other account shows; an account from before colours keeps the
  one it had. Point at a tab's icon to read whose it is ("Account: Work"). A shell tab's icon has a
  quieter mix, for the account a `claude` typed there uses. Antigravity and Codex tabs have no
  account and keep their own colours. With one account set up, every icon does.
- **One account per sign-in.** A folder already added is refused with "Already added as Work.",
  and a folder signed in to the same login as an account you have with "Same login as Work. Use
  that account." An account added before this check shows "Same login as `<name>`" on its row;
  remove it when you're ready. An older accounts file with two accounts on one folder keeps the
  first, and their tabs go to it.
- **Using a found folder for an account.** A found folder on the same login as an account says
  "Same login as Work" on its row. When Import (or Add with that folder) is refused for it,
  **Use this folder for Work** points Work at that folder, so Work's tabs use its chats from then on.
  It works only while no tab uses Work ("Close or move Work's tabs first."). Nothing in either
  folder is copied or changed. Work's old folder stays on disk; when it is `~/.claude` or a
  `~/.claude-<name>` folder it shows under **Found on this computer**, and a folder elsewhere is not
  listed.
- **Removing an account** only forgets it; its folder stays on disk. When tabs use it, Cerberus
  names them and asks where they go (**Move them to**, the **New tabs use** account first). **Move
  and remove** moves each chat there, starts each shell there, then removes the account. The last
  account can't be removed.
- **A tab whose account is gone** says "Work was removed. This chat is saved." with **Move to
  `<account>`** (the New tabs use account) and **Other account…**. If an account you have uses the
  same folder, the tab goes to it by itself. On Linux, folders that differ only in upper and lower
  case are two folders.
- **Chats Claude Code deletes.** Claude Code deletes a chat's file once it has gone unused for the
  account's `cleanupPeriodDays` (30 when unset), and then Find chat, resume and Move can't reach it.
  An account kept for less than a year says "Claude Code deletes this account's chats after 30
  days" on its row. **Keep them** sets `cleanupPeriodDays` to 36500 in that account's
  `settings.json` and changes nothing else in the file. This check reads only that key, and writes
  only after the click. Elsewhere Cerberus reads `statusLine` (Live cards), `enabledPlugins` and
  `syncClaudeAiSkills` (the Skills card) from the same file.

## Projects and tabs

**New project** opens a folder picker, and the folder's name becomes the project's name. The new tab
box then opens for its first tab.

The **+** beside a project opens the new tab box, where you pick the project, account and program. The
start page's button and Ctrl+Shift+T (Cmd+T on macOS) do the same for the shown tab's project, or for
the last one when no tab is shown.

To skip the box, pick a program under **New tabs open** in **Accounts**. All three then open that
program at once, on the **New tabs use** account, on its own, in the project's folder. If it is
uninstalled, the first installed of Claude Code, Antigravity CLI, Codex CLI and the shell opens until
it is back. **Ask every time** brings the box back.

The small arrow beside the **+** or beside the start page's button, and Ctrl+Shift+N (Cmd+Shift+N on
macOS), always open the box. Pick the project, the account and whether the tab
goes on its own or under a planner, then the program. The program you picked under
**New tabs open** is first, else the first installed one, and Enter opens it; Up and Down move between
the programs.

The account pill at the top right shows the shown tab's account and its sign-in. Clicking it
opens the same menu as right-clicking the tab: **Move to `<account>`…** for the other
accounts, **Resume chat** for an ended chat, and **Accounts**, always last.

- A **planner** is a Claude Code or Antigravity tab at the top of a project.
- A **sub-tab** sits under a planner: a Claude Code or Antigravity coder, or any other tab. Closing a planner moves its
  sub-tabs up to the top of the project.
- The **×** beside a project removes it from the sidebar, asking first when it has tabs open. The
  folder is never touched.

**Closing asks when work is running.** Closing a tab, removing a project or closing the window asks once,
and says what would end, such as "2 background tasks are still running". **Keep open**, Escape or a click
outside leaves everything as it was; **End and close** ends it. With nothing running a tab closes at once. It asks for:

- a chat that is working or waiting for your answer;
- a chat's background commands and subagents. For Claude Code these come from the live cards, so with **Live cards**
  off, or for a `claude` the cards can't follow, Cerberus sees only that a finished turn left a background
  command running, not subagents. A question about a chat that is working
  then says Cerberus can't see its background tasks;
- a command running in a shell tab, or one Cerberus couldn't check for. Not seen, so the tab closes at once: on macOS
  and Linux, one put in the background with `&`; in PowerShell, a cmdlet that runs inside the shell, such as `Start-Sleep`
  or a long `Invoke-WebRequest`; in Git Bash, its own tools and scripts, such as `sleep` or a `.sh` file.

A Codex CLI tab doesn't report what it is doing, so it closes at once. On macOS, Cmd+Q asks too, but
**Quit** in the Dock's menu, logging out and shutting down end everything without a question.

Every tab keeps running while another shows. Closing a tab ends its program and anything it
started, and no other tab's. Closing the window ends every tab's program, but a window started
from a tab (an editor opened with `code .`) stays open. On Windows a crash or forced kill also
ends what the app started; on macOS and Linux a tab's programs get a hangup when its terminal closes.

Drag the sidebar's right edge to resize it, or double-click the edge to reset it.

**Reordering.** Drag a project by its name, or a tab by its row, to move it; a line shows where it lands.
A tab dropped on the lower half of a planner becomes its last sub-tab, and one dropped on a project's name
goes to the end of that project. A tab moved to another project keeps running in its own folder, where its
chat lives, so Cerberus asks first. Alt+Up and Alt+Down (Option on macOS) move the focused tab past its
neighbour under the same planner or project, or the focused project past the next. The order is saved, and
the rail shows projects in the same order.

**Two tabs side by side.** Drag a tab from the sidebar onto either half of the chat area to show
it on that side of the tab on screen; the half under the pointer lights up. Any two tabs can share
the view. Drag the line between them to resize (the arrow keys move it when it has focus), and
double-click it for half and half; the share is saved. **⇄** in the bar above the two swaps their
sides and keeps the line where it is; **Close split** ends it. On a narrow window the two stack
instead. Switching windows or pressing a key mid-drag cancels the drag.

**Dropping files on a tab.** Drop files or folders from Explorer, Finder or a file manager onto a tab's
terminal to type their full paths at the cursor, separated by spaces and quoted the way the tab's program
reads them: PowerShell, cmd, bash, zsh, csh or fish quoting in a shell (a `claude` started in a shell tab
gets the shell's), and as they are (in double quotes when a path has a space) for Claude Code, Antigravity CLI
and Codex CLI tabs. Nothing runs until you press Enter. A light
outline shows the pane that takes the drop; on a split, that pane also takes the keyboard. Claude Code turns
a dropped image's path into an attachment. A drop anywhere else in the window does nothing.

The split stays until **Close split** or until either tab closes. Showing another tab or project
hides it, and showing either of its tabs again brings it back as it was. Messages between accounts
open a split too (below).

Claude Code's tables count an emoji such as ✅ as two columns, and so does Cerberus, so their
borders line up. When a tab's size changes (the window, the sidebar, a split), Cerberus tells the
program the new size once it settles, so Claude Code redraws once at the new width.

### Collapsing the sidebar

The button beside the search box at the top, or Ctrl+Shift+E (Cmd+Shift+E on macOS), folds the sidebar to a
thin rail: one icon per project (its initials), a dot on a project where a chat is waiting on you,
and an expand button at the top. Clicking a project's icon opens the sidebar with that project
unfolded. Collapsed or open is saved in `profiles.json`, and the width it opens to stays as you
dragged it. The rail starts no drags; drag a tab to split from the open sidebar.

Below 960 pixels wide the sidebar folds to the rail by itself, and opening it there lasts until the
window grows again; your own choice is kept for wider windows. Below 720 it becomes a drawer behind
the menu button, as before.

When the right panel would leave the chat less than about 60 columns, it opens over the chat
instead of beside it, with a close button in its own bar.

### Antigravity CLI and Codex CLI tabs

The new tab box lists **Antigravity CLI** (`agy`) and **Codex CLI** (`codex`) when they are
installed. For a missing one it has a line, such as **Install Codex CLI**, that opens to the install
command and where Cerberus looked. `codex` is found on your `PATH`, or in its installer's folder
(`%LOCALAPPDATA%\Programs\OpenAI\Codex\bin` on Windows, `~/.local/bin` on macOS and Linux). `agy` is found in its
installer's folder (`%LOCALAPPDATA%\agy\bin` on Windows, `~/.local/bin` on macOS and Linux), even
when Cerberus started before the install, or on your `PATH` from a folder whose name has
`antigravity` or `agy` in it; an unrelated program named `agy` elsewhere is not offered. To install:

```sh
irm https://antigravity.google/cli/install.ps1 | iex           # Antigravity CLI, Windows PowerShell
curl -fsSL https://antigravity.google/cli/install.sh | bash    # Antigravity CLI, macOS and Linux
powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"    # Codex CLI, Windows
curl -fsSL https://chatgpt.com/codex/install.sh | sh           # Codex CLI, macOS and Linux
```

These are the commands on [Antigravity's](https://antigravity.google/docs/getting-started) and
[Codex's](https://github.com/openai/codex#installing-and-running-codex-cli) own pages. A Codex CLI
installed with npm or Homebrew works too.

Google replaced Gemini CLI with Antigravity CLI for unpaid and Google One users on 2026-06-18. If
your Gemini Code Assist plan still includes Gemini CLI, run `gemini` in a shell tab.

These tabs run the program in the tab's folder with the tab's environment variables. Cerberus never
signs in to them or reads their config, sign-in or history files. They have no account (the tab's
account choice is ignored), no `CLAUDE_CONFIG_DIR` and no messages between accounts. A Codex tab's right
panel shows only **Environment** (folder and branch) and **Changes**.

**An Antigravity tab knows its chat.** Cerberus starts `agy` with `--settings <file>`, a file in
Cerberus's own data folder that names a status line command and applies to that run only. `agy` runs the
command with its chat's id, title and state, its model, context use and limits. That is all
Cerberus takes from it: the sign-in's email and plan are in the same input and are never read. Then:

- **Resume.** Opening the tab again, a restart, a crash and an update all start
  `agy --conversation <id>` with the tab's own chat, so two tabs in one folder keep theirs apart. When
  `agy` exits, the tab becomes a shell and its menu offers **Resume chat**. If Antigravity no longer has
  the chat, the tab says so and shows the empty one `agy` opened; the old id is kept until you send
  a message there.
- **Title.** A tab you haven't renamed shows the chat's title. It is never saved, so after a restart the
  tab has its default name until its chat is open again. A name you give stays.
- **Marks and alerts** work as on a Claude tab: working, waiting on you, and an alert when a turn ends.
  A tool call that needs your approval, or a question from `agy` or one of its subagents, marks the tab as
  waiting until you answer it, and alerts too. A plan ready to review counts as a finished turn. A turn that
  ends while its subagents still run shows as working until they are done. One that ends while only a
  background command runs shows as working for up to 30 seconds, so a server left running doesn't hide it.
- **Context** shows how full the chat is, and is empty until a chat's first reply. **Compact** types `/compact`
  for you to send.
- **Usage** shows Antigravity's own 5-hour and weekly Gemini limits, with their reset and when they were read,
  under the same rules as a Claude account's. They come with replies in Cerberus tabs. The last numbers
  and their times are kept in `profiles.json`. Past the warning line a bar over the tab says so, until a newer
  reading is below it; there is one Antigravity sign-in per machine, so it offers no move.
- **Skills** and **Connectors** list Antigravity's plugins (with the skills they bring) and MCP servers, and
  whether each is on. Cerberus runs `agy plugin list --json` and `agy mcp list` for them, only while the card is
  open, and keeps the names and the switch: never a command, URL, argument or path.
- **`agy` typed in a shell tab** makes it an Antigravity tab until that `agy` exits, as `claude` does.
  The tab then shows no account, but the shell that follows still runs on the shell tab's own.
  Subcommands (`agy mcp list`), print mode (`-p`), `--hub`, `--remote-agent` and an `agy` given its own
  `--settings` run as typed, and the tab stays a shell.
- **Extra folders** from **Edit environment** are passed as `--add-dir` at the next start.
- **Your own `agy` status line is hidden** in these tabs, since one run has one status line. Cerberus shows
  the approval mode (Shift+Tab changes it), the model and how full the context is instead. `agy` names no mode
  while it asks before each edit and command, nor in the first seconds after a start; the line then says
  `shift+tab to change mode` in its place. Start `agy --settings <your file>` in a shell tab
  to keep yours, without the links above.
- **One chat, two tabs.** Cerberus doesn't start a chat that another tab runs. It can't stop you from
  picking one with `/resume` inside `agy`; that tab then doesn't save the chat while the other one runs
  it. If `agy --continue`, typed in a shell or started by **Continue last chat**, opens such a chat,
  Cerberus stops that `agy` and says which tab has it.
- **Live cards off** (in Accounts) hides Context and Usage here at once, but does not turn off the status line
  itself: it is the only way to learn the chat's id, which resume needs. A tab already running keeps reporting
  its limits, and can still warn, until its next start; one started with the cards off shows them only after a
  start with them on.
- An `agy` too old for `--settings` still opens, with only Skills and Connectors. Cerberus asks
  `agy --help` whether it takes it. One that gives no answer, even when asked again for longer, opens the
  same way for that start, and the tab says its chat isn't followed this time.

- **Shift+Enter** sends Ctrl+J, which both CLIs document as a new line in the prompt.
- **A restart** starts Codex CLI fresh in the same folder. Reopen a chat inside it with `/resume`, or
  the folder's newest with `codex resume --last`.
- **When the program exits** (Ctrl+C quits `codex`, for example), the tab says "Codex CLI
  exited (code 0). Press Enter to start it again." An `agy` that exits before its first message does the
  same. Enter, **Start again** in the bar above the tab,
  or **Start again** in the tab's menu starts the same program with the same arguments, folder and
  account in the same pane, below what it showed. For an Antigravity tab with no chat of its
  own, such as one from Cerberus 1.1.5 or older, the bar also has **Continue last chat**, which starts
  `agy --continue` to reopen the folder's newest chat. If another tab already runs that chat, this `agy`
  is stopped and the tab says which one has it. A shell tab whose
  shell exits works the same way, and so does any tab whose program fails to start: the reason
  shows in the pane, so fix it and start again. Claude Code tabs are different: an ended chat becomes
  a shell and its menu offers **Resume chat**, which stays there when that shell exits too. A `claude` that exits before its chat starts, for example
  with an error as it opens, ends nothing: the tab offers **Start again**, which resumes its chat.
  If a resumed chat dies as it starts twice in a row, Enter stops starting it again and the bar
  says "Claude Code couldn't resume this chat", adding the file's size when it is 100 MB or more.
  **New chat in this tab** starts a fresh `claude` in the same folder and account (the old chat
  stays on disk and in Find chat); **Try again** resumes it once more. A chat whose file passes
  100 MB gets a one-time note at the end of a turn: compact it or start a new one, since very large
  chats can fail to resume. Only the file's size is read, never its contents.
- **A tab runs one program at a time.** Start again, Restart and a move first close the tab's old
  program the way closing a terminal window does, give it 2 seconds to exit, then end it and
  everything it started. A Claude Code that started less than 12 seconds ago gets until then to
  exit by itself, since Claude Code counts a start ended by force as failed and, after a few,
  turns its full-screen view off for that account. A chat that is already running in another tab,
  a shell tab included, is not resumed a second time: the tab says so, and you close it there first.
  A chat its tab has left with `/clear` or `/resume` is free to open in another tab.
- **Lost connection to Claude Code** means its output stopped while it was still running. Nothing
  reaches it any more, so **Restart** (or Enter) ends it and starts it again on the same chat.

Claude, Antigravity and Codex names and marks belong to Anthropic, Google and OpenAI; Cerberus uses
them only to show which CLI a tab runs, and is not affiliated with or endorsed by them.

### Start a task

The planner writes a task file, a coder chat does the task: **Start a task…** opens that coder for
you. It is in the right panel, under **Environment**, for a planner tab or a coder under one, and in the
menu of a Claude tab's account pill. An Antigravity tab has no pill, so there it is in the menu you get by
right-clicking the tab. The planner and the coder can each be Claude Code or Antigravity CLI.

- **Task file**: the `*.md` files in the project's task folder, newest first, each with its first
  heading. The folder is `tasks/` in the tab's folder or one of its added folders, until you pick
  another with **Change folder…**, which the project then keeps. **Choose file…** takes any one
  file. Cerberus reads only each file's name and first heading; the coder reads the task itself.
- **Who does it**: **Claude Code** or **Antigravity CLI**, whichever the project's last task used. It shows
  only while Antigravity CLI is installed; without it, tasks open on Claude Code.
- **Account**: the account new tabs use, unless you pick another. Antigravity CLI has one sign-in per
  machine, so this is hidden for it.
- **Folder**: the project folder, or **New worktree**: `git worktree add` from a base branch (the
  repo's default branch unless you pick another) into `../<repo>-<task id>` on a new branch
  `feat/<task id>`, both editable. If git refuses, its message shows and no tab opens.

**Open** adds the coder tab under the planner, named `TASK-025 · <first heading>`, in that folder. In
a worktree the project folder is added to the chat (`--add-dir`). Once the chat is ready, after any
trust prompt for a new folder, the project's task prompt is typed into its input with the
placeholders filled. Cerberus never presses Enter: read it, then send it yourself.

An `agy` too old for `--settings` never says it is ready, so its tab opens without the prompt.

The task prompt is under **Task prompt** in the same dialog, kept per project in the saved tabs.
**Reset to default** goes back to:

```text
Read AGENTS.md, then {task_file}, and do that task. Work in {folder} on branch {branch}. When you finish, write the handoff to {handoff_file} and tell {planner_tab}.
```

| Placeholder | Becomes |
|---|---|
| `{task_file}` | The task file's full path |
| `{task_id}` | `TASK-025` for `task-025.md`, else the file name without `.md` |
| `{folder}` | The coder's folder: the worktree, or the project folder |
| `{branch}` | The worktree's new branch, or the project folder's current branch |
| `{handoff_file}` | `completed/<task id>.md` beside the task folder (`plans/completed/task-025.md`) |
| `{planner_tab}` | The planner tab's name |

### Sending a handoff back

A coder tab opened by Start a task knows its task and handoff file, and its sidebar row shows
`TASK-025 · working`. When its chat reports writing that file, or the file was written since the
task opened (checked when the chat goes idle and when Cerberus starts), the row and the tab's bar
show **Handoff ready**. An Antigravity chat doesn't report the files it writes, so its handoff is found
by the second check. A desktop notification says so when the tab isn't on screen.

**Send to planner** (the bar, the row, or the tab's menu) puts the planner tab beside the coder and
tells it where the handoff is:

```text
TASK-025 handoff is ready: <handoff file>. PR: <link>
```

The PR is the one made from the coder's branch, found the same way as the Changes card's list; with
none, the line ends after the file. Cerberus never reads the handoff into the message: the planner
reads the file itself.

- **Planner on the same account**: the line is typed into the planner's input, or once its chat is
  ready if it wasn't running or waits for your answer. Edit it there and send it yourself.
- **From or to an Antigravity tab**: typed into the planner the same way, whichever account the other tab is
  on. An Antigravity planner that is working, or waiting on your answer, gets the line when its turn ends.
- **Claude planner on another account**, from a Claude coder: the line waits in the approval popup of
  [Messages between accounts](#messages-between-accounts), where you can edit it, approve it or
  reject it. Those messages need to be on in Settings.

The line starts on a new line when the planner's input may already hold text. A planner tab that has gone
back to being a shell, with no chat to resume, is offered no handoff.

The row then shows `TASK-025 · handoff sent`, and the menu offers **Send to planner again**.

A coder tab you opened by hand, under a planner, has **Send handoff…** in its menu instead. It asks
for the file, starting at the newest Markdown file the chat wrote, and takes the task id from the
file's name (`task-026.md` is `TASK-026`).

## Restarts and resuming

Projects and tabs are saved as you change them, in `tree.db` in the app's data folder. After a
restart or a crash the sidebar comes back as it was, and nothing starts until you open a tab.

Opening a saved Claude Code tab runs `claude --resume` with that tab's chat, in its folder and
under its account. Cerberus learns the chat from Claude Code's `sessions` file and follows it to
the new chat after `/clear`. A tab whose chat file has since been deleted starts a new chat and
says so. Shell tabs start fresh in their folder.

**Ended chats.** When a chat ends by itself, for example with `/exit`, its tab becomes a shell in
the same folder and account, with Claude Code's "Resume this session with" line still above the
prompt. It stays a shell after a restart. **Resume chat** in its right-click menu brings the chat
back. Closing Cerberus, a crash, or moving the chat never counts as ended, for a chat started in a
shell tab too, and neither does a `claude` that exits before its chat starts. A tab with no saved
chat says "No chat saved for this tab" instead of resuming. Resuming, a move, and any other restart
of an open tab keep its terminal: what it showed stays above, in its scrollback.

**`claude` typed in a shell tab.** Run `claude` (or `claude --resume <id>`) in a shell tab, or in
the shell of an ended chat, and within a second or two the tab becomes a Claude Code tab: its icon,
the working, waiting and limit marks, alerts, and Shift+Enter for a new line. Cerberus finds it
through the account's `sessions` file of a `claude` running below that tab's shell, so a chat in
the same folder in another tab or window is never taken for it. Once the chat has its first
message, the tab saves it, so a restart brings the tab back as a Claude Code tab resuming it, in
the folder it ran in. When it exits, the tab is a shell again with that chat as its ended chat, so
**Resume chat** and **Continue the ended chat on…** use it. A chat that exits before its first
message leaves the tab as it was. Until that first message, a restart, a crash or a new folder in
**Edit environment** also finds the tab as it was, with the chat it had before. Flags you typed (such as `--model`) aren't kept: after a restart
the chat resumes with the tab's usual start. A `claude -p` run is a command, not a chat, and is not
followed. Tracking follows the tab's own account: a `claude` you start with another
`CLAUDE_CONFIG_DIR` set in the shell is not followed.

Shell tabs put Cerberus's own `claude` first on their PATH. It runs the real `claude` with
your arguments and the tab's Cerberus settings, so the chat has messages and live cards like any
Claude Code tab, and it types nothing. PowerShell, zsh and bash put it, and Cerberus's `agy`, first
again after your own startup files, whether shell suggestions are on or off. Other shells keep the
order your files leave, and so does macOS's own `/bin/bash`, which can't be started that way (one
from Homebrew can): there, a folder your files put first can hide it.
bash also keeps your order when `POSIXLY_CORRECT`, `BASHOPTS` or `SHELLOPTS` is set for the tab.
`claude --resume <id>` asks Cerberus where the chat is. If another tab has it open, on any account,
Cerberus switches to that tab instead of running it twice; `--fork-session` starts a chat of its own,
so it runs. `claude -c` and the `--resume` picker name no chat before they start, so they aren't
checked: don't pick a chat another tab is running. If only another account has it, the tab says
"That chat is on Main." with **Move it to Work**, which copies the newest copy of the chat into the
tab's account and folder, as Move to does; run `claude --resume <id>` again to open it. A chat no
account has is reported as such. Cerberus finds the chat by its file name only and never opens it.

A `claude` started another way (by full path, or from a shell that puts its own folder first)
has no message helper. The bar above the tab says "Started by hand: messages need a Claude tab."
with **Reopen as Claude tab**, which closes the shell and that `claude` (asking first when that ends
work, as closing does) and starts the same chat again as a Claude Code tab.

A reload of the window would end every tab's program, so an installed Cerberus blocks it: the
window's own right-click menu (text boxes and the app's menus keep theirs), F5, Ctrl+R and
Ctrl+Shift+R (Cmd+R and Cmd+Shift+R on macOS). Ctrl+R in a terminal still reaches the shell.

If a save fails, the bar shows "Tabs not saved" and Cerberus retries. Starting Cerberus again
brings the open window forward instead of opening a second one. An unreadable `tree.db`, or one
with missing tables, is kept as `tree.db.bad` and Cerberus starts with no saved tabs. A `tree.db`
opened by a version after 1.1.5 can't be read by 1.1.5 or older: that version leaves the file as it is
and doesn't save tabs.

## Keyboard shortcuts

Ctrl+Shift+/ (Cmd+/ or **Help > Keyboard Shortcuts** on macOS) shows every shortcut Cerberus
answers to, from anywhere, setup included. Escape, a click outside or the same keys close it.
Ctrl+/ alone stays with the terminal. It is also **Keyboard shortcuts** in the gear's menu, and
**Accounts** links to it. The start page lists the main ones. This guide names the default keys.

To change a shortcut, press its keys in that list, then press the new ones. Escape cancels, and
Backspace or Delete leaves the action without keys. A changed row has **Reset**, and **Reset all** puts
every shortcut back. A change works at once: in open terminals, hover texts, the start page and the
macOS menu bar.

- **Keys another action has:** the list names that action. **Use here instead** takes the keys from it.
- **Keys that can't be used:** the list says why. They are keys without Ctrl, Alt or Cmd (function keys are
  fine), AltGr, copy, paste, quit and reload, and the keys Claude Code and shells need, such as Ctrl+C.
- **Other Ctrl+letter keys** can be used, but the terminal no longer gets them.
- **Fixed keys:** F2, moving rows, Shift+Enter and the Mac's text editing keys can't be changed.

You can type without clicking the terminal first. When no text box, menu or dialog has the keyboard, a
letter, number or sign goes to the shown tab, or to the side of a split you used last. Enter, the arrows
and Tab stay where they are, and so does Space on a focused button.

## The right panel

The panel button at the right of the top bar, or Ctrl+Shift+B (Cmd+Shift+B on macOS), shows the
tab on screen in cards, and follows you as you switch tabs. Drag its left edge to resize it
(double-click resets it); click a card's title to fold it, and drag a card by its title row to move
it; a line shows where it lands. **Reset card order**, at the foot of the panel once you have moved one, puts them back. Whether
it is open, its width, the folded cards, their order, starred skills and dismissed PRs are kept in
`profiles.json`.

- **Environment:** the tab's account with its email and plan, the tab's folders (a click opens one
  in the file manager; an extra folder shows its branch) and the main folder's git branch. The gear
  opens **Edit environment** (below).
- **Context:** how full the shown chat's context window is, and its model. **Compact** types
  `/compact` into the chat's input; nothing is sent until you press Enter. See Live cards below.
- **Outputs:** the files the shown chat wrote or edited, newest first, each once, with its folder
  relative to the tab's. A click shows the file in the file pane (below). The row's **<>** button is
  **Open in VS Code**; without VS Code it opens the file's folder instead, since opening a file the
  chat wrote, such as a script, could run it.
- **Background tasks:** the chat's background shells and subagents, running ones on top, then the
  finished ones folded under "27 finished" (closed at first; open it for the last 20), each by Claude
  Code's short description (kept in memory only, never the command), its kind, and how long it ran
  (counted from when Cerberus first saw it, since Claude Code gives no start time). **Clear
  finished** hides the ones finished so far in this tab, until Cerberus restarts; one that finishes
  later still shows. It changes Cerberus's list only, never Claude Code's files. A click types `/tasks` into the chat for you to send, where Claude Code shows the output.
  There is no stop button: Claude Code offers no way to stop one from outside the chat.
- **Usage:** two bars, **5-hour** and **Weekly**, each with a segment per account in the account's
  colour, in the accounts' order, so each account keeps its slot and colour; an account with no
  reading keeps its slot, empty. Each comes from the newest reply of any tab on that account. Under the bars,
  one row per account gives its 5-hour and weekly use and when its 5-hour window resets ("6:40 pm").
  The weekly reset is in the row's tooltip with its date ("Weekly: 27% · resets Dec 21, 5:30 am"),
  since a 240 px panel has no room for both. A segment and a percentage turn amber at the warning percentage and red
  at 100%. Hover a segment to mark its account's row, or a row to mark its segments; keyboard focus
  does the same, and a row's tooltip gives both windows in full ("5-hour: 62% · resets 6:40 pm, in
  2h 10m") and when they came ("as of 12:44 pm"). Use in another terminal, on claude.ai or on a phone
  shows only after the account's next reply in Cerberus, so a row whose reading is over 15 minutes old
  dims, and the line under the rows gives every row's time ("As of 12:44 pm · dimmed: last reading
  11:02 am"). The last numbers are kept in the profiles file (numbers and times only), so a restart
  shows them with their time until a new reply. An account with no reading for the window now running is a grey
  segment, with "reset" in its row's 5-hour column (the next window starts with that account's next
  reply) and "none" in the weekly one; with neither window read, the row says "no reading since 3:10 pm",
  or "no reading yet" until a tab on it has had a reply. An account signed in with an API key never
  reports one, and after a few replies its row says it doesn't report usage.
- **Tokens,** under the rows, starts folded to one line: the range and every account's total ("Today
  $2.81"). Click it to open it, and Cerberus remembers. Open, for **Today**, **7 days** or **30 days**
  (the buttons beside the heading), it lists one row per account with what its tokens would cost at API list prices ("API price
  estimate, not your bill"; a subscription is billed by its plan), then its tokens on one line: "in
  54 · out 14K · cache 2.1M", where cache is cache read and cache write together (hover the line for
  each). An account that used one model in the range names it after the account; one that used more
  gets a line per model with its cost and tokens. A model Cerberus has no price for shows "no price".
  When a new version brings its price, the chat files are read once more to price its earlier replies;
  replies whose chat file is gone stay without one, and so does that model's total while it covers them.
  The counts come from the usage numbers in each
  account's chat files and its subagents' files, read in memory. A chat copied to another account by
  a move counts once, on the account that had it first. Each reply's counts, time and model are kept
  in `usage.db` for 90 days, so totals outlive chats Claude Code deletes; no message text is kept,
  and each reply is known by a hash of its id, not the id. Days follow your computer's time zone.
  The first count reads every chat file changed in the last 90 days once; after that, even after a
  restart, only the lines added since are read. The section reads again every 5 minutes while
  shown.
- **Changes:** one row per repo among the tab's folders, the main folder's first: lines added and
  removed on the branch since it left the remote's default branch (`origin/HEAD`, else `main` or
  `master`), uncommitted and untracked files included. PRs come from the GitHub repo of the remote
  the branch pushes to, in git's order (`branch.<name>.pushRemote`, else `remote.pushDefault`, else
  its upstream's remote, else `origin`), and never from any other remote; with no such remote, or one
  off GitHub, the row says so and lists no PRs. A branch that only tracks a remote other than
  `origin`, such as a template's, lists none either: "This branch tracks template (owner/prompts),
  not origin. No pull requests shown." and no **Create PR**.
  PR rows show `owner/name #15` when that repo's name differs from the folder's. **Create PR**
  opens a shell tab in the folder with `gh pr create --fill --repo github.com/<owner>/<name>` typed; nothing runs until you press
  Enter. The code button beside it opens the folder in VS Code, whose Source Control view shows
  the diff; it shows only when VS Code's `code` command is on `PATH` (on macOS the app in
  Applications also counts). With the [GitHub CLI](https://cli.github.com) signed in, each repo's
  PRs follow its row, newest first: up to 100 drafts and open PRs, however old, and the newest 100 of any state,
  five at a time with **Show more**. A PR row's arrow button opens it on GitHub; its **⋯** menu has **Copy link**, **Dismiss** (hidden until the PR
  changes on GitHub) and, on a draft, **Ready for review**, which asks first and then runs
  `gh pr ready <number>` on that repo. A repo the chat wrote into (from Outputs, a worktree beside the
  tab's folder for instance) gets a row of its own for this session, marked "written by this
  chat", with its branch, changes, PRs and Open in VS Code. Its **⋯** menu has **Add to the tab**,
  which saves it as one of the tab's folders and sends `/add-dir` to a running chat, as Edit
  environment's Add folder does. Every repo
  row's **⋯** menu also has **Worktrees** (below).
- **Skills:** the project's `.claude/skills`, the account's `skills` folder, the skills synced
  from claude.ai (named `anthropic-skills:<skill>`, marked "claude.ai") and the skills of each
  enabled plugin (named `<plugin>:<skill>`, marked "plugin"), with each skill's description. The
  ones the account uses most come first (Claude Code's own count, from the account's
  `.claude.json`, from which Cerberus reads only skill names and counts, the signed-in account and
  organization ids, and the login's email and plan; the email and plan are shown on Accounts and
  never sent anywhere). The star on a row pins it to the
  top for that account. Folding the card, by its title or by the count under the starred skills
  ("12 more"), hides only the skills without a star; with none starred it folds whole. **Shift-click** a skill (or Shift+Enter on it) to type `/<skill>` into the
  chat's input; nothing is sent until you press Enter, and shell tabs get nothing. While Shift is held, the icon
  of the skill under the pointer or with the focus turns into a text cursor where that works. Skills built
  into Claude Code are not listed. Synced skills come from the folder of the organization and
  account signed in now, as Claude Code picks it; if that is unknown, every synced folder is listed.
- **Connectors:** the MCP servers the tab's `claude` would load: the account's user servers, its
  servers for this folder, the project's `.mcp.json`, each enabled plugin's servers (named
  `<plugin>:<server>`), and Cerberus's own `cerberus` server when the tab's chat was started with
  messages between accounts on.
  Only names and kinds are read, never commands, URLs, headers or env values. "Configured" means
  set up, not checked to be running. Connectors added on claude.ai (Gmail, Drive and the like)
  live there and are not listed. The card starts folded; open it once and it stays open.

A plugin counts as enabled the way Claude Code decides it: installed for every folder or for this
one (`plugins/installed_plugins.json` in the config folder), and not switched off in
`enabledPlugins` in the user, project or local settings, the later file winning. From those files
only the plugin switches, where each plugin is installed, and the `syncClaudeAiSkills` switch are
read. Any of these files that exists but cannot be read is named at the end of Connectors.

Nothing runs while the panel is closed. While it is open, git is read when it opens, on a tab
change and every 10 seconds; GitHub is asked about a repo at most once a minute. Connectors are
read again when a chat links to Cerberus for messages or leaves it.

### Worktrees

**Worktrees** in a repo row's **⋯** menu lists every worktree of the repo (`git worktree list`),
the main folder first, each with its branch, its PR's number and state (from the PR list above),
"uncommitted changes" when it has any, and the tabs whose folder or added folder is inside it.

- **Stale** marks a worktree whose work is over (its branch's PR merged or closed, the remote
  branch it tracked is gone, or its folder is already gone) with no uncommitted or untracked
  files and no tab in it.
- **Remove stale (N)**, or **Remove…** in one worktree's **⋯** menu, lists what it will remove
  and asks first. Each is then checked again and removed with `git worktree remove`, never with
  `--force`. Its local branch is deleted only if it is merged: already in the default branch's
  history, or its PR merged at exactly the commit the branch is on (a squash merge). Nothing on
  GitHub changes: no push, and the remote branch stays.
- **Refused, with the reason:** the main folder, a worktree with uncommitted or untracked files,
  one a tab runs in, and one git has locked. "In use" means a tab's folder or added folder; a
  program you `cd` into the worktree from a shell is not seen, and Windows may then stop git
  from deleting the folder itself (its files go, and nothing uncommitted is lost, since a dirty
  worktree is never removed).
- **Open** from a worktree's **⋯** menu: in VS Code, in the file manager, or as a new shell or
  Claude tab there, under the tab on screen and on its account.

- **Remove merged worktrees automatically**, on the Worktrees list of the tab's project repo, is off
  until you turn it on, and is saved per project. On, Cerberus removes the worktrees that are stale
  because their PR merged when you turn it on, when Cerberus starts, and every hour after. It uses
  the same checks as **Remove…**: a worktree with uncommitted or untracked files, or one a tab runs
  in, stays, and so does one whose branch has a commit after the merged one. A worktree whose PR
  was closed, or whose remote branch is gone, is left for you to remove. Each removal leaves a line in the list, "Removed alpha-fix, merged in #12"; the list keeps the
  latest 20 per repo until Cerberus closes. The local branch goes only when merged, as with Remove, and the remote branch never.

The list is read when you open it and again after a removal, and closes when you switch tabs.

### Edit environment

The gear on the Environment card edits the tab on screen. Nothing changes until **Save**.

- **Name:** the tab's title.
- **Folders:** the main folder (**Change…**) and any extra folders (**Add folder…**, and the cross
  to remove one), each with its git branch. A Claude Code or Antigravity tab starts with each extra
  folder as `--add-dir`, every time; shell and Codex tabs have no **Add folder…**. Adding one to a running Claude Code chat also sends `/add-dir <folder>` to it once
  the chat is idle with nothing typed in its input, and the tab says "Added <folder> to the chat"
  (one folder per save; the rest apply on the next start). `/add-dir` is handled by Claude Code
  itself and never reaches the model; it is the only command Cerberus sends with Enter. Removing
  one applies on the next start. A restart types nothing: saved folders go in as `--add-dir`.
  Claude Code asks at every start about an added folder the account hasn't trusted, and that answer
  holds for one session. Open a Claude Code tab on that account in that folder once and accept its
  trust prompt, which Claude Code saves per account and repo, so later starts don't ask. When the
  question shows, a line over the tab says so, with **Open a tab there**; Cerberus never answers it.
- **A new main folder** restarts the tab there. A Claude Code chat is copied to the new folder's
  project on the same account and resumes with `claude --resume`, so it keeps its history; the old
  folder keeps its copy. A shell tab just restarts
  in the new folder. If the restart would end work, the dialog says what and asks first, as closing the tab does.
- **Environment variables** are set for the tab's program each time it starts, under the ones
  Cerberus manages: `CLAUDE_CONFIG_DIR`, `TERM`, `COLORTERM`, `ZDOTDIR`, the variables Claude Code
  sets for its own shells, and any name starting with `CERBERUS_` or `CLAUDE_CODE_MESSAGING_` are
  refused. The dialog shows names only. Values are stored in plain text in `tree.db` (see below)
  and never logged or shown in an error, so keep real keys in your own secret store and reference
  them from there.

### Live cards

Each Claude tab is started with `--settings` pointing at a small file of Cerberus's own (in the app
data folder, `live/tab-<id>.json`) that sets `statusLine` and `hooks`. Claude Code runs the status
line command, the `cerberus-live` helper shipped beside the app, after each reply, and hands it the
status line's JSON. The helper sends the app only the session id, model name, context percentage and
window size, when the prompt cache expires, and the 5-hour and 7-day used percentages and reset times. Prompts, file paths, costs and the
transcript path in that JSON are skipped, never kept or logged. Your settings files are never
written.

The same helper runs as a hook, in the background so the chat never waits on it, after each Write,
Edit, MultiEdit or NotebookEdit, when a turn ends, and when a subagent starts or stops. From those it
keeps only the written file's path, and each background task's id, kind (shell or subagent), state and
subagent type. Commands, file contents, task descriptions and prompts are skipped. A turn's last reply
is skipped too, except in a tab with messages between accounts on: there it is kept in memory, up to
64 KB, for another tab's `read_tab` (below), and goes when the tab closes. Hooks add to any you have;
they never replace yours.

If you have a status line of your own, it still runs and shows: Cerberus's command passes the same
JSON on to it unchanged, and keeps its `padding` and `refreshInterval`. On Windows without Git Bash,
Claude Code runs status lines in PowerShell; there Cerberus leaves your status line alone, and the
Context card says the chat can't report.

**Warn when an account passes N% of its 5-hour limit** (Accounts, under Claude tabs; 90% by
default) shows a popup over the tab that crossed it: "work is at 87%, resets 6:40 pm", with when that reading came ("As of 6:02 pm"). It comes
once per account per 5-hour window. When that tab isn't on screen, or the window isn't focused, the
popup waits for it and, with desktop alerts on, a notification says so. Like the limit popup below, it has one **Move to
<account>** button for each signed-in account below the line, the one with the most of its 5-hour window left
first, as the default (accounts with no reading yet come after the ones with one), and
**Not now**. An account's button moves the chat in one click; nothing moves without it. **Not now**
leaves a small bar over the chat: **Show** opens the popup again, and **Dismiss** hides it until
the next window. A newer reading below the line closes both.

**A big chat whose cache has expired.** Claude keeps a chat's prompt cache for a while (about an
hour on a subscription, five minutes on an API key), and the first reply after it expires rereads
the whole chat. When a Claude tab is idle at its prompt, its context holds 200k tokens or more, and
the cache has expired, it says "The prompt cache has expired: the next reply rereads 412k tokens."
with **Type /compact**, which types `/compact` into the empty input. Cerberus takes the expiry time
from the status line; when Claude Code doesn't report one, it counts an hour idle instead and says
"Idle for over an hour". Nothing is sent: you press Enter, or type something else. The line goes
once you type.

The **Live cards** switch, in the same place, turns all of it off; Claude tabs started after that
get no `--settings` and start as before.

### The file pane

A click on a file in Outputs shows it beside the chat, in the right half where a split's second tab
or a service's output goes; the line between them drags to resize. The file is read only, with
colours for TypeScript, JavaScript, Rust, Python, JSON, Markdown, CSS and HTML, and plain text
otherwise.

- **Diff** shows the change against the file's last commit (git `HEAD`) inline: removed lines in
  red above the added ones in green. A file outside a repo, or one git doesn't track, shows as all
  added.
- The pane reloads when the file changes on disk, about a second after the writes stop, and keeps
  your place in it.
- **Follow** moves the pane to each new file the chat writes.
- **Close**, or Escape while the pane has focus, closes it. Switching tabs, a split of two tabs or
  a service's output closes it too.

A file over 2 MB or a binary file isn't shown; the pane says so and offers **Open in VS Code**.
Claude Code's login token (`.credentials.json`) and prompt history (`history.jsonl`) are never
read, even through a link. The
pane reads only files that chat's own hooks reported writing, and the text stays in the window:
it is never logged or saved.

## The session board and alerts

Each Claude Code tab's row shows what its chat is doing:

| Mark | Means |
|---|---|
| A small spinner | Working on a reply |
| A white dot and a bold title | Waiting on you: it finished its turn while you were on another tab, or it needs your answer to go on. Point at the dot to see which |
| A clock and a time | The last turn hit a usage limit; the time is when it resets |
| A dimmed title | The program exited |

Ctrl+Shift+A (Cmd+Shift+A on macOS) jumps to the next tab waiting on you.

When a chat stops, asks, hits a limit or ends while you aren't looking at it (its tab is hidden, or
the window isn't focused), you get a desktop notification such as "planner · alpha: Finished its turn".
"Needs your answer" means the chat, or a subagent of it, waits for you to approve something, answer a
question or approve a plan. Cerberus only tells you; you answer in the chat itself.
Clicking it opens that tab:

- **Windows:** while it is on screen. Once it has moved to the notification center, a click does nothing.
- **macOS:** on screen or later in Notification Center, by a click on it or on its **Open** button, until Cerberus quits.
- **Linux:** while your desktop still shows or lists it, if the desktop reports clicks.

A click on a notification from an earlier run opens no tab. A notification names only the tab and its
project, never chat text or an account. Turn alerts off in **Accounts > Desktop alerts**.

A Claude tab's state comes from Claude Code's `sessions` file, so this works with live cards off too.
From it Cerberus takes that a prompt is open and since when, never what it asks. A turn that ends with
only a background command left shows as working for up to 30 seconds, so a server left running doesn't
hide its end. This was measured on Claude Code 2.1.358; with a version that doesn't write prompts to
that file, a tab that asks still shows as working. For a limit, Cerberus reads only the error
type and reset time from the chat's last record, and never shows, logs or stores anything else
from a transcript.

## Finding a tab or a chat

`claude --resume` lists only the chats of the folder you are in, on the account you are on. The
search box at the top of the sidebar (or Ctrl+Shift+F, Cmd+Shift+F on macOS) opens one list for
your open tabs, every account's chats and, when Antigravity CLI is installed, its chats too:

- **Open tabs** come first, best match first: each word you type must appear, letters in order
  (`cerpl` finds Cerberus Planner), in the tab's title, project, folder name or account. The matched
  letters are highlighted. With nothing typed, all tabs show. Enter or a click shows that tab.
- **Chats** follow. A chat already open in a tab is listed once, as that tab. Ctrl+K is left to the
  shell, where it deletes to the end of the line.
- Before you type, it lists every chat, newest first. Each row has the chat's title (its summary,
  else its first message), its account, its folder, and when its last message was.
- A chat's title and folder name match the same way as tabs, letters in order. These chats come
  first, best match first.
- Then chats whose text holds **every** word you typed, in any order and case: in the title, the
  folder or what you and Claude wrote. Tool calls, their output and Claude's thinking are not
  searched. A chat whose title or folder holds every word comes before one where they are only in
  its messages, an exact match before a typo, then the newest.
- Only when no chat holds every word, **Close matches** lists the chats holding most of them,
  under their own heading.
- One letter filters the open tabs only; chats are searched from two letters on.
- A word of five or more letters and digits also finds a word one typo away: one letter added,
  missing, changed, or two neighbours swapped, so `authentcation` finds `authentication`. Shorter
  words, and words with other characters such as a path, must appear as typed. An exact match ranks
  above a typo.
- A row says where it matched: "title" or "folder" beside the title, or a line around the match
  in its messages, with your words highlighted, typos included.
- Paste a chat's id, alone or as `claude --resume <id>`, and the list shows just that chat on
  whichever account has it, so a resume that failed in a shell tab is one paste away.
- Arrow keys move, Enter (or a click) opens, Escape closes.
- **Opening** a chat that is already in a tab switches to that tab. Otherwise a new Claude tab starts
  on the chat's own account, in its recorded folder, inside the project that holds that folder (or a
  new one), and resumes the chat. If the folder is gone, it says so and offers **Choose a folder**,
  which copies the chat to the folder you pick (as Edit environment's move does) and resumes it there.

**Antigravity chats are found by title only**, not by what was said in them, and the dialog says so.
They sit among the others, matched and ordered the same way, with "Antigravity CLI" where a Claude chat has its
account and folder. Paste a chat's id, alone or as `agy --conversation <id>`, to find that one.
The newest 5,000 Antigravity chats are searched; an older one isn't found, by title or by id.

- When you open the dialog, Cerberus runs `agy conversations list` once and reads each chat's id, title and
  time. Claude's results don't wait for it. If it fails or takes more than 10 seconds, the dialog says
  "Antigravity chats couldn't be listed." An `agy` too old to have the command isn't asked.
- **Opening** one that is in a tab goes to that tab. Otherwise Cerberus asks which project to open it in, with the
  one on screen first, because that list doesn't say which folder a chat belongs to. Antigravity goes on
  working in the chat's own folder and can use the project's folder as well, though its header names only the
  project's. If the chat's own folder is gone, the chat opens but its commands fail until the folder is back.

The search reads each account's `projects` folder on a background thread, and results come in as
they are found; each new keystroke stops the last search. Nothing it reads is written anywhere,
logged or kept: it lives in memory while the dialog is open and is dropped when it closes, Antigravity's titles
included (a list `agy` is still printing is dropped once it ends, within 10 seconds). What you type in the box isn't
saved either.
`history.jsonl` is never read.

## Moving a chat to another account

Right-click a Claude Code tab and pick **Move to `<account>`…** to move its chat to another
of your accounts, for example to keep work and personal chats apart. If the chat is running,
Cerberus asks before closing it, and the row says "Moving to `<account>`…" until it lands. Closing
it also ends what the chat left running, such as its background shells, as Claude Code does on a
normal exit; only processes started by that chat are ended. The limit and low-limit popups'
**Move to** run the same steps. The chat resumes in the same tab, in its place and split, and the
terminal keeps what it showed, scrolled where it was, until the resumed chat draws.

On a tab whose chat ended (now a shell), the item reads **Move the ended chat to
`<account>`…**: it moves that tab's ended chat, which is the last `claude` you ran in its shell if
that chat was saved, and asks first since the move closes the shell. While a `claude` you typed
in the shell runs, the tab offers **Move to `<account>`…** for that chat, as any running chat.

Cerberus copies the chat's file, and its folder of subagent chats, into the other account's
folder under a temporary name, renaming it once complete, then reopens the tab there with
`claude --resume`. The original stays on the first account. When the other account already has an
older copy, it is kept as `<id>.jsonl.cerberus-old`, never deleted. It refuses when the other
account is signed out or has that chat open right now. A tab left on a removed account that has no
chat yet starts a new one on the account you pick. On any failure the tab stays where it was
and a popup says why; in the rare case that putting the older copy back fails too, the message says part of
it stays under a `.cerberus-old` name. The copy moves files only; Cerberus never reads what is in
them.

### When a chat hits its limit

When a chat hits its usage limit, from Claude Code's limit message or its 5-hour meter at 100%, a
popup says so ("Work is out until 7:18 am"), once per chat per limit window, with a desktop
notification when the tab isn't shown. Under "Move planner to:" it has one button per signed-in
account below the warning line, the one with the most of its 5-hour window left first, as the default,
and **Not now**, which leaves the tab
as it is. An account's button runs the same move as above, without a second confirm (the popup's
click is it). Once the moved chat is
ready, `continue` is typed into it for you to send, so Claude carries on with the request that hit
the limit. The limit record copied with the chat belongs to the old account, so the moved tab shows
no limit until the new account hits its own. A move from the low-limit popup types it too; a move from the tab's menu doesn't.

A move between accounts of two organizations adds "Other organization: Claude rereads the chat,
so it starts slower." to its confirm and to the limit popup: Claude can't reuse the chat's earlier
thinking there. Moving back restores it.

Cerberus never switches accounts by itself: using several accounts to get around usage limits
automatically is against Anthropic's Usage Policy, so every move waits for your click.

## Messages between accounts

Claude Code's own `SendMessage` reaches chats on the same account only. Cerberus lets a Claude Code
tab message a Claude Code tab on another of your accounts, and every message waits for you.

- **Sending.** Each Claude Code tab gets a `cerberus` MCP server with four tools: `list_tabs` (the
  Claude Code tabs on your other accounts, with their ids), `send_to_tab`, `wait_for_tab` and
  `read_tab`. Ask a chat to message another tab and it calls `send_to_tab`; the call waits while you
  decide.
- **Waiting and reading.** `wait_for_tab` waits until a tab from `list_tabs` is idle at its prompt,
  or until its timeout passes (600 seconds unless the chat asks for another, an hour at most), and
  says which. Right after a message lands in that tab, it first waits for the turn the message
  starts. `read_tab` returns that tab's last finished reply, up to 64 KB; for a few seconds the tab
  shows "Read by `<tab>`" in its top bar. Neither types or sends anything in the other tab.
  Unlike `send_to_tab`, they are not allowed in advance, so Claude Code's own permission rules
  apply to them. A reply is there only when the tab has live cards on.
- **Approving.** A popup shows the sending tab, the target tab, each with its account colour, and
  the whole message in a box you can edit. **Approve**, **Approve edited** or **Reject**. Nothing
  approves by itself, there is no "always allow", and Escape stays with the terminal. Several
  messages wait in the order they came, with a count. The sending chat is told what happened:
  delivered, delivered as you edited it (with the new text), rejected, or waiting for Enter.
- **Delivery.** An approved message goes into the target chat's own Claude Code inbox, so it
  shows there as "Message from @<account>-<tab>" and the chat reads it as a message from another
  session, not as your words. When that isn't possible, Cerberus types the message into the
  target's input box instead, never pressing Enter: you press Enter there to send it, and the popup
  says so. If the target is a shell tab whose `claude` has exited, the message fails with "the target
  chat has ended" and nothing is typed. Nothing is typed into a chat that waits for your answer either, since the
  text could pick one: answer its question first, then approve or type it in. If the inbox took the message but the tab hasn't shown it within 5 seconds (a long turn,
  say), the popup says it may still arrive and offers **Type it in instead**. Nothing is typed
  unless you click it, but the inbox copy can still show after you do: check the target chat
  before pressing Enter, or the message arrives twice.
- **Both chats side by side.** Every delivered message opens or keeps the split of its two tabs:
  approved, approved as edited, typed into the input box, or typed in later with **Type it in
  instead**. A new split puts the sender on the left; a reply between the same two keeps their
  sides. A reject, a cancel or a failed delivery never changes the split. It stays as described in
  [Projects and tabs](#projects-and-tabs): hidden while another tab shows, back with either of its
  tabs, until **Close split** or either tab closes. The reply takes the same road and the same popup.
- **Cancelling.** Esc in the sending chat stops its call and the message leaves the popup. A closed
  target tab or a restart ends a waiting message, and the sending chat is told it wasn't sent. If
  the sending chat closes or its helper ends (killed or crashed), its message leaves the popup, which
  says the sending chat is gone.
- **Notes.** A tab whose messages can only be typed in shows "messages: prefill only" in the top
  bar, and its tooltip says why: Claude Code older than 2.1.317, a Claude Code that reports no inbox,
  or macOS, where inbox delivery isn't checked yet. A newer Claude Code is tried directly; a message
  it doesn't show in time falls back to **Type it in instead**. "messages off" means the tab's helper
  didn't start within 10 seconds, or ended.
- **Turning it off.** **Accounts > Messages between accounts.** Off, Claude Code tabs start exactly
  as before. A change applies to Claude Code tabs started after it. Your own MCP servers load either
  way.

How it works: Cerberus starts each Claude Code tab with `--mcp-config=<app data>/mcp.json` and
`--allowedTools=mcp__cerberus__send_to_tab`, beside your own MCP servers. The server is
`cerberus-mcp`, installed next to the app. It reaches the app over a local pipe that only your user
can open, with a random token per tab handed over in the tab's environment, never written to disk.
The message text stays in memory: Cerberus never logs it or saves it. Delivery into the inbox uses
the token Claude Code gives its own child processes; Cerberus reads no credentials, key files or
transcripts for it.

## Services

A service is a background program Cerberus keeps running for you, such as a cloudflared tunnel or
a dev server, without a tab of its own. They are listed under **Services** at the foot of the
sidebar; click the title to fold the list (kept across restarts).

- **+** adds one: a name, the command, a folder (your home folder if none), a shell (the Shell
  setting's unless you pick one), **Start with Cerberus** and **Restart if it stops** (on by
  default). **Start from** fills the form: **cloudflared tunnel** asks for a local port and fills
  `cloudflared tunnel --url http://localhost:<port>`; **Dev server** fills `npm run dev`.
- Each row has a dot for its state: green running, amber starting or restarting, red crashed,
  hollow stopped. Its **⋯** menu has Start or Stop, Restart, Show output, Edit and Remove (which
  asks first, and stops it).
- **The address**: for a tunnel, the first `https://….trycloudflare.com` it prints; for anything
  else, the first `http://localhost:<port>` or `http://127.0.0.1:<port>`. Click it to open it in
  the browser, or **Copy** it. A restart finds it again.
- **Show output** (or a click on the name) shows what it printed beside the tab on screen, read
  only. With nothing to show, a stopped service says that it isn't running and offers **Start**.
  The last ~5,000 lines are kept in memory only: never written to disk or logs, and gone when Cerberus closes.
- **Restart if it stops**: after an exit you didn't ask for, it starts again in 1 s, then 2, 4, up
  to 30 s. Five exits within two minutes mark it **crashed**, with a **Restart** button, and it
  isn't tried again until you click.

A service runs in a hidden terminal, in the chosen shell and folder, with the same `PATH` a shell
tab gets. Stop ends everything it started, not just its shell (its own job object on Windows, its
process group on macOS). **Closing Cerberus stops every service**, as it ends tabs; the ones marked
**Start with Cerberus** start again the next time it opens. Services are kept in `services.json`
in the app's data folder, the commands with them, so a token in a command is stored there as a
tab's variables are in `tree.db`; it never appears in the list, logs or error messages.

## `cerberus open`

The project matches by name, then the same name in any case, then its folder's name; the tab by
title the same way. Words after `open` are joined, so `cerberus open my app/planner` needs no
quotes. A running Cerberus answers from its open window; otherwise the saved file is read. A
match by folder name says so: `Opening alpha (its folder is cerberus)`. The command talks only to
the installed Cerberus, never to a build with another identifier. `cerberus open` with no name
prints the usage and each project with its tab count, and exits with 2.

Exit codes: 0 opened, 1 no match or more than one (it lists them), 2 bad usage. Only project
names, folders and tab titles are printed, never chat content. With no arguments it starts the
app or brings it forward.

`cerberus` is a small console command beside the app, so a shell waits for it and sees what it
prints. The Windows installer adds it as `cerberus.com` in `%LOCALAPPDATA%\Cerberus`, on your
`PATH`. On macOS it is `Cerberus.app/Contents/MacOS/cerberus-cli`: **Install `cerberus` command**
in **Accounts** links it as `~/.local/bin/cerberus`, replacing an older link but never a file of
your own. If `~/.local/bin` isn't on your login shell's `PATH`, it shows the line to add to your
shell's startup file; Cerberus never edits that file itself. It refuses while Cerberus runs from
the disk image. On Linux the .deb puts it in `/usr/bin/cerberus-cli`, and the same button links it
as `~/.local/bin/cerberus`; it refuses from an AppImage. In a dev build the command is
`src-tauri/target/debug/cerberus-cli`.

## Programs and environment

| Program | What runs |
|---|---|
| Claude Code | `claude` from `PATH` |
| Antigravity CLI, Codex CLI | `agy` and `codex` from `PATH` or their install folders, listed only when found |
| PowerShell (Windows) | `pwsh` from `PATH`, else Windows PowerShell |
| Git Bash (Windows) | `bin\bash.exe` under Git's install folder |
| Shells (macOS) | Your login shell first, then `/bin/zsh`, `/bin/bash` and Homebrew's `fish`, then each other installed shell in `/etc/shells`, each with `-l` |
| Shells (Linux) | The same list. A shell reached by two paths (`/bin/bash` and `/usr/bin/bash`) is listed once, and `tmux`, `screen`, `rbash` and `nologin` are left out |

A tab under an account other than the default gets `CLAUDE_CONFIG_DIR` set to its folder, so
`claude` there, or typed in a shell tab, runs on that account. The variables a Claude Code session
sets for its own shells (`CLAUDECODE`, `CLAUDE_CODE_SESSION_ID` and the like, with their
`NO_COLOR`) are removed, so a tab runs the same however Cerberus was started. Settings such as
`CLAUDE_CODE_USE_BEDROCK`, and a `NO_COLOR` of your own, stay.

Selecting text copies it; on macOS Cmd+C copies it again. Ctrl+V pastes text (Cmd+V on macOS). In
Claude Code, Alt+V or Ctrl+V pastes an image (Cmd+V or Ctrl+V on macOS, Ctrl+V on Linux).

**Copying in full-screen Claude Code** (`/tui fullscreen`). Claude Code takes the mouse there and draws its
own selection. Drag over the text: it is copied when you let go. With **Copy on select** off in `/config`,
select the text and press Cmd+C on macOS, or Ctrl+C elsewhere. Cmd+C never stops Claude
and types nothing when nothing is selected; Ctrl+C with nothing selected does stop Claude. In Antigravity
CLI, Codex CLI and a shell's full-screen programs, Cmd+C copies only a selection the terminal made.

**Links.** Right-click an `http` or `https` link in a tab's terminal for **Copy link** and **Open link**, on macOS with
Ctrl+click too. The menu shows the address, which for a link behind other text is where it really
goes. A link a program broke over two lines by itself is read only as far as the first line. A
right-click anywhere else does what it did before.

**Scrolling full-screen Claude Code.** Claude Code decides how far each turn of the wheel goes. Run
`/scroll-speed` in the chat to change it. On macOS Cerberus sends it one step for each line the wheel or
trackpad travels, at most three at a time.

## Suggestions in shell tabs

As you type in a shell tab, a grey suggestion from your history appears after the cursor, and the
Right arrow accepts it. Cerberus doesn't draw these itself: it turns on what each shell already
has, through environment variables and startup files only, and your own config still loads first.
Cerberus never types into the shell.

| Shell | What it gets |
|---|---|
| zsh (macOS) | `ZDOTDIR` points at a folder Cerberus writes. Its `.zshenv`, `.zprofile`, `.zshrc` and `.zlogin` each run yours, from your own `ZDOTDIR` or else your home folder, and then the `.zshrc` puts `ZDOTDIR` back and loads a bundled [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions) v0.7.1. If your config already loads zsh-autosuggestions, it isn't loaded twice. Your history file stays where it was |
| PowerShell 7 (`pwsh`) | After your profile, `Set-PSReadLineOption -PredictionSource History`, but only when PSReadLine is 2.1 or newer and predictions are off. A prediction source you already chose is kept |
| Windows PowerShell 5.1 | Nothing changes: it ships PSReadLine 2.0, which has no predictions. Install PowerShell 7, or PSReadLine 2.1 or newer, to get them |
| fish | Nothing: fish suggests by itself |
| bash and Git Bash | No suggestions yet |

The setting is **Accounts > Suggestions from history**, on by default, and applies to shell tabs
started after you change it. Off, shells get no suggestions. zsh still starts through the files above, and
bash through one of its own (`shell/bash/start.bash`) that runs yours as a login bash does: both then put
Cerberus's `claude` and `agy` first on `PATH`. Claude Code tabs never get it;
a tab whose chat ended and became a shell does. A shell tab started with its own command or
script (`pwsh -c ...`) is left alone, and so is the login shell Cerberus reads `PATH` from at
start on macOS.

## macOS notes

- Opened from Finder or the Dock, an app gets a short `PATH`. Cerberus reads `PATH` from your
  login shell once at start, so `claude` is found wherever your shell finds it. Tabs get a UTF-8
  locale when macOS gives none.
- Cerberus's default keys use Cmd, so Ctrl keys reach the terminal, except Ctrl+Tab and Ctrl+Shift+Tab,
  which switch tabs as in Terminal.app. Option works as Meta, so
  Option+B, Option+F and Option+arrows move by word in a shell.
- In a terminal, Cmd+Left and Cmd+Right go to the start and end of the line, Cmd+Backspace
  deletes to the start, Option+Backspace deletes a word, Cmd+K clears the screen and scrollback,
  Cmd+C copies the selection and Cmd+A selects all, with the bytes Ghostty sends. They are sent only when you press them.
- The **Cerberus** menu has **Check for Updates…** and **Settings…** (Cmd+,), which shows **Accounts**.
  They do nothing during first setup or while a dialog, menu or question is open.
- The terminal font is SF Mono, falling back to Menlo, in regular and bold alike.
- If `xattr` isn't an option: open Cerberus once, close the warning, then choose **Open Anyway**
  in **System Settings > Privacy & Security**. (Right-click > Open stopped working in macOS 15.)
- Windows only: the installer, its `PATH` entry and the uninstaller.
- The macOS build is built and tested in CI, and is in its first hands-on testing.

## Linux notes

The Linux build is a preview: built and tested in CI on Ubuntu, and run on Ubuntu 26.04 under
WSLg, but not yet on a full desktop.

- Keys are the Windows ones (Ctrl+Shift+T, Ctrl+Shift+W and so on); there is no Mac remapping.
- Opened from a desktop launcher, an app may get a short `PATH`. As on macOS, Cerberus reads `PATH`
  from your login shell once at start (bash when `SHELL` is unset).
- The terminal font is DejaVu Sans Mono, falling back to Ubuntu Mono and Liberation Mono.
- **Install `cerberus` command** in **Accounts** links `~/.local/bin/cerberus` to the .deb's
  `/usr/bin/cerberus-cli`. An AppImage can't link it, since its files are gone once it closes.
- A tab's processes are read from `/proc`. Messages between accounts use a socket in your
  session's runtime folder (`$XDG_RUNTIME_DIR`), never the shared `/tmp`, and every socket is
  yours alone (0600).
- As on macOS, a tab's programs get a hangup when its terminal closes, a crash included.

## Updates

**Accounts > About** shows the version you run and **Check for updates**. The same item in the gear's
menu, and **Cerberus > Check for Updates…** on macOS, go there and check. Cerberus asks GitHub when
you press one of them, and on start only if you said yes to that. It puts that question to you once,
in a card in the top right corner; until you answer Yes, nothing is checked. After a Yes it checks at
most once a day, a failed check included, and says nothing unless there is a new version. Then a card
offers **Review**, which opens it in About, **Later**, and **Don't show again**, which turns the check
off. **Check when Cerberus starts** in About turns it on or off at any time. Nothing downloads or
installs until you go through the two steps below.

**What's new in this version**, under the version in About, opens the release notes of the version you
run. They are part of the app, so nothing is asked of the network. After an update, the first start
says once that Cerberus was updated, in a card in the top right corner: **What's new** opens those
notes and **Close** puts the card away.

A check reads `latest.json` from the newest published release of
[Amritesh-878/Cerberus](https://github.com/Amritesh-878/Cerberus/releases), and carries no account,
tab or usage data. Drafts and prereleases are never offered.

When there is a newer version, it shows with its own release notes, under its number, and updating takes two steps.
**Update to** the version says what a restart ends: your tabs come back and resume their chats, but
text you haven't sent is lost, anything running in a shell tab ends, and running services stop.
It counts what is running now, such as "1 chat still working, 2 background tasks".
**Restart and update now** downloads it, checks that it is signed with Cerberus's update key
(anything else is refused and nothing is installed), installs it and starts Cerberus again.

You can leave Accounts while it downloads: the top bar shows the progress, and a click on it goes
back. If a tab, a service, a command, a background task or a chat's turn starts meanwhile, Cerberus asks again before it restarts, with a card
in the top right corner; a failed update shows there too. A check with
no answer in 30 seconds, or a download that brings nothing for 60, fails and can be tried again.
On Windows the installer shows its progress window while it replaces the app.

Updates work for the Windows setup, the macOS app and the Linux AppImage. A .deb or AUR install says
"Installed by your package manager. Update it there.", and never asks or checks. Versions without the button need one new
install by hand.

## Where data lives

| | Windows | macOS | Linux |
|---|---|---|---|
| Accounts and settings (`profiles.json`) | `%APPDATA%\com.cerberus.terminal` | `~/Library/Application Support/com.cerberus.terminal` | `~/.config/com.cerberus.terminal` |
| Saved tabs (`tree.db`) | same folder | same folder | same folder |
| Services (`services.json`) | same folder | same folder | same folder |
| zsh and bash start files (`shell/zsh`, `shell/bash`) | same folder | same folder | `~/.local/share/com.cerberus.terminal` |
| MCP config for messages between accounts (`mcp.json`) | same folder | same folder | `~/.local/share/com.cerberus.terminal` |
| Status line settings for live cards (`live/tab-<id>.json`) | same folder | same folder | `~/.local/share/com.cerberus.terminal` |
| Token counts per reply (`usage.db`) | same folder | same folder | `~/.local/share/com.cerberus.terminal` |

Uninstalling on Windows keeps this folder unless you tick the box to delete the app data. A
damaged `profiles.json` is kept as `profiles.json.bad` and the app offers to start fresh; one a newer
version wrote, or one that can't be opened, is left as it is, with what to do about it.
A damaged `usage.db` is kept as `usage.db.unreadable`, with its `-wal` and `-shm` files, and the last 90
days are counted again from the chat files still there.

## Building from source

The README's "Build from source" has the commands. The app installs its JS packages with pnpm
(`pnpm install --frozen-lockfile`), which runs no package's install script. CI runs `cargo audit`,
where any vulnerability fails the build, and `pnpm audit --prod --audit-level high`, which checks the
shipped JS packages only and fails at high severity or above. Accepted upstream warnings are in
`src-tauri/.cargo/audit.toml`.
