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

## Turn it off

Switch off **Messages between accounts** in Settings. Tabs you open after that start without the message tools. They keep their [checklist](panel.md#keep-a-checklist) and can still use your [services](services.md#ask-claude).
