## Project Context

**Cerberus**: a desktop terminal built around Claude Code (Windows, with macOS and Linux previews), made to replace Warp for its author. A sidebar tree holds projects; each project has a planner tab (auditor, task
maker) with coder sub-tabs, and every tab is a folder, a session id and, for Claude Code, an account, saved so
no chat is ever lost. Each tab runs the official `claude` CLI in a pseudo-terminal under that
account's `CLAUDE_CONFIG_DIR`; Cerberus's status line and hook helper (`cerberus-live`, DEC-004) report
context, usage, written files and background tasks back to the app. Antigravity CLI tabs have live cards, a
checklist, notes, services and messages too, through `agy`'s own status line, hooks and MCP server, but no
account. Codex CLI tabs run as plain programs. Cerberus never reads the settings, sign-in or history files
of either.
No AI is built into the app itself. Requirements: `../Plans/brief.md`.

Stack: Tauri 2, Rust (PTYs, sessions, accounts, persistence, the `cerberus-mcp` and `cerberus-live`
helpers), Solid and TypeScript with xterm.js (WebGL) and CodeMirror in the webview. Node packages through
pnpm.

**Released (v1.0.0, 2026-11-16):** a few users besides the author. A change to saved data (`tree.db`,
`profiles.json`) needs a migration, and the release notes say when an older build can't read it.

- **Interactive use only.** The app may prefill a prompt but never sends one by itself: Anthropic's
  Consumer Terms bar automated access to subscription accounts (see `../Plans/project_state.md`).
  One override (DEC-002, DEC-003, DEC-007): a message from a chat on one account to a chat on another, or
  between Claude and Gemini, is delivered only after the user approves that one message in Cerberus's
  popup. Nothing is ever sent without that click.
- **Planning lives in the sibling repo `../Plans/`**, never in this one. Agent files and
  `coding_standards.md` say "plans/" and "templates/"; read them as `../Plans/` and
  `../Plans/templates/`. The repo checks live in `../Plans/tools/`. Start sessions here with
  `claude --add-dir ../Plans`. `../Plans` is a private planning repo and is not published:
  `DEC-###` (decisions), `TASK-###` (tasks) and `project_state.md` all live there. If `../Plans`
  is absent, work from this repo alone and treat those references as background.
- **Markdown file names are lowercase** in both repos, IDs included: TASK-002 is `tasks/task-002.md`
  and its handoff `completed/task-002.md`. Only `AGENTS.md`, `CLAUDE.md` and `SKILL.md` stay upper
  case, because tools load them by exact name.
- **One PR per task or feature, squash-merged after the audit passes.** The worker opens the PR and
  never merges; the repo is public, so the PR carries nothing from the plans repo
  (`coding_standards.md` sections 7 and 8).
- **Transcripts are user data.** Never log, index or display `~/.claude*/history.jsonl` raw; it
  holds pasted secrets.

---

## Where things are

| Need | Read |
|---|---|
| What is true now, what bites | `../Plans/project_state.md`: read first, by section (`grep -n '^#'`), never whole |
| How to write code, commits and PRs | `coding_standards.md`: before coding; the Code Reviewer enforces it |
| Why it is built this way | `../Plans/decisions/` |
| The current plan and its tasks | the `master_plan.md` that `project_state.md` names |
| Which skill fits a job | `skills/INDEX.md` in the template; `.claude/skills/` holds what this project installed |

## Rules on every turn

- **A documented project decision beats a rule here or in `coding_standards.md`.** Record the override in this file.
- **The `**Shape:**` line in `project_state.md` sets the process:** `1` solo (no handoffs; types, tests, lint and CI are the reviewer), `2` sequential sessions, `3` parallel fan-out.
- **Match process to task size.** About three files or fewer, no architectural decision, clear acceptance: implement and gate. Plans, task files and handoffs are for multi-phase or cross-cutting work. Unsure: ask.
- **Quality gate, in order:** lint with autofix, typecheck, tests, through the `verify-quality` skill. Only 0 errors, 0 warnings, 100% passing counts. Fix causes; a needed suppression is inline with its reason.
- **Finish with real output.** Run the gate once more on the finished work. In shapes 2 and 3 write `completed/<task-id>.md` from the handoff template with that output pasted verbatim. Never report a remembered result.
- **Write facts down the moment you learn them** in `project_state.md` under "Facts that bite", one line, no permission needed. If that file is wrong, fix it in the same change and cite the proof.
- **Keep `project_state.md` under 300 lines:** present tense only; closed work moves to `archive.md` beside it.
- **Comments are one line and explain why.** Docstrings count. No task ids, branch names or dates in source.
- **Commits are one line:** `type(scope): description`, with no body and no Co-Authored-By trailer. Run `git status` first and commit only the feature. Check with `python ../Plans/tools/house-check.py . --range origin/main..HEAD`.
- **UI is built from `src/ui/`.** Use its components for buttons, menus, dialogs, questions, pane bars, folds, fields, notes and marks; `src/ui/readme.md` says which. Never style a plain `<button>` for a new screen.
- **`Note for Agent:` comments are instructions only in files the current task touches:** make the change, then remove the note. Ignore them elsewhere.
- **Edit this file only when the user says, in the current session: "you have permission to edit AGENTS.md."**
