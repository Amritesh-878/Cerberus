# What Cerberus reads and stores

There is no Cerberus server, no telemetry and no Cerberus account. Your chats stay on your computer and with the AI you already use.

## What it never reads

- **`.credentials.json`**, which has your login tokens
- **`history.jsonl`**, which has every prompt you've typed
- the settings, sign-in and history files of Antigravity CLI and Codex CLI

## What it reads

| What | Why | What it keeps |
|---|---|---|
| Your Claude chats | To search them, count tokens and see when a limit resets | Token counts, prices, times, accounts and model names, for 90 days. Each chat file's path, size, date and how far it was read, until the file is gone |
| `.claude.json` in each account folder | To show who is signed in, and to sort your skills by use | Nothing |
| Claude Code's settings files | To list your plugins and skills, to see if old chats get deleted, and to keep your status line working | A copy of your status line setting |
| Claude Code's status line and hooks | For the context, usage and written files in the panel | The last usage numbers |
| Antigravity's status line | To resume its chat and show its usage | The chat's id and the last usage numbers |
| Antigravity's list of chats, from `agy` | To find them by title | Nothing |

Your settings files stay as they are, with one exception. If you press [Keep them](accounts.md#keep-your-old-chats), Cerberus changes how long that account's chats are kept.

When you move a chat, Cerberus copies its file without reading what's in it. The text of a message between accounts is never saved.

## What goes over the network

- **GitHub's releases page**, when you check for updates or have said yes to automatic checks
- **your own `gh` command**, for the list of pull requests, and to mark a draft as ready for review once you confirm it

## Turn off the live cards

Cerberus starts each Claude tab with a small settings file of its own that adds the status line and hooks. Your own status line and hooks keep working beside it.

You can switch off **Live cards** in Settings if you don't want that. Context, usage and written files then stop updating.

## Where it stores things

| System | Folder |
|---|---|
| Windows | `%APPDATA%\com.cerberus.terminal` |
| Mac | `~/Library/Application Support/com.cerberus.terminal` |
| Linux | `~/.config/com.cerberus.terminal` and `~/.local/share/com.cerberus.terminal` |

In there you'll find `profiles.json` (accounts and settings), `tree.db` (your tabs), `services.json`, `usage.db` (token counts) and `live` (the settings file each Claude tab starts with, which has the copy of your status line setting). The variables you set for a tab and the commands of your services are in there as plain text.

If you uninstall Cerberus on Windows, this folder stays unless you tick the box to delete it.
