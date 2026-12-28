# Antigravity and Codex

Cerberus also opens tabs for Google's Antigravity CLI (`agy`) and OpenAI's Codex CLI (`codex`). If you don't have them, the new tab box shows how to install each one.

You sign in to them inside their own tabs. Cerberus never signs in for you, and it doesn't read their settings or what's in their chats. To find an Antigravity chat, it asks `agy` for the list of your chats and their titles.

## What works in each

| | Antigravity CLI | Codex CLI |
|---|---|---|
| The tab resumes its own chat | Yes | No, use `/resume` in Codex |
| Marks and alerts in the sidebar | Yes | No |
| Context and usage limits | Yes | No |
| Skills and MCP servers in the panel | Yes | No |
| Start a task, and its handoff | Yes | No |
| Find a chat | By title | No |
| Messages between accounts | No | No |
| A checklist | No | No |
| Using your services | No | No |

Shift+Enter makes a new line in both.

## Good to know about Antigravity

There's one Antigravity sign-in per computer, so these tabs have no account and can't be moved to another one.

Cerberus follows the chat through Antigravity's status line, so your own status line is hidden in these tabs. If you'd rather keep yours, run `agy --settings <your file>` in a shell tab. Cerberus won't follow that chat.

If Cerberus says that your Antigravity CLI is too old, update it. The tab still opens, but it can't resume its chat.

## When the program exits

Press Enter to start it again in the same tab.
