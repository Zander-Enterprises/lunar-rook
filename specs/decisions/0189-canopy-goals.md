# ADR 0189: Canopy sets goals and hears when one stops short

Superseded in part by [ADR 0207](0207-canopy-shows-the-queue.md): the news of a blocked or stuck goal.

Amends [ADR 0170](0170-canopy-oversees-sessions.md). Builds on [ADR 0178](0178-goals.md), [ADR 0179](0179-canopy-change-notices.md) and [ADR 0187](0187-sessions-page.md).

## Context

The owner wants to say "keep the water worker going until its PR is open" to Canopy, and to hear there when that stops working.

## Decision

- **`set_goal` is an eighth tool.** It sends the session the owner's `/goal` message (`RookAction::Send`), so the goal is recorded as when typed. An empty goal and `stop` are refused.
- **No card asks for a yes**, as with `send_to_session`: the owner asked for it in words, and a goal ends by `/goal stop` or a stop. Canopy asks in chat when the session is unclear or already has another unmet goal.
- **One state.** The listing and the digest carry `facts.state` and the goal from the same facts as the Sessions page. A chat without facts (closed workspace, not read) shows the plain flags.
- **News of a blocked or stuck goal is a message in Canopy's chat, not a turn.** It costs no tokens and the model reads it with the owner's next message. It waits while a turn runs.
- **Change notices drive it.** The popup process lists again on a notice and compares goal statuses with the last known ones. A status is told once. A chat seen for the first time is told only if it was written since the popup started.
- **Other sessions' words are data.** The message quotes title, goal and note under a line that says so, and Canopy's prompt says the same of every result.
- **No tool answers a card** (unchanged). A goal sent to a session with an open card does not skip it.

## Rejected alternatives

- A model turn for each stall: spends tokens with nobody asking, and acts while the owner is away.
- A user message or queued steer: it would look like the owner's words.
- A second notification: each workspace already raises one ([ADR 0089](0089-turn-finished-notification.md)).

## Limits

- What stopped short while the popup was not running is not told.
- A goal that resumes and stops again between two looks, about a second, is not told twice.
- A hidden popup is not raised.
- The message is stored as the agent's own, so its quoted text reaches the model in that role.
