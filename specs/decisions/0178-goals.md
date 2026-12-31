# ADR 0178: A chat with a goal works until it is met

Builds on [ADR 0177](0177-workers-resume-after-jobs.md), which brings a chat back when its background job ends.

## Context

An agent that ends its turn looks finished, whether it is or not. On 30 and 31 December, six workers worked 8.9 hours and sat stalled for 25.3 while the PC was awake. The owner typed `/goal DO NOT STOP…`, which Rook sent as an ordinary message.

## Decision

- **`/goal <what done means>`** gives a chat a goal; `/goal stop` takes it away. The core reads the command where a user's message arrives, so it works from the desktop, the phone and Canopy's `send_to_session`. A message of another agent never sets one. The goal is a record in the chat's file.
- **The agent ends it, with `report_goal`.** `done` with what shows it, or `blocked` with what it needs from the owner. A turn that ends without either is followed by a message of Rook's that sends the agent back to work. Every kind of agent has the tool: Rook's own, Claude Code and OpenCode.
- **Rook checks `done` against facts, without a model:** jobs that still run and, in a chat's own worktree, uncommitted files (not ignored ones) and unpushed commits. The agent can explain what stays on purpose (`left`), and the explanation is kept with the goal. The main checkout is not looked at, since it may hold the owner's own work.
- **It stops asking.** After three turns in a row that change nothing (no file, commit, ended job or sub-agent, or word of a worker), or 50 without the owner, the goal is _stuck_. The owner is told, and so is the coordinator of a worker. A failed turn has the same effect. The limit of 50 is for a checkout that others change too. In a folder without git, every tool call counts as a change.
- **It leaves alone** a chat that waits for a job, a sub-agent or a worker. Rook looks at such a chat every minute, without a model, since a worker or sub-agent that the owner stops says nothing. Every 30 minutes, eight times at most, it asks the agent whether what it waits for gets on. Claude Code does not say which of its commands are servers that never end, so the agent can: `stop_waiting`.
- **A coordinator is not told of a worker's turn that its goal follows up.** It would land or close a worker that is not done.
- **The owner's hand comes first.** Stop pauses the goal, also between two turns, and so does stopping its background work, archiving the chat or closing the worker. Their next message goes on with it. Rewinding to before the message that set a goal takes the goal back. A goal answers no approval and no question, and the message that sends the agent back says that it approves nothing.

## Rejected alternatives

- **A second model that judges every stop.** It costs tokens at each turn and can be wrong both ways. The agent knows best what it left undone, and facts catch the rest.
- **Read "I will continue when…" in the answer.** It misses other wordings and would hold chats that are done.
- **Always on.** A question would be chased after its answer.
- **Require a commit or a pull request.** Not every goal ends in one. What the owner wants to see belongs in the goal's text.

## Not yet

What happens after a restart or a plan limit is [ADR 0186](0186-goals-after-a-restart.md). A worker does not get its task as a goal, and a coordinator that stops a worker pauses its goal until the owner writes to it (#77).
