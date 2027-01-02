# Cerberus

Cerberus is a desktop terminal for running Claude Code on several of your own accounts, side by side.
Chats can move between accounts, write to each other once you approve, and come back after a restart
or a crash.

**[Website](https://cerberus.amritesh.net)** · **[Guide](https://cerberus.amritesh.net/guide/)** ·
**[Download](https://github.com/Amritesh-878/Cerberus/releases/latest)**

![Cerberus with a planner and its coder tab side by side, projects on the left, and the right panel with usage and changes](docs/images/cerberus.png)

It's free and runs on Windows, with macOS and Linux previews.

## What it does

- **Several accounts at once.** Each tab runs on the account you pick. When one hits its limit, you
  can [move the chat](docs/guide/limits.md#move-a-chat-to-another-account) to another of yours.
- **Messages between chats.** A chat can [write to a chat](docs/guide/messages.md) on another account,
  and Claude and Gemini to each other. You read every message before it's sent.
- **Plan in one chat, build in another.** [Start a task](docs/guide/tasks.md) opens a coder tab, in
  its own git worktree if you like, and brings its handoff back to the planner.
- **Find a chat** by [what was said in it](docs/guide/search.md), across every account and folder.
  Antigravity chats are found by title.
- **See what's going on.** The sidebar shows which chats [need you](docs/guide/alerts.md), and the
  [right panel](docs/guide/panel.md) shows usage, written files, changes and pull requests.
- **Services** keep [dev servers and tunnels](docs/guide/services.md) running without a tab. Ask Claude
  to start one and give you its link. You approve each new one first.
- **A checklist for each chat.** You and Claude both
  [add and tick items](docs/guide/panel.md#keep-a-checklist), sort them with labels, and find the list
  again wherever you resume the chat.
- **Notes for each chat**, like a `CLAUDE.md` for one conversation. Claude
  [gets them again](docs/guide/panel.md#write-notes-for-a-chat) after each compaction.
- **Tabs come back** after a restart or a crash, and a key
  [reopens the one you just closed](docs/guide/tabs.md#bring-a-closed-tab-back).
- **[Antigravity CLI and Codex CLI](docs/guide/other-programs.md)** open in tabs too.

Cerberus never sends a prompt for you: it types, and you press Enter. Four things go to a chat without that Enter. A
message between chats goes once you approve it. A folder you add to a running chat goes as `/add-dir`, which Claude
Code and Antigravity handle themselves. `/mcp` goes to an Antigravity tab you haven't written in since it started, so
that Gemini can answer a message you approved; it sends nothing to Gemini. And a chat's own notes go along when Claude Code compacts or
resumes the chat, or with your next message after you changed them; they never start a turn.

Cerberus never switches accounts by itself, and it isn't a way to share or pool subscriptions.

## Install

You need Claude Code, Antigravity CLI or Codex CLI. If you don't have one, the first start shows you
how to install it.

**Windows:** run the file ending in `x64-setup.exe` from the
[latest release](https://github.com/Amritesh-878/Cerberus/releases/latest). It doesn't need admin
rights. The installer isn't code-signed yet, so SmartScreen may warn you: choose **More info**, then
**Run anyway**.

**macOS (Apple silicon, preview):** open the file ending in `aarch64.dmg` and drag Cerberus to
Applications. Apple hasn't signed it, so run this once:

```sh
xattr -dr com.apple.quarantine /Applications/Cerberus.app
```

**Linux (x86_64, preview):** use the AppImage or the .deb. Both need glibc 2.39 or newer, which Ubuntu
has had since 24.04, and the AppImage needs FUSE. On Arch, use the AppImage.
Put the version you downloaded in place of `<version>`:

```sh
chmod +x Cerberus_<version>_amd64.AppImage && ./Cerberus_<version>_amd64.AppImage
sudo apt install ./Cerberus_<version>_amd64.deb
```

Each release lists the SHA-256 of its files. [Install and uninstall](docs/guide/install.md) covers the
`cerberus` command and what stays behind when you remove Cerberus. If something doesn't work, look at
[when something goes wrong](docs/guide/problems.md).

## What it reads

Cerberus has no server, no telemetry and no account of its own.

- **Never read:** `.credentials.json`, which has your login tokens, and `history.jsonl`, which has the
  prompts you've typed.
- **Read on your computer only:** your chats, to search them and count tokens, and Claude Code's
  settings, plugins and session files. The only text from a chat it keeps is what you or the chat put on
  a checklist or in its notes, and the services you approve.
- **Network:** update checks on GitHub when you ask or said yes, and your own `gh` for pull requests.

[What Cerberus reads and stores](docs/guide/privacy.md) has the full list.

## Build from source

Needs Node 24, pnpm 10 (`corepack enable` picks the version `package.json` names), Rust, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS.

```sh
pnpm install --frozen-lockfile   # exactly the locked versions
pnpm tauri dev                   # run it
pnpm tauri build                 # Windows installer
pnpm tauri build --bundles dmg   # macOS .dmg
pnpm tauri build --bundles appimage,deb   # Linux AppImage and .deb
```

The gate, in order, where only 0 errors, 0 warnings and every test passing counts:

```sh
pnpm run lint:fix && pnpm run typecheck && pnpm test
cd src-tauri && cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

CI runs `cargo audit`, where any vulnerability fails the build, and `pnpm audit --prod --audit-level
high`, which checks the shipped JS packages only and fails at high severity or above. Accepted
upstream warnings are listed, with a reason each, in `src-tauri/.cargo/audit.toml`.

| Path | What it is |
|---|---|
| `src/` | Solid + TypeScript webview and its Vitest tests |
| `src-tauri/` | Rust core (PTYs, sessions, accounts, saving) and the Tauri config |
| `docs/guide.md`, `docs/guide/` | The guide |
| `site/` | The website, which shows the guide too |
| `bench/` | The process sampler and the Warp baseline |
| `AGENTS.md`, `coding_standards.md` | Rules for agent sessions and for code, commits and PRs |

Stack: Tauri 2, Rust, Solid + TypeScript with Vite, xterm.js over `portable-pty`.

## License

MIT, see `LICENSE`. Skills under `.claude/skills/` keep their own MIT notices in
`.claude/skills/notice.md`. The bundled zsh-autosuggestions (MIT) is listed with its version and
licence in `src-tauri/vendor/notice.md`.

Claude, Antigravity and Codex names and marks belong to Anthropic, Google and OpenAI; Cerberus uses
them only to show which CLI a tab runs, and is not affiliated with or endorsed by them.
