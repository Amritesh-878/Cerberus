# The right panel

Press Ctrl+Shift+B (Cmd+Shift+B on a Mac) to see details about the open tab. The panel follows you from tab to tab. Click a card's title to fold it, or drag the title to move the card.

| Card | What it shows |
|---|---|
| **Environment** | The tab's account, folders and branch, its **Checklist**, and **Start a task…** |
| **Context** | How full the chat is |
| **Outputs** | The files that the chat wrote |
| **Background tasks** | Its background commands and subagents |
| **Usage** | How much of its limits each account has used |
| **Changes** | What changed in each repo, and its pull requests |
| **Skills** | The skills that the chat can use |
| **Connectors** | The MCP servers it's set up with |

## Keep a checklist

Each Claude Code chat has a checklist for what you want to keep in sight, like open questions and things to test. Click **Checklist** on **Environment** to open it. The row shows how many items are ticked.

Ask Claude to put something on the list, or add it yourself. You can both add, tick, edit and remove items. Claude changes the list without asking you first, and you see each change at once. To be asked, or to block it, add `mcp__cerberus__update_checklist` to `ask` or `deny` in Claude Code's own permission settings.

Drag an item by its dots to move it. You can also Tab to the item and press Alt+Up or Alt+Down (Option on a Mac). **Clear ticked** removes every ticked item, also those a filter hides.

**All**, **To do** and **Done** choose which items you see. The choice counts for every list and goes back to **All** when Cerberus restarts. The row on **Environment** always counts the whole list.

An item can have a label, like "bug" or "question". Claude can give it one, or click the pencil and type it yourself. Clear the field to take it off. The labels in use show up as filters too: click one to see only its items, and again to see the rest. Both choices count together: **To do** with "bug" shows the bugs that are left. What you add while a label is chosen gets that label.

Cerberus types nothing into the chat when you change the list. Claude sees your changes the next time it reads the list, so tell it to look if they matter now.

The list belongs to the chat. It stays when you restart Cerberus, compact the chat, move it to another account or close its tab, and it's there again in whichever tab you resume the chat. `/clear` and any other new chat start with an empty list, and `/resume` brings the old chat's list back.

What you add before a chat has its first message waits with the tab. If the tab goes on to another chat instead, those items go to the end of that chat's list. If they don't fit there, they wait for the tab's next chat. The same happens to the list of a chat that can't be resumed any more, because its own file is gone.

A list holds up to 100 items of 200 characters each, with up to 8 different labels of 20 characters. Once no tab has the chat open, Cerberus keeps its list for at least 30 days. It can be longer if you don't use Cerberus for a while.

## Read what a chat wrote

Click a file in **Outputs** to open it beside the chat. **Diff** shows what changed since the last commit, and **Follow** jumps to each new file as the chat writes it. You can only read here. To edit, use **Open in VS Code**.

## Changes and pull requests

**Changes** counts the lines you've added and removed on the branch, with uncommitted work included. If it finds no main branch to compare with, it counts only the uncommitted work. **Create PR** opens a shell with the `gh` command typed in, and you press Enter to run it.

The list of pull requests needs the [GitHub CLI](https://cli.github.com), signed in. From a row's **⋯** menu you can copy the link, hide the pull request, or mark a draft as ready for review.

## Use a skill

Shift-click a skill to type its command into the chat. Star the ones you use often to keep them at the top.

Connectors that you added on claude.ai, like Gmail, aren't listed because they're only stored there.

## Change a tab's folders or variables

Click the gear on **Environment**. You can:

- rename the tab
- move it to another folder, and its chat comes along
- give the chat extra folders to work in
- set environment variables for its program

If you add a folder while the chat is running, Cerberus sends it to the chat as `/add-dir`, once the chat is idle and nothing is typed in its prompt. That's the one command Cerberus sends without your Enter. Claude Code handles it itself, so it isn't a prompt to Claude. If you add several folders at once, the chat gets the first one now and the others the next time it starts.

Cerberus stores those variables as plain text on your computer, so don't put real keys in them.

Claude Code asks whether you trust an extra folder each time it starts. To stop the question, open a tab on the same account in that folder once and accept it there.
