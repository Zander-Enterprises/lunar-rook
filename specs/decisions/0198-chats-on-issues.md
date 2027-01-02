# ADR 0198: Chats work on issues, and their cards follow them

Builds on [ADR 0197](0197-moving-issue-cards.md), [ADR 0178](0178-goals.md) and [ADR 0187](0187-sessions-page.md). Plan: [phase 19](../roadmaps/phase-19-issues.md), slices 19.4 to 19.6.

## Context

Starting work meant copying an issue into a chat, watching it, closing the issue, archiving the chat and choosing the next one. All of it is routine.

## Decision

- **Start gives an issue one chat**, in a worktree of its own from the default branch, so that several can work in one project. A large issue's chat can start workers. Starting again goes on with the same chat. Dropping a card on Working does the same as Start.
- **The chat's goal is that the issue is done and its pull request is open**, not merged. The issue's text is the task, marked as written by others and as no permission. It comes from Rook, not from the owner, so that nothing in it is heard as a `/goal` or as something to remember.
- **The link is saved before the chat gets its task**, and starts go one at a time, so an issue is never started twice. A chat that never got its task has no file, and its issue is free again.
- **A card follows its chat by fixed rules.** Working or waiting for a job is Working. Waiting for the owner, stalled, or finished is Needs you. A chat the owner paused stays where it is. A state has to be seen twice, 5 seconds apart, because a chat looks stopped for a moment between turns and while Rook starts. No model is asked.
- **A card the owner puts back in Backlog or Todo** stays there until it is started again. Only the owner reopens a closed issue.
- **A chat that was deleted or archived by hand** hands its card to Needs you and gives its place back. Start brings an archived one back.
- **The owner merges.** When the issue closes and its chat rests, the chat is archived.
- **Todo starts by itself when the owner switches it on**, in order, up to a number they choose (2 to begin with). Backlog is never touched.
- **A chat holds its place until its work is finished**, also while it waits for an answer, and while it works after the owner took its card back. Otherwise every chat could write a plan and make room for the next, until all of Todo waits for the owner.
- **It rests, and says why,** while 5 or more things in the workspace need the owner (waiting chats, stalled ones that were not [set aside](0210-setting-a-stalled-chat-aside.md), and finished issues that are not merged), while a plan limit lasts, and after two of its chats in a row failed or could not start.
- **An issue waits for the open ones under its "Depends on"**, as a heading or a line. The next one is taken instead.

## Rejected alternatives

- **Agents move their own cards.** They forget, and each reminder costs tokens.
- **A model that watches the board.** [ADR 0189](0189-canopy-goals.md) turned that down for stalled goals, for the same reasons.
- **One chat for several issues.** Its card could not say what it does, and one question would hold up all.
- **A wait for an answer makes room for the next.** See above.

## Limits

- Two PCs that both start by themselves from one board can start the same issue. An issue that is Working without a chat here takes a place, which makes it unlikely.
- It runs while the workspace is open.
- An issue it depends on that is not on the board counts as closed.
- A finished chat without a pull request waits in Needs you as well: only the owner can tell whether that is right.
