# Antigravity and Codex

Cerberus also opens tabs for Google's Antigravity CLI (`agy`) and OpenAI's Codex CLI (`codex`). If you don't have them, the new tab box shows how to install each one.

You sign in to them inside their own tabs. Cerberus never signs in for you, and it doesn't read their settings or chat files. To find an Antigravity chat, it asks `agy` for the list of your chats and their titles.

## What works in each

| | Antigravity CLI | Codex CLI |
|---|---|---|
| The tab resumes its own chat | Yes | No, use `/resume` in Codex |
| Marks and alerts in the sidebar | Yes | No |
| Context and usage limits | Yes | No |
| Written files and background tasks in the panel | Yes | No |
| Skills and MCP servers in the panel | Yes | No |
| Start a task, and its handoff | Yes | No |
| Find a chat | By title, or in Antigravity's own search | No |
| Write to a Claude Code tab and read the answer | Yes | No |
| Get messages from other tabs | Yes | No |
| A checklist and notes in the panel | Yes | No |
| Gemini uses the checklist and your services | Yes | No |

Shift+Enter makes a new line in both.

## Good to know about Antigravity

There's one Antigravity sign-in per computer, so these tabs have no account and can't be moved to another one.

Cerberus follows the chat through Antigravity's status line, so your own status line is hidden in these tabs. If you'd rather keep yours, run `agy --settings <your file>` in a shell tab. Cerberus won't follow that chat.

If Cerberus says that your Antigravity CLI is too old, update it. The tab still opens, but it can't resume its chat.

### Whether you trust a folder

Antigravity asks whether you trust a folder when you open a tab there for the first time. It remembers a Yes, and a No closes it. A folder inside one you trust counts as a new folder, so it asks again there, for a new worktree too. Cerberus shows a note about this while the question is on screen, and never answers for you.

### Add a folder to an Antigravity chat

Click the gear on **Environment** and add the folder, as in a [Claude Code tab](panel.md#change-a-tabs-folders-or-variables). Cerberus types `/add-dir` with the folder into the chat and presses Enter.

It does that only when the chat is idle, its input is on screen and empty, and nothing was typed for two seconds. Enter follows only if the input then shows that command and nothing else. Until then, a note says what it waits for:

- Gemini is still working
- Antigravity is asking you something
- there's text in the input
- a menu or Antigravity's list of chats has taken the input's place

The note changes when the reason does, and goes once nothing is left to wait for.

If you press a key after the command is typed and before Cerberus presses Enter, it leaves the command in the input for you: press Esc, then Enter to add the folder, or clear it. If Antigravity is slow to show the command, the note says so, and Cerberus waits instead of typing it again.

The folder is saved in any case, and the chat gets it again each time it starts. If you remove the folder while it waits, it isn't typed.

### Notes, checklist, services and messages in an Antigravity chat

An Antigravity tab has [notes](panel.md#write-notes-for-a-chat) and a [checklist](panel.md#keep-a-checklist) like a Claude Code tab, and Gemini can read and change both. It can also see your project's [services](services.md#ask-claude), start, stop and restart them, and ask you for a new one. It can also [write to your Claude Code tabs](messages.md#from-gemini-to-claude) and read the answers, once you've approved the message, and [get messages](messages.md#to-gemini) from Claude and from Gemini in other tabs.

Antigravity asks you before Gemini uses any of this. There are eleven tools, seven of them without messages, and it asks for each one. Choose to always allow a tool, and it stops asking for that one, also after a restart. A chat that is open in another tab at that moment still asks until you restart it. A new service and a message still need your **Approve** in Cerberus each time.

Gemini has these tools from your second message on, as Antigravity only loads them during the first. If a message from another tab is for a chat you've just resumed, Cerberus [has them loaded before that](messages.md#to-gemini).

Gemini gets the notes by itself when you resume the chat, after a compaction and once you've changed them. It sees the checklist only when it looks, so tell it to if your changes matter now.

Antigravity doesn't say when it compacts a chat by itself. Cerberus sees it from how full the chat is, so Gemini can do one step before it has the notes again.

For this, Cerberus starts `agy` with a small folder of its own beside yours. Gemini is told that the folder is there, but nothing of yours is in it. It needs Antigravity CLI 1.5.32 or newer. Messages also need one that tells Cerberus which chat is asking. 1.6.6 does, and with one that doesn't, Gemini is told so when it tries. With an older one, and with an `agy` that you type in a shell tab, Gemini can't use the checklist, the services or messages, and **Type into chat** puts the notes in the chat's prompt for you to send.

### Files and background tasks in an Antigravity chat

**Outputs** lists the files that Gemini and its subagents wrote with Antigravity's own tools. A file that a shell command wrote isn't listed.

**Background tasks** shows the commands that Gemini left running, and its subagents. While a command runs, Antigravity only says that there is one, so the card calls it "Background task". Once it ends, you see Gemini's short summary of it, if Antigravity gives one, and its exit code if that isn't 0. One that was stopped can go away without a line.

This works through the same small folder as the notes, with Antigravity CLI 1.5.32 or newer. With an older one, **Outputs** says that it is told nothing, and **Background tasks** can only show how many commands run now. An `agy` that you type in a shell tab doesn't have them.

## When the program exits

Press Enter to start it again in the same tab.
