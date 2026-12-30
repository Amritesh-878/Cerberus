# When something goes wrong

Look for the message you see. If it isn't here, please [open an issue](https://github.com/Amritesh-878/Cerberus/issues).

## Claude Code couldn't resume this chat

The chat failed to start twice in a row. **Try again** gives it another go. If that doesn't help, **New chat in this tab** starts a fresh one in the same folder, and the old chat stays on your disk.

If the chat's file is 100 MB or more, the message gives its size. Older versions of Claude Code could crash on a chat that big, so update Claude Code and try again. Version 2.1.358 resumed our 400 MB test chats, compacted or not.

## This session belongs to another account

The login of that account's folder has changed since the chat started, probably because someone typed `/login` in a tab. Right-click the tab and use **Move to** to send the chat to the account that has the old login.

## Lost connection to Claude Code

Claude Code is still running, but nothing gets through to it anymore. Press **Restart** to end it and start it again on the same chat.

## messages: prefill only

This tab can't receive messages directly, so Cerberus types them into its prompt for you to send. You'll see it on every Mac for now, and with Claude Code older than 2.1.317.

## messages off

The part that carries messages didn't start in this tab, or it has stopped. Close the tab and open it again.

## Tabs not saved

Cerberus couldn't write your tabs to disk and keeps trying. Check that the disk isn't full.

## Windows says it protected your PC

The installer isn't code-signed yet, so SmartScreen doesn't know it. Choose **More info** and then **Run anyway**. Each release lists the SHA-256 of its files if you want to check your download first.

## macOS won't open Cerberus

Apple hasn't signed the app. After you drag it to Applications, run this once in Terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Cerberus.app
```

You can also open Cerberus once, close the warning, and choose **Open Anyway** in **System Settings > Privacy & Security**.

## The AppImage doesn't start

It needs FUSE. If your system doesn't have it, start the AppImage with `--appimage-extract-and-run`. It also needs glibc 2.39 or newer, which Ubuntu has had since 24.04.
