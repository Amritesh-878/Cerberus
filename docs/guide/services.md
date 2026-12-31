# Services

A service is a command that Cerberus keeps running without a tab, like a dev server or a cloudflared tunnel. You'll find them at the bottom of the sidebar.

## Add one

Press **+** beside **Services** and fill in a name, a command and a folder. **Start from** can fill in the form for a tunnel or a dev server.

You can also choose:

- **Start with Cerberus**, to run it every time the app opens
- **Restart if it stops**, which is on unless you turn it off

## Keep an eye on it

The dot shows how the service is doing: green for running, amber for starting, red for crashed and hollow for stopped.

If it prints an address, like `http://localhost:5173` or a tunnel's link, that shows on the row. Click it to open it, or copy it. Click the service's name to see what it has printed. Links there work [as in a tab](shortcuts.md), and what you select is copied, also with Ctrl+C (Cmd+C on a Mac).

Drag a service by its name to move it, or press Alt+Up or Alt+Down (Option on a Mac) on it. The arrow beside the name makes it one line, without its address, and back again.

## Ask Claude

A Claude Code chat can use the services of its own project. Try "start the dev server and give me a tunnel link", or "why did the api service stop?".

| Claude wants to | What happens |
|---|---|
| See the services, their addresses and what they printed | It just works |
| Start, stop or restart one | Claude Code asks you first, and you can tell it not to ask again |
| Add a new one | A popup in Cerberus shows it to you |

The popup names the tab that asks, and shows the whole command, the folder and the shell. You can change all of it, then **Approve** or **Reject** it. Nothing is saved or run before that, whatever mode Claude Code is in. The service starts when you approve it, and its row says for a while which chat started it.

A chat sees the services that run in its tab's folder, in its project's folder, in a folder you added to the tab, or anywhere inside those. Of the others it only learns how many there are.

Your home folder, the folders above it and a whole drive hold every project, so for one of those only the services that run in exactly that folder count. A tab in your home folder still sees the services in its project's folder and in the folders you added. A service in the home folder itself shows only to a tab opened there.

Claude can't change, rename or remove a service, and it can't set **Start with Cerberus**.

Gemini can do the same as Claude in an [Antigravity tab](other-programs.md#notes-checklist-services-and-messages-in-an-antigravity-chat), with the same popup for a new service. There Antigravity asks you before each tool, also before Gemini looks at the services, until you choose to always allow it.

To block any of this for Claude, add the tools to `permissions` in Claude Code's `settings.json`. A rule under `ask` makes it ask you, and one under `deny` takes the tool away:

```json
{
  "permissions": {
    "deny": [
      "mcp__cerberus__read_services",
      "mcp__cerberus__control_service",
      "mcp__cerberus__add_service"
    ]
  }
}
```

## When it stops

Cerberus starts it again after 1 second, then 2, then 4, and up to 30. If it exits five times within two minutes, Cerberus marks it as crashed and leaves it alone until you press **Restart**.

Closing Cerberus stops every service. The ones set to start with it come back the next time. If any other still runs, Cerberus names it and asks before it closes. A quick tunnel gets a new link the next time it starts.

A service's command is saved as plain text on your computer, so keep tokens out of it.
