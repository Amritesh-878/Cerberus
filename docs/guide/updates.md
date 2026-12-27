# Updates

Open the gear menu and choose **Check for updates**. On a Mac it's in the **Cerberus** menu too.

If there's a new version, you'll see what changed. Updating restarts Cerberus, so it first tells you what would stop, like a chat that's still working. Your tabs and chats come back afterwards, but text you haven't sent is lost.

Cerberus checks that every update is signed with its own key before it installs anything.

## Check automatically

Cerberus asks you once if it may look for updates when it starts, at most once a day. It doesn't check until you say yes. You can change your answer under **About** in Settings.

## See what's new

**What's new in this version** under **About** has the notes for the version you're running.

## If you installed the .deb

The update button isn't there, because Cerberus can't replace a .deb itself. Download the new one from [Releases](https://github.com/Amritesh-878/Cerberus/releases) and install it over the old one, with its version in place of `<version>`:

```sh
sudo apt install ./Cerberus_<version>_amd64.deb
```

The Windows, Mac and AppImage versions update themselves.

## Going back to an older version

Versions 1.1.5 and older can't read the tabs that a newer one saved. They leave the file alone, so your tabs are back once you update again.
