# Shells and the command line

You can open your Cerberus tabs from any other terminal, and use plain shells in Cerberus's own tabs.

## Open a tab from any terminal

```sh
cerberus open alpha/planner   # the planner tab of the project alpha
cerberus open alpha           # the project's last tab
cerberus open                 # a list of your projects
```

This starts Cerberus if it isn't running. You can type names in any case, and you don't need quotes around spaces.

On Windows the command is ready after you install Cerberus. On a Mac or Linux, press **Install `cerberus` command** in Settings first.

In a script, check the exit code. It's 0 when the tab opened, 1 when there was no single match and 2 when the command was wrong. `cerberus open` without a name also gives 2, after it prints your projects.

## Suggestions as you type

Shell tabs can suggest commands from your history in grey. Press the Right arrow to accept one.

- **zsh** and **PowerShell 7** get them from Cerberus, on top of your own settings.
- **fish** already does this by itself.
- **Windows PowerShell 5.1** needs a newer PSReadLine (2.1 or later) first.
- **bash** and **Git Bash** don't have them yet.

You can turn them off with **Suggestions from history** in Settings.

## Which shells you can open

On Windows you can open PowerShell and Git Bash. On a Mac or Linux, Cerberus lists your login shell first and then the others you have installed. Pick your usual one in Settings.

A shell tab belongs to an account as well. If you type `claude` in it, the chat runs on that account.
