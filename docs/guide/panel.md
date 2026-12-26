# The right panel

Press Ctrl+Shift+B (Cmd+Shift+B on a Mac) to see details about the open tab. The panel follows you from tab to tab. Click a card's title to fold it, or drag the title to move the card.

| Card | What it shows |
|---|---|
| **Environment** | The tab's account, folders and branch, and **Start a task…** |
| **Context** | How full the chat is |
| **Outputs** | The files that the chat wrote |
| **Background tasks** | Its background commands and subagents |
| **Usage** | How much of its limits each account has used |
| **Changes** | What changed in each repo, and its pull requests |
| **Skills** | The skills that the chat can use |
| **Connectors** | The MCP servers it's set up with |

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
