# ADR 0187: One page shows and controls every session on this PC

Extended by [ADR 0194](0194-needs-you-queue.md): one list of what needs the owner takes the place of the open cards.

Extends [ADR 0170](0170-canopy-oversees-sessions.md) and [ADR 0179](0179-canopy-change-notices.md). Builds on [ADR 0178](0178-goals.md).

## Context

Following the agents meant switching between workspaces. Canopy's popup listed sessions, without goals, stalls or progress.

## Decision

- **A Sessions screen** in every workspace window: open cards, the session list, a log, and Canopy's chat. The list is the popup's own component. The page lists the open workspaces of this PC only, without archived chats.
- **The workspace process says what a chat does**, not the page. A listing carries `facts` per session (`coder_session_facts` over the same sockets). The first that holds: a card waits (waiting for the owner); a turn runs (working); the goal is blocked (waiting for the owner); a job, sub-agent or worker will wake it (waiting for a job); a failed turn or a stuck goal (stalled); a paused goal (idle); a met goal (done); a turn with no end that the user did not stop, or a goal with nothing at work on it (stalled); else idle.
- **Done means a met goal.** A chat that only stopped talking is idle.
- **Past facts come from the chat's file**, read again only when it changes, and only for chats written in the last 7 days or open. Worked time is the time between the records of a turn, leaving out waits on `ask_user` and silences over 30 minutes. Stalled time runs from a failure, a stuck goal or a cut-off turn until it goes on. Commits are the lines git printed for `git commit`; a pull request is the address printed by `gh pr create` or a `forgejo-api POST …/pulls`.
- **Answers, messages, stop and goals take the present paths.** Cards are answered as in [ADR 0171](0171-canopy-answers-every-request.md), from the app's own window. A goal is the owner's `/goal` message. Stop asks first, and also stops a goal between two turns.
- **Notifications stay where they are** ([ADR 0089](0089-turn-finished-notification.md)): each workspace process already tells once of a card, a question, a blocked or stuck goal and a failed turn, while its window is not focused. The page raises none of its own, which would tell twice.
- **Canopy's chat stays in the popup process**, which alone has the overseer's tools. The page reads and writes it over the popup's same-user socket and follows its change notices. Opening it runs what Super+R runs.
- **No timer asks for state.** The page reloads on change notices, which now also say when a card opens or closes, a goal changes and a job starts or ends.

## Rejected alternatives

- A second overseer chat in each workspace window: it would take the window's own chats their tools, and split Canopy's history.
- A state tracker that times changes while the page watches: it forgets on restart and needs the page open.
- Ask the Git host for commits and pull requests: network calls for a list.

## Limits

- A chat cut off by a restart shows as stalled, but nothing notifies of it.
- A wait on a permission card counts as work up to 30 minutes, and stalled time includes a sleeping PC.
- The page's message to Canopy uses the popup's current model, without reading the settings again.
- Other PCs need their own decision on authentication.
