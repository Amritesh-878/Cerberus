# Usage limits

A Claude plan has a 5-hour limit and a weekly one. Cerberus shows both for every account, and when one runs out you can carry on with the same chat on another account of yours.

## See how much is left

Open the right panel with Ctrl+Shift+B (Cmd+Shift+B on a Mac) and look at **Usage**. Each account has a row with its two percentages and the time its 5-hour limit resets.

The numbers come with Claude's replies. If you use the same account on claude.ai or your phone, you'll only see it here after that account's next reply in Cerberus. A dimmed row means that its last reading is over 15 minutes old.

## Get a warning first

At 90% of the 5-hour limit, a popup offers to move the chat before it stops. You can change that number in Settings, under **Claude tabs**.

## Move a chat to another account

When a chat hits its limit, Cerberus shows when the limit resets and which of your accounts have room. Pick one and the chat reopens there, in the same tab. Cerberus types `continue` for you, and Claude carries on once you press Enter.

You can also move a chat whenever you like. Right-click its tab and choose **Move to**.

The move copies the chat, so the original stays on the first account. The first replies can be slower if the two accounts belong to different organizations because Claude has to reread the chat.

Cerberus never moves a chat by itself. Switching accounts automatically to get around limits is against Anthropic's Usage Policy, so it always waits for your click.

## Keep a long chat cheap

The **Context** card shows how full the chat is. Its **Compact** button types `/compact`, and you press Enter to send it.

Claude forgets its cached copy of a chat after a while, about an hour on a subscription. The next reply then has to reread everything. If that's about to happen to a big chat, a line above the prompt tells you and offers to type `/compact` first.

## See what it would have cost

**Tokens** sits under the usage rows. It adds up what each account used today, over 7 days or over 30, and shows what that would cost at API prices. It's an estimate to compare with, since your plan bills you separately.
