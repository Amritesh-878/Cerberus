# Set up your accounts

An account in Cerberus is one Claude sign-in. Each one keeps its own login, settings and chats in its own folder, so your work and personal chats stay apart.

## The first start

The first time you open Cerberus, it walks you through three steps:

1. **Install.** You need at least one of Claude Code, Antigravity CLI and Codex CLI. If one is missing, open its line and press **Open in …**. Cerberus types the install command in a shell, and you press Enter to run it. Then choose **Check again**.
2. **Accounts.** Bring in the sign-ins you already have, or make new ones.
3. **New tabs use.** Pick the account that new tabs start on.

If you only have Antigravity CLI or Codex CLI, you're done after the first step, because accounts are for Claude Code.

You can leave with **Skip setup** and come back later. The start page has a **Finish setup** button until you're done.

## Add an account

Open **Settings** from the gear at the bottom of the sidebar, or press Ctrl+, (Cmd+, on a Mac). There are two ways to add an account there:

- **Import** a folder that Claude Code already uses, like `~/.claude`. It keeps the chats and settings that are in it. Cerberus lists the ones it finds on your computer.
- **Add** a new account with just a name. Cerberus makes an empty folder and opens Claude Code in it so you can sign in.

You always sign in through Claude Code itself. Once you have, Cerberus shows who signed in and offers to close the tab.

Cerberus refuses a second account on the same login because both would use up the same limits. If the folder it refused has the chats you want, choose **Use this folder for** to point your existing account at it.

## Tell accounts apart

Every account has a colour, and its tabs wear it on their icons. Click the round swatch beside an account's name to pick another of the eight colours. If you only have one account, the icons keep their normal colours.

The pill at the top right shows which account the open tab is on. Click it to move the chat or open **Accounts**.

## Keep your old chats

Claude Code deletes a chat that hasn't been used for 30 days, unless the account's settings give another number. After that, nobody can resume it. To stop that, press **Keep them** on the account's row. Cerberus then sets `cleanupPeriodDays` in that account's `settings.json` and leaves the rest of the file alone.

## Remove an account

Removing an account only takes it off the list. Its folder and chats stay on your disk. If any tabs still use the account, Cerberus asks which other account should take them.

## What accounts are for

Accounts are for keeping your own sign-ins side by side. Cerberus isn't a way to share or pool subscriptions. It never signs in for you, and a chat only changes account when you click.
