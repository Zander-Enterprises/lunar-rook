# ADR 0194: One list of everything that needs the owner

Extends [ADR 0187](0187-sessions-page.md). Answers cards as in [ADR 0171](0171-canopy-answers-every-request.md). What Canopy's model is told is extended by [ADR 0208](0208-canopy-finds-what-needs-the-owner.md). Extended by [ADR 0210](0210-setting-a-stalled-chat-aside.md): a stall can be set aside. Extended by [ADR 0211](0211-pull-requests-in-the-queue.md): finished pull requests wait in a last group.

## Context

With many sessions, what waits for the owner was spread out: one card at a time above the list, blocked goals and failed turns as rows further down.

## Decision

- **One list on the Sessions page** takes the place of the single card, for every open workspace on this PC. Order: permissions and questions, then blocked goals, then stalled sessions (a failed turn, a stuck goal, a cut-off turn). In a group the longest wait comes first.
- **One rule, in the workspace process.** A session's facts carry `need` (kind, since, why), worked out from the same state the list shows. The page only shows it. For a permission or a question `why` is empty: facts also reach places a card's text must not go.
- **Code does all of it.** No model reads, orders or sums up an entry, and only the owner answers a card.
- **A click never lands on an entry that moved.** Pointer clicks wait a moment after the order changes, and an answer is refused once its entry left. While the owner types, entries keep their places.
- **Every card shows**, also one of a session that the list below leaves out, such as a scratch chat.
- **"Nothing needs you" is said only when every open card and listed session was checked.** A running workspace that did not answer is named, unlike a closed one, and asked again every 5 seconds until it answers.
- **A card Canopy can't show** still gets an entry, which says to answer it in the session's chat.

## Rejected alternatives

- Work the rule out in the page: Canopy (#125) and the board (#119) need it too, and two copies would drift.
- Order by how many sessions an entry holds up: Rook does not know which issue needs which.

## Limits

- Stalled sessions of the last 7 days show until they go on, are archived or are set aside ([ADR 0210](0210-setting-a-stalled-chat-aside.md)).
- A session that was last written more than 7 days ago and is not open is not read, so its blocked goal does not show.
- A blocked or stalled scratch chat in a workspace with projects is not listed. Its cards are.
- A question that replaces another one with the same call id, in the moment before the page reloads, could get the answer meant for the first. Permissions have ids of their own.
- Waiting times move only when the list changes.
- Canopy's popup shows this list one entry at a time ([ADR 0207](0207-canopy-shows-the-queue.md)).
