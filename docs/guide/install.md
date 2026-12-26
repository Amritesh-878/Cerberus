# Install and uninstall

Cerberus runs on Windows, and there are previews for macOS and Linux. Every file is on the [latest release](https://github.com/Amritesh-878/Cerberus/releases/latest), with its SHA-256 if you want to check a download.

You also need Claude Code, Antigravity CLI or Codex CLI. If you don't have one, [the first start](accounts.md#the-first-start) shows you how to install it.

## Windows

Run the file ending in `x64-setup.exe`. It installs Cerberus for your user only, so it doesn't need admin rights.

The installer is unsigned for now, so Microsoft's SmartScreen may stop it with "Windows protected your PC". Choose **More info** and then **Run anyway**.

## macOS

The preview is for Macs with Apple silicon.

1. Open the file ending in `aarch64.dmg` and drag Cerberus to Applications.
2. The app is unsigned, so macOS blocks it the first time. [Allow it once](problems.md#macos-wont-open-cerberus), with one command or in System Settings.

## Linux

The preview is for x86_64, and needs glibc 2.39 or newer. Ubuntu has had that since 24.04.

- **AppImage:** make it executable and run it. It needs FUSE, or [one extra option](problems.md#the-appimage-doesnt-start). It updates itself.
- **.deb:** install it with `apt`. For a new version, you [download the next one](updates.md#if-you-installed-the-deb).

Put the version you downloaded, like `1.2.0`, in place of `<version>`:

```sh
chmod +x Cerberus_<version>_amd64.AppImage && ./Cerberus_<version>_amd64.AppImage
sudo apt install ./Cerberus_<version>_amd64.deb
```

## The `cerberus` command

`cerberus open` opens a tab [from any terminal](command-line.md#open-a-tab-from-any-terminal). On Windows, the installer sets the command up, and it works in every terminal you open after that.

On a Mac or Linux, press **Install `cerberus` command** in Settings. It goes in `~/.local/bin`. If your shell doesn't look there, Cerberus shows you the line to add.

## Uninstall

Close Cerberus first. Then:

- **Windows:** remove it under **Installed apps** in Windows Settings. Tick the box to delete the app's data if you want that gone too.
- **macOS:** drag Cerberus from Applications to the Trash.
- **Linux:** delete the AppImage, or run `sudo apt remove cerberus`.

These stay on your disk:

- **Your accounts' folders**, like `~/.claude`, with your sign-ins and chats. They belong to Claude Code, which goes on working with them.
- **Cerberus's own folder**, with your tabs and settings, unless you ticked the box on Windows. You can delete it, and [this table](privacy.md#where-it-stores-things) says where it is.
- **Worktrees** that you made for tasks. You can [remove them](tasks.md#clean-up-worktrees) in Cerberus before you uninstall it.
- **The `cerberus` command** on a Mac or Linux. Delete `~/.local/bin/cerberus`.

If you pressed [Keep them](accounts.md#keep-your-old-chats) for an account, Claude Code still keeps its old chats.
