---
name: guide-voice
description: Use this when writing or reviewing the user guide, docs/guide.md and anything in docs/guide/, which is also the website's guide. Covers who the reader is, what to leave out, how a sentence should read, and the checks before a page is done.
---

# Guide voice

`writing-voice` applies here too. This file adds what's different about the guide.

Someone opens a guide page to get something done in Cerberus and leaves as soon as they can. Write it the way you'd explain it sitting next to them. Many readers learned English second.

## What goes in

- **What the reader does, or what happens to their tabs and chats.** A sentence about how Cerberus works inside belongs in a code comment. Turn it into what the reader does with that fact, or cut it.
- **What most readers will meet.** Cut a rare case, or give it one line. An error that needs steps gets a heading in `problems.md` with the exact text the app shows, so people find it by search.
- **Cerberus as it is today.** What changed belongs in `docs/releases/`.
- **What it reads, writes and sends goes in `privacy.md`.** Keep that page exact.

A page that passes 600 words is probably two pages.

## How it reads

- **Put who acts first, with an active verb.** "Cerberus types the command", not "the command is typed".
- **Mark a step the reader takes.** Use an instruction, "you can" for a choice, and "make sure to" for a trap, followed by what breaks. Plain present is for what happens by itself.
- **One fact per sentence.** Each sentence picks up the one before it. If you could shuffle a paragraph's sentences, it's a list.
- **Main fact first, condition after it.** Open with "If" or "When" only when the sentence would mislead without it.
- **Say why in the same sentence**, with `because` or `so`, when the reader needs the reason to trust or remember the rule.
- **Use contractions and plain words.** If you wouldn't say a phrase out loud, rewrite it.
- **Say how little is left to do** where Cerberus saves work, and skip praise. No jokes, no exclamation marks.
- **Use the app's own words in bold** for buttons and settings: **Start a task…**. Check them against `src/`.
- **Link the words the sentence already needs**, never "click here" or a pasted page title.

| Written | Better |
|---|---|
| Showing another tab hides the split, and showing either of its tabs brings it back as it was. | The split comes back whenever you open either of its tabs. |
| Removing an account only forgets it; its folder stays on disk. | Removing an account only takes it off the list. Its folder and chats stay on your disk. |
| Nothing is approved by itself, there is no "always allow". | There's no way to approve everything in advance. Every message waits for you. |

## Before a page is done

1. Check every claim against the code, not against the old page.
2. Read it out loud once. Rewrite each sentence where you stopped.
3. Add a new page to the contents in `docs/guide.md`; that list is also the website's menu.
4. Run `node scripts/siteGuide.js` and look at the page in a browser. `pnpm test` checks the links.
