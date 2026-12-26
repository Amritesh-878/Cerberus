# Services

A service is a command that Cerberus keeps running without a tab, like a dev server or a cloudflared tunnel. You'll find them at the bottom of the sidebar.

## Add one

Press **+** beside **Services** and fill in a name, a command and a folder. **Start from** can fill in the form for a tunnel or a dev server.

You can also choose:

- **Start with Cerberus**, to run it every time the app opens
- **Restart if it stops**, which is on unless you turn it off

## Keep an eye on it

The dot shows how the service is doing: green for running, amber for starting, red for crashed and hollow for stopped.

If it prints an address, like `http://localhost:5173` or a tunnel's link, that shows on the row. Click it to open it, or copy it. Click the service's name to see what it has printed.

## When it stops

Cerberus starts it again after 1 second, then 2, then 4, and up to 30. If it exits five times within two minutes, Cerberus marks it as crashed and leaves it alone until you press **Restart**.

Closing Cerberus stops every service. The ones set to start with it come back the next time.

A service's command is saved as plain text on your computer, so keep tokens out of it.
