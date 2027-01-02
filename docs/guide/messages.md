# Messages between accounts

Claude Code's chats can message each other, but only on the same account. In Cerberus, a chat can also write to one on another of your accounts, once you've read the message and approved it.

## Send one

Ask a chat to message another tab, for example "tell the planner in api that the tax rounding changed". Cerberus gives every Claude Code tab the tools to find your other tabs and write to them.

A popup then shows who wrote the message, who gets it and the whole text. You can change the text before you choose **Approve**, or **Reject** it. The chat that wrote it hears what you decided, including your edits.

There's no way to approve everything in advance. Every message waits for you.

What you read is all there is. A message with hidden characters, such as invisible letters or marks that turn text around, never gets to the popup: Cerberus refuses it and tells the chat which ones to leave out. Text you add in the popup is checked the same way.

## What happens after you approve

The message arrives in the other chat as "Message from @work-planner", and the two tabs open side by side. The other chat reads it as a message from a chat, not as your words. If it writes back, its reply waits for your approval too.

Sometimes Cerberus can't deliver the message that way, and it types the text into the other chat's prompt instead. Read it there and press Enter to send it. That's always how it works on a Mac for now.

## Wait for another chat

A chat can also follow a tab on another account with two more tools. `wait_for_tab` waits until that tab is done, and `read_tab` gets its last finished reply.

Cerberus shows no popup for these two. Claude Code asks you before it uses them, the same way it asks for any other tool, and if you tell it not to ask again, it won't. The tab that was read shows **Read by** and the other tab's name for a few seconds.

## From Gemini to Claude

Gemini, in an [Antigravity tab](other-programs.md#notes-checklist-services-and-messages-in-an-antigravity-chat), can write to any Claude Code tab that takes messages. The popup is the same and says **Message from Gemini**. You approve, change or reject each message there.

Claude is told that a Gemini chat wrote it, and which tab to answer. Its answer is a message too, so it waits for your approval and then gets [to Gemini](#to-gemini). If Claude only answers in its own chat, Gemini can wait until it's done and read the reply, with the same two tools as above. For that, **Live cards** must have been on in Settings when the Claude tab started. If they were off, switch them on and restart the tab.

**What Gemini reads goes to Google.** So it can wait for a Claude chat and read it only after you approved a message from that Gemini chat to that Claude chat. From then on it can read the latest reply that Claude has finished there, also to something you asked yourself. It never gets one from before you approved its latest message that was delivered. If a message couldn't be delivered, the permission from before counts again.

This ends when either tab goes on to another chat, for example with `/clear`, and when you switch messages off. It isn't saved, so it also ends when you close Cerberus. If you use `/clear` in the Antigravity tab while its message waits for you, the message goes away.

## To Gemini

A Claude chat can write to Gemini in an Antigravity tab, and so can Gemini in another one. The popup works the same way, and it says that what you approve goes to Google. The line that Cerberus puts above the message names the tab it's from without your account. The message's own text goes as it is.

Gemini needs its tools to reply, and Antigravity loads them only with your first message. So in a new tab, and for a chat you've just resumed, once you've approved a message, Cerberus types `/mcp` into the empty prompt and presses Enter, which opens Antigravity's list of MCP servers for a moment and loads the tools. Nothing is sent to Gemini by that, and it costs no usage. Then the message is typed in as always. Keys you press while the list is open are lost. If you start typing just before it opens, `/mcp` stays in the prompt in front of your words: clear it, and the message comes once the prompt is empty.

If Gemini's tools don't come within 15 seconds, the message isn't delivered, and you and the chat that wrote it are told. An MCP server of your own that never answers can cause that, as Antigravity waits for it before it loads Cerberus's. `/mcp` shows it as "initializing". Turn it off there, or write to Gemini first.

What happens after you approve depends on what Gemini is doing:

| Gemini is | The message |
|---|---|
| working | goes in with its next step, or a later one if other long messages go first, or at the end of the turn, which then goes on |
| idle | is typed into its prompt. Read it there and press Enter to send it |
| idle in a new tab, or in a chat you've just resumed | is typed in the same way, once Gemini has its tools |
| in its first answer since the tab started | is typed into its prompt after that |
| asking you something | waits until you've answered |
| idle, with your own text in the prompt | waits until you've sent or cleared that text |
| showing a menu or its list of chats | waits until its prompt is back |
| compacting the chat | is typed into its prompt after that |

If what it waits for changes, the note in Cerberus changes too.

Cerberus never sends a message for you: pressing Enter on it is always up to you. If Gemini got a message and the tab doesn't show it, you can choose **Type it in instead**. It then goes into the same chat's prompt once that is free, and not into another chat. Clear it if the first copy shows up after all.

If something ends a message on its way, such as `/clear`, `/resume`, a closed tab or messages switched off, you see that it wasn't delivered. If Gemini was just taking the message, you see that it may have arrived. The chat that wrote it is told too, with its next call if it isn't waiting any more. A message for a new tab is for its empty chat alone: if you write there first, or open another chat, before it's typed in, it isn't delivered.

The answer comes back as a message, and it waits for your approval too. Another chat can wait for the tab with `wait_for_tab`, but `read_tab` doesn't work there, because Antigravity doesn't tell Cerberus what Gemini says.

## Turn it off

Switch off **Messages between accounts** in Settings. Tabs you open after that start without the message tools. An Antigravity tab that is open already can't write, wait, read or get messages from that moment on. They keep their [checklist](panel.md#keep-a-checklist) and can still use your [services](services.md#ask-claude).
