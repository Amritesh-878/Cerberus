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

Claude is told that a Gemini chat wrote it, and answers in its own chat as usual. It can't write to Gemini. Instead, Gemini waits until Claude is done and reads the reply, with the same two tools as above.

**What Gemini reads goes to Google.** So it can wait for a Claude chat and read it only after you approved a message from that Gemini chat to that Claude chat. From then on it can read each reply that Claude finishes there, also to something you asked yourself. It never gets a reply from before you approved its latest message.

This ends when either tab goes on to another chat, for example with `/clear`, and when you switch messages off. It isn't saved, so it also ends when you close Cerberus. If you use `/clear` in the Antigravity tab while its message waits for you, the message goes away.

## Turn it off

Switch off **Messages between accounts** in Settings. Tabs you open after that start without the message tools. An Antigravity tab that is open already can't write, wait or read from that moment on. They keep their [checklist](panel.md#keep-a-checklist) and can still use your [services](services.md#ask-claude).
