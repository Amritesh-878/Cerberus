# Projects and tabs

A project is a folder on your computer, and tabs sit under it in the sidebar. A tab runs Claude Code, Antigravity CLI, Codex CLI or a plain shell.

## Open a tab

Choose **New project** and pick a folder. Cerberus names the project after it and asks what the first tab should run.

After that, press Ctrl+Shift+T (Cmd+T on a Mac) or the **+** beside a project. You pick the project, the account and the program, and the tab opens in the project's folder.

If you always open the same thing, set it under **New tabs open** in Settings. New tabs then open right away without asking. Ctrl+Shift+N (Cmd+Shift+N) still brings up the full choice when you need it.

## Put tabs in order

Drag a tab or a project to move it. You can also focus a row and press Alt+Up or Alt+Down.

A tab at the top of a project can be a **planner**, and other tabs can sit under it. Drop a tab on the lower half of a planner to put it there. That's also where [Start a task](tasks.md) opens its tabs.

A Claude Code or Antigravity CLI tab shows the name of its chat once the chat has one. Claude Code tabs need **Live cards** switched on in Settings for this. Double-click a name or press F2 to give a tab your own name, which then stays.

## See two tabs side by side

Drag a tab from the sidebar onto the left or right half of the chat. Any two tabs can share the view. Drag the line between them to resize, press **⇄** to swap them, and use **Close split** when you're done.

The split comes back whenever you open either of its tabs, even after you've looked at something else.

## Make more room

Ctrl+Shift+E (Cmd+Shift+E) folds the sidebar down to one icon per project. A dot on an icon means a chat in that project is waiting for you.

## Drop files into a chat

Drop files or folders onto a tab to type their paths at the cursor. Claude Code turns the path of an image into an attachment. Nothing is sent until you press Enter. While the chat is asking you something, a drop types nothing and the tab says to answer first.

## Close a tab

Closing a tab closes its terminal, which tells everything running in it to end. The tab goes at once. If a chat is still working or a command is running, Cerberus tells you what would end and asks first.

It can't see everything though. A few commands that run inside the shell itself go unnoticed, like `Start-Sleep` in PowerShell, or anything you start with `&` on a Mac or Linux. Codex CLI tabs don't report what they're doing, so they close without a question as well.

### Let a program shut down

A program running in a shell tab, like a database or a dev server, gets time to shut down in the background.

On Windows that is about 5 seconds, as Windows itself ends a program then. Some programs get no warning there and stop at once, many Python ones for example. For those, press Ctrl+C and let them finish before you close the tab. The time drops to about 2 seconds when something needs the program gone: you quit or update Cerberus, bring the tab back, start a service or remove a worktree. If you start the same server in another tab right away, its port can still be in use for a moment.

On macOS and Linux a program that shuts down goes on until it's done.

A few programs can keep running after the tab is gone, so end them yourself first:

- On macOS and Linux, one that ignores its terminal closing, such as one started with `nohup`. One started with `&` can stay too.
- On Windows, one that runs outside the tab's terminal, such as one started with `Start-Process`.

### Bring a closed tab back

Closed the wrong one? Press Ctrl+Shift+Z (Cmd+Shift+T on a Mac). The tab returns to its place with its name, account, folders and variables. A Claude Code or Antigravity chat resumes. If the chat had already ended, you get its shell again, and **Resume chat** in the tab's menu brings the chat back. A Codex tab starts a new chat, and a shell tab a new shell. Press again for the tab you closed before that, up to 10.

If the chat is open in another tab by now, Cerberus takes you there. Tabs that were under a closed tab stay where they moved to.

Cerberus remembers closed tabs only while it runs, and forgets the ones of a project you remove. After a restart, [search](search.md) for a Claude Code or Antigravity chat instead.

## Come back after a restart

Cerberus saves your projects and tabs as you change them. After a restart or a crash, the sidebar looks the way you left it.

Nothing starts by itself. When you open a tab, its chat resumes in the same folder and on the same account. Shell tabs start fresh.

## When a chat ends

If you type `/exit`, the tab turns into a shell in the same folder. Right-click it and choose **Resume chat** to go back. That ends the shell, so Cerberus asks first if something still runs in it.

## Use `claude` in a shell tab

You can type `claude` in any shell tab. A second or two later the tab becomes a Claude Code tab, with the same marks, alerts and messages as any other. It turns back into a shell when Claude Code exits.

`claude --resume <id>` works across accounts here. If the chat is already open in another tab, Cerberus takes you to it. If it belongs to another account, the tab says which one and offers to move it.
