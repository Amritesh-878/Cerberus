# Recorded sessions

Each `session-<version>.jsonl` is one real Claude Code session, recorded on a fake account and
scrubbed: one line per status line or hook input, in the order Claude Code ran them, as
`{"source": "status" | "hook", "input": {...}}`. `replay.rs` feeds them through the helper's parsing
and the live core, so a field Claude Code renames fails a test.

No line holds a real path, id or chat text: paths start at `C:\fake`, ids are fixed fakes, and every
reply came from the fake API in `record/`. An API-key session reports no limits, so limits stay
covered by the hand-written fixtures in `event.rs` and `meters.rs`.

## Recording a new one

1. `python record/setup.py <folder>` makes two fake accounts there (`acc-a` records its status line
   and hooks into `<folder>/recorded/`, `acc-b` keeps chats) and a `work` folder. Both use an API
   key helper and `ANTHROPIC_BASE_URL=http://127.0.0.1:8820`.
2. `FAKE_WORK=<folder>/work node record/fake-api.cjs` serves scripted replies: "say hello" gets text,
   "write a file" gets a Write, a compaction gets a summary. `FAKE_CACHED` sets the cached input
   tokens each reply reports (240000 by default, a big chat).
3. In a test build with its own identifier, add the two folders as accounts, open a Claude tab on
   `acc-a` in `work`, and type: `say hello`, `write a file`, `/compact`.
   Without a test build, run each step as its own `claude --continue "<step>"` in a console with
   `CLAUDE_CONFIG_DIR=<folder>/acc-a` (2.1.337 was recorded so, `--permission-mode acceptEdits` for the
   Write); each resume adds a status line from before the reply.
   `session-<version>-clear.jsonl` is `say hello`, `/clear`, `say hello` instead.
4. `python record/scrub.py <folder> session-<version>.jsonl`, read the result, and add a test in
   `replay.rs`.

## Antigravity CLI

`agy-<version>.jsonl` holds six status line inputs of short `agy` chats, picked from a recording and
scrubbed the same way: starting, idle with no chat, the first message, titled, idle again, and the
new chat `/clear` opens. Ids, title, paths, email, plan and quota are fakes. To record a new one,
start `agy --settings <file>` in a scratch folder with a `statusLine` command that appends its stdin
to a file, and never commit the raw recording: every line holds the account's email.

`agy-<version>-turns.jsonl` holds hooks and status lines together, in the order the helpers ran, as
`{"case", "at", "hook" | "line"}`: Esc, a question answered three ways, a queued message, a compaction,
a subagent, background commands, `/clear` and files that could not be written. Only the fields the app
reads are kept, and a hook's prompt and output are fakes. To record a new one, start `agy` with
`--add-dir` on a folder whose `.agents/hooks.json` appends each hook's stdin and the time to a file.

## Session file states

`../../sessions/fixtures/states-<version>.jsonl` holds only `status`, `statusUpdatedAt` and `waitingFor` of
`<config dir>/sessions/<pid>.json`, each time one changed, in short chats on the fake API: every kind of
prompt, answered, denied and stopped with Esc, and background work. Times are shifted to a fake start. To
record a new one, poll that file while a scripted `claude` runs in a scratch home.
