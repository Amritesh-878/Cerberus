# What Cerberus reads and stores

There is no Cerberus server, no telemetry and no Cerberus account. Your chats stay on your computer and with the AI you already use.

## What it never reads

- **`.credentials.json`**, which has your login tokens
- **`history.jsonl`**, which has every prompt you've typed
- the settings, sign-in and history files of Antigravity CLI and Codex CLI

## What it reads

From these files, Cerberus takes only what the tables name. It drops the rest, such as the keys, commands and addresses of your MCP servers.

### In each account's folder

| What | Why | What it keeps |
|---|---|---|
| Your chats | To search them, count tokens and see when a limit resets | Token counts, prices, times, accounts and model names, for 90 days. Each chat file's path, size, date and how far it was read, until the file is gone |
| `sessions/*.json`, which Claude Code writes for each running chat | To see which chat a tab runs and whether it's working or waiting for you, and to deliver messages to it | The chat's id and folder, with its tab |
| `.claude.json` | To show who is signed in and on which plan, to sort your skills by use, and to list the names and types of your MCP servers | Nothing |
| `settings.json` | To see which plugins and skills are on and when old chats get deleted, and to keep your status line working | A copy of your status line setting |
| The list of installed plugins, and each plugin's `plugin.json` and MCP server file | To list what they add: skills, and the names and types of servers | Nothing |
| The top of each `SKILL.md` | To list your skills by name and description | The names of the ones you star |

### In your projects

| What | Why | What it keeps |
|---|---|---|
| `.claude/settings.json` and `settings.local.json` | To see which plugins are on, and to keep your status line working | A copy of your status line setting |
| `.claude/skills` and `.mcp.json` | To list the project's skills, and the names and types of its MCP servers | The names of the skills you star |
| Your repos, through `git` | To show branches, changes and worktrees | The pull requests you hide, by repo and number |
| New files that git doesn't track or ignore yet, up to 200 of 1 MB each | To count their lines for **Changes** | Nothing |
| A file that a chat wrote, when you open it | To show it beside the chat | Nothing |
| The Markdown files in your tasks folder | To list each task by its first heading | The task you started and where its handoff goes |

### From other programs

| What | Why | What it keeps |
|---|---|---|
| Claude Code's status line and hooks | To give a chat its notes, and for the context, usage, written files and background tasks in the panel, the chat's name on its tab, and the last reply that another chat can [read](messages.md#wait-for-another-chat) | The last usage numbers |
| `claude auth status` | To show if an account is signed in, with its email, organization and plan | Nothing |
| Antigravity's status line | To resume its chat and show its usage | The chat's id and folder, and the last usage numbers |
| Antigravity's hooks | To show the files a chat wrote and its background tasks, and to know when it works | Nothing |
| Antigravity's lists of chats, plugins and MCP servers, from `agy` | To find chats by title and fill the panel | Nothing |
| The programs running on your computer | To tell which chat runs in which tab, and what closing a tab would end | Nothing |

If you pick **Search in Antigravity**, `agy` gets the words you typed. Cerberus sees only which chat you open there.

During setup and in Settings, Cerberus also looks in your home folder for `.claude` folders that you could import. It reads the `.claude.json` of each one to show who is signed in there.

On a Mac or Linux, Cerberus starts your login shell once when you open it from the desktop, to find out where your programs are.

Your settings files stay as they are, with one exception. If you press [Keep them](accounts.md#keep-your-old-chats), Cerberus changes how long that account's chats are kept.

When you move a chat, Cerberus copies its file without reading what's in it. The text of a message between accounts is never saved.

## The checklists and notes

A chat's [checklist](panel.md#keep-a-checklist) and [notes](panel.md#write-notes-for-a-chat) are text that Cerberus saves, and only what you or the chat put there. The only other text it saves from a chat is a [service](services.md#ask-claude) that the chat asked for and you approved: its name, command and folder, in `services.json`.

- **What it stores:** each item's text and label, its number, its place in the list and whether it's ticked, and the text of the notes, with the chat's id. For a chat that no tab has open, it also stores how many days that has been, and the days it counts from. Before a chat's first message, all of it is stored with the number of its tab instead.
- **Where:** in `tree.db`, with your tabs, as plain text on this computer. When you remove an item or change the notes, the old text is overwritten in the file. Don't put passwords or keys there.
- **When it goes:** an item or the notes when you or the chat remove them, and everything of a chat once no tab has had it open for at least 30 days. That can be longer if you don't use Cerberus for a while, since a longer break counts as a week. What was written before a chat's first message goes with its tab, once you can't [bring the closed tab back](tabs.md#bring-a-closed-tab-back) any more.
- **Where it's sent:** the notes go to Anthropic as part of the chat, by themselves: after a compaction, when you resume the chat, and with your next message once you've changed them. The checklist goes there only when Claude reads or changes it, and then the whole list does. Claude Code keeps both in the chat's own file. In an Antigravity tab both go to Google instead, at the same moments, and `agy` keeps them in its chat history.
- **Who sees it:** only that chat, and programs it starts, can read or change the list and the notes through Cerberus.

To give the notes at the right moment, Claude Code starts a small program of Cerberus's with each message and each time a chat starts, is resumed or was compacted. The program also gets your message from Claude Code, but it doesn't keep it or pass it on. It only asks Cerberus for the notes of that chat.

Antigravity gets a folder of Cerberus's own for this, and for the checklist and the services: `live/antigravity`. It holds two settings files and none of your text. `agy` sees the folder as part of the chat's workspace and keeps its path in its own log and chat history.

Through this folder, `agy` starts the small program before each step of Gemini, when a turn ends, and after Gemini wrote a file, ran a command or started a subagent. The program gets your message, the file's text, the command and its output from `agy`, and drops them. Cerberus only hears these things, and keeps them in memory until you close it:

- before each step, that it starts and whether it is the first of its turn
- when a turn ends, and whether something it started still runs
- the path of a written file
- for a background command, once it ends: the id of its tool call, Gemini's short summary of it, its exit code and how long it ran
- for a subagent that starts, its name and the id of its chat
- with each of these, the time, the id of the tab's chat, and the id of the subagent's own chat if it comes from one

If `tree.db` is damaged, Cerberus starts without tabs, lists or notes and keeps the old file beside it as `tree.db.bad`. It never deletes that file. If it can't open `tree.db` or read the lists in it, it leaves them alone and switches checklists and notes off until the next start.

Cerberus 1.3.0 kept one list per tab in `checklists.json`. The first start of a newer version gives each list to the chat of its tab and deletes that file. If the file is damaged, or your tabs are gone, it keeps it as `checklists.json.bad`. If it can't open the file, it leaves it where it is and switches checklists off until the next start.

## The services

A chat can use the [services](services.md#ask-claude) of its own project through Cerberus.

- **What it can read:** each service's number, name, state and address, why its last start failed, and the last lines it printed, up to 200. Of the services in other projects it learns only how many there are, and if it asks for a name that one of them has, it can tell that the name is taken. When it asks for a new one, it also learns which shell yours run in.
- **What it is never told:** a service's command. Where the output repeats the command, or something in it that looks like a token or a password, Cerberus puts `[hidden]` in its place. That can't catch everything: whatever else a service prints, the chat can read.
- **Where it goes:** what Claude reads goes to Anthropic as part of the chat, and Claude Code keeps it in the chat's own file. So does the command of a service that Claude itself asks for. What Gemini reads or asks for in an Antigravity tab goes to Google, and `agy` keeps it in its chat history. That happens only when Gemini uses one of these tools, and Antigravity asks you first unless you've allowed that tool.
- **After a start:** whoever starts a service also hears what came of it within 30 seconds: its address, its last 20 lines if it stopped by itself, or why it didn't start. If there was none of that by then, the answer only says that the service is running and has printed no address so far. What happens later, a chat learns only by looking.
- **Who else can ask:** programs that a chat starts can use the tab's key to Cerberus too. They can read, start and stop the same services, without Claude Code or Antigravity asking you. A new service still needs your click.

A request that waits for you is kept in memory only.

## What Gemini learns of your Claude chats

With [messages](messages.md#from-gemini-to-claude) on, Gemini in an Antigravity tab can write to your Claude Code tabs, and they can write to it. What it is told goes to Google, and `agy` keeps it in its chat history.

- **Without asking you in Cerberus:** the list of your open Claude Code tabs that take messages, in all projects: each one's number, the names of its project and tab, and whether it's busy. It gets the same of your other Antigravity tabs, and it can wait for one of those and hear when it's done. Accounts aren't named: Cerberus leaves the account out of the name a tab gets by itself. A name you gave a project or a tab goes to Google as you wrote it, but if a tab's name has a ` · ` in it, only the part before that goes. A task's tab keeps its whole name while the part before the ` · ` is the task's own, such as `TASK-025`. Antigravity asks you first unless you've allowed the tool.
- **Once you approve a message to a Claude chat:** the latest reply that this chat has finished since then, whenever Gemini looks, up to 64 KB of it. That ends when either tab goes on to another chat, when you switch messages off, and when you close Cerberus. Gemini also gets your changes to its message.
- **Once you approve a message to Gemini:** that message, with the tab's number and the names of the project and tab it's from. Cerberus doesn't name the account there.
- **Never:** what you write in the Claude chat, and what Claude does between its replies, unless a reply repeats it.

Programs that Gemini starts can use the tab's key to Cerberus too, with the same limits.

## What goes over the network

- **GitHub's releases page**, when you check for updates or have said yes to automatic checks
- **your own `gh` command**, for the list of pull requests, and to mark a draft as ready for review once you confirm it

## Turn off the live cards

Cerberus starts each Claude tab with a small settings file of its own that adds the status line and hooks. Your own status line and hooks keep working beside it.

You can switch off **Live cards** in Settings if you don't want that. Context, usage and written files then stop updating, and Claude Code tabs don't show their chat's name. The settings file then holds only the hooks that give a chat its notes.

In an Antigravity tab, the status line and the hooks still run. Cerberus needs them to resume the chat, show if it's working, and give it its notes and messages. It keeps nothing of them for the cards then.

## Where it stores things

| System | Folder |
|---|---|
| Windows | `%APPDATA%\com.cerberus.terminal`, and `%LOCALAPPDATA%\com.cerberus.terminal` for the window's own files, such as its cache |
| Mac | `~/Library/Application Support/com.cerberus.terminal` |
| Linux | `~/.config/com.cerberus.terminal` and `~/.local/share/com.cerberus.terminal` |

In there you'll find `profiles.json` (accounts and settings), `tree.db` (your tabs and your chats' checklists and notes), `services.json`, `usage.db` (token counts) and `live` (the settings file each Claude tab starts with, which has the copy of your status line setting). The variables you set for a tab and the commands of your services are in there as plain text.

[Uninstalling Cerberus](install.md#uninstall) leaves these folders unless you delete them.
