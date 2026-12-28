# Plan in one chat, build in another

A long chat that plans, codes and reviews gets full quickly. You can split the work instead. One chat plans and writes each task into a file, and a fresh chat does the task.

## Write the task

Ask your planner to write the task as a Markdown file in the project's `tasks` folder, like `tasks/task-012.md`. Cerberus shows each task by its first heading.

## Start it

Choose **Start a task…** in the right panel, under **Environment**. Then pick:

- the task file
- who does it: Claude Code, or Antigravity CLI if you have it
- the account
- the folder: the project's own, or a **new worktree** with its own branch, so the work stays apart from yours

A new worktree is a separate copy to work in, not a lock. The chat also gets the project's own folder, so it can still read and change files there.

A new tab opens under the planner with the prompt typed in. Read it and press Enter to start. You can change what that prompt says under **Task prompt** in the same dialog, and Cerberus remembers it for the project.

## Send the handoff back

The prompt asks the coder to write a handoff file when it's done. Once that file exists, the tab shows **Handoff ready**.

Press **Send to planner**. The planner opens beside the coder, with a line in its prompt that says where the handoff is and links the pull request if there is one. If the planner is on another account, the line goes through the [approval popup](messages.md) first.

A busy planner gets the line when its turn ends. Until then the coder's row says **waiting for the planner**, and it changes to **handoff sent** once the line is typed in. To take the line back, right-click the coder's tab and choose **Stop waiting for the planner**. If the line can't be typed any more, for example because you closed the planner, the coder's tab tells you why.

## Clean up worktrees

After a few tasks you'll have folders you no longer need. Open the **⋯** menu of a repo under **Changes** and choose **Worktrees** to see them all.

A worktree is marked **Stale** when its pull request is merged or closed, or its branch is gone from GitHub, and nothing in it is uncommitted. **Remove stale** shows you the list and asks before it removes them. It never removes a worktree that has uncommitted work, commits that no branch has, an open tab, a saved service or a project of its own, and it never touches GitHub.

A worktree can also hold files that git ignores, like a `.env.local` or a local database. They're deleted with it, so the question names them first. Folders that a build or an install makes again, like `node_modules` or `target`, are deleted without a mention.

You can also turn on **Remove merged worktrees automatically** for a project. Nobody is asked then, so a worktree with ignored files stays, unless they're all in folders like `node_modules`.
