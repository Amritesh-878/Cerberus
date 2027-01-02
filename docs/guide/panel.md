# The right panel

Press Ctrl+Shift+B (Cmd+Shift+B on a Mac) to see details about the open tab. The panel follows you from tab to tab.

At the top are two tabs. **Project** has what holds for the project and your accounts, and **Session** has what belongs to this one chat. **Context**, how full the chat is, is always the first card in both. While **Project** is open, a dot on **Session** means that Claude or Gemini changed this chat's checklist or notes since you last had **Session** open. Opening it takes the dot away, and your own changes never set it. Press Alt+1 or Alt+2 (Cmd+Option+1 or 2 on a Mac) to go to one of them.

| Tab | Card | What it shows |
|---|---|---|
| Project | **Environment** | The tab's account, folders and branch, and **Start a task…** |
| | **Usage** | How much of its limits each account has used |
| | **Changes** | What changed in each repo, and its pull requests |
| | **Skills** | The skills that the chat can use |
| | **Connectors** | The MCP servers it's set up with |
| Session | **Checklist** | What you want to keep in sight |
| | **Notes** | What the chat should not forget |
| | **Outputs** | The files that the chat wrote |
| | **Background tasks** | Its background commands and subagents |

A tab that has only one kind of card, like a shell, shows them without the two tabs.

## Put the cards where you want them

Click a card's title to fold it. Drag the title to move the card, also onto the name of the other tab. Without a mouse, Tab to the title and press Alt with an arrow key (Option on a Mac): up and down move the card, left and right take it to the other tab. A right-click on the title has the same.

Cerberus keeps the order, the folded cards and the tab you had open, for all chats alike. **Reset card order** at the end of the panel puts every card back.

## Write notes for a chat

A long chat gets compacted: Claude Code replaces it with a summary, and details can get lost. **Notes** is a text for what has to last, like "prices are in cents" or how to run the tests here. It works like a `CLAUDE.md` for this one chat.

Claude gets the notes again by itself after each compaction and when you resume the chat. If you change them, it gets the new ones with your next message. If you empty them, your next message tells it once that the earlier ones no longer hold. Nothing is sent just because you changed them, and nothing shows in the terminal.

Claude can write there too: ask it to note something down. It does so without asking you first. To be asked, or to block it, add `mcp__cerberus__update_notes` to `ask` or `deny` in Claude Code's own permission settings.

Your text is saved as you type. If Claude changes the notes while you're typing, Cerberus shows you its text and you choose which one to keep. It asks the same if the tab goes on to another chat before your text is saved, so nothing you wrote for one chat ends up in another by itself. If a tab closes with text that couldn't be saved, bring the tab back with Ctrl+Shift+Z (Cmd+Shift+T on a Mac) and the text is there again.

Notes hold up to 4,000 characters. They belong to the chat and are kept as long as its checklist, which the next part explains.

If you've turned off hooks in Claude Code with `disableAllHooks`, Claude doesn't get the notes by itself. It can still read them when you ask it to.

## Keep a checklist

Each chat has a checklist for what you want to keep in sight, like open questions and things to test. The card's title shows how many items are ticked.

Ask Claude to put something on the list, or add it yourself. You can both add, tick, edit and remove items. Claude changes the list without asking you first, and you see each change at once. To be asked, or to block it, add `mcp__cerberus__update_checklist` to `ask` or `deny` in Claude Code's own permission settings.

In an Antigravity tab, Gemini can use the list the same way, but [Antigravity asks you first](other-programs.md#notes-checklist-services-and-messages-in-an-antigravity-chat).

Point at an item for its buttons. Drag it by its dots to move it, or Tab to the item and press Alt+Up or Alt+Down (Option on a Mac). **Clear ticked** removes every ticked item, also those a filter hides.

An item can have a label, like "bug" or "question". Claude can give it one, or click the pencil and type it yourself. Clear the field to take it off.

Once a list has labels or more than ten items, it gets filters. **All**, **To do** and **Done** choose which items you see. The choice counts for every list and goes back to **All** when Cerberus restarts. Click a label to see only its items, and again to see the rest. Both choices count together: **To do** with "bug" shows the bugs that are left. What you add while a label is chosen gets that label.

Cerberus types nothing into the chat when you change the list. Claude sees your changes the next time it reads the list, so tell it to look if they matter now.

The list and the notes belong to the chat. They stay when you restart Cerberus, compact the chat, move it to another account or close its tab, and they're there again in whichever tab you resume the chat. `/clear` and any other new chat start with none, and `/resume` brings the old chat's back.

What you write before a chat has its first message waits with the tab. If the tab goes on to another chat instead, it goes to the end of what that chat has. If it doesn't fit there, it waits for the tab's next chat. The same happens to the list and notes of a chat that can't be resumed any more, because its own file is gone.

A list holds up to 100 items of 200 characters each, with up to 8 different labels of 20 characters. Once no tab has the chat open, Cerberus keeps its list and notes for at least 30 days. It can be longer if you don't use Cerberus for a while.

## Read what a chat wrote

Click a file in **Outputs** to open it beside the chat. **Diff** shows what changed since the last commit, and **Follow** jumps to each new file as the chat writes it. You can only read here. To edit, use **Open in VS Code**.

**Outputs** and **Background tasks** work in Claude Code and [Antigravity](other-programs.md#files-and-background-tasks-in-an-antigravity-chat) tabs.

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

If you add a folder while the chat is running, Cerberus sends it to the chat as `/add-dir`, once the chat is idle and nothing is typed in its prompt. Cerberus sends only one other command without your Enter, [`/mcp` in an Antigravity tab](messages.md#to-gemini). Claude Code and Antigravity handle it themselves, so it isn't a prompt to the model. If you add several folders at once, the chat gets the first one now and the others the next time it starts.

Cerberus stores those variables as plain text on your computer, so don't put real keys in them.

Claude Code asks whether you trust an extra folder each time it starts. To stop the question, open a tab on the same account in that folder once and accept it there.

In an Antigravity chat, Cerberus is stricter and [tells you what it waits for](other-programs.md#add-a-folder-to-an-antigravity-chat).
