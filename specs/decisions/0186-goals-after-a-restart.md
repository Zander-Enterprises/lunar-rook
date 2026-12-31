# ADR 0186: A goal goes on after a restart and after a plan limit

Amends [ADR 0178](0178-goals.md), which kept the goal in both cases but woke nobody.

## Context

A restart cut agents off mid-step and nothing resumed them; after a restart Rook could not even send to a chat until somebody opened it. A used-up plan ended a turn like any other failure.

## Decision

- **When a workspace opens**, every chat of it with an active goal is loaded, without being shown, and gets one message of Rook's: it was cut off, which tool calls and background jobs have no result, and to check whether they took effect before doing them again. Nothing is run again. A question of the agent's that was open is asked again instead; only the owner answers it.
- **One Rook takes a chat up.** The goal's record names the Rook that works on it, as jobs do ([ADR 0177](0177-workers-resume-after-jobs.md)); closing clears it. A chat of a Rook that still runs is left alone, and a lock per folder keeps two that start together from both claiming one.
- **A plan limit with a reset time** keeps the goal active and waiting. Rook sends the agent back a minute after the reset, also after a restart. Claude Code reports the time in its `rate_limit_event`, ChatGPT in its error.
- **A plan limit without a reset time ahead** makes the goal _stuck_, like any failed turn: trying on a schedule of Rook's own would run into the limit again and again.
- **The owner ends a wait** by stop, `/goal stop`, archiving or deleting the chat; a message of theirs tries at once.
- A chat whose worktree was removed is not loaded; its goal is stuck. It would work in the main checkout.

## Rejected alternatives

- **Run the cut off command again.** It may have taken effect.
- **Retry a limit at growing intervals.** It spends requests to learn what the provider did not say.
- **One long timer for the wait.** It stops while the PC sleeps, so the clock is read every minute.
- **A `waiting` goal status.** The goal is still the one being worked on; its note says what it waits for.

## Limits

- A limit that a provider does not report as one (OpenCode, API accounts) stops the goal as before.
- After a crash or power loss, a step that the file does not have yet can't be named.
- Chats are filed by folder, so another workspace with the same folder may take one up while its own is closed.
