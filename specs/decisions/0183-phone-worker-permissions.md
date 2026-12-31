# ADR 0183: The phone answers worker permission cards in the coordinator's chat

Supersedes the "desktop only" limit of
[ADR 0163](0163-worker-permissions-in-the-coordinator.md). Its rules hold on the
phone too: only the user answers, a yes stays with the worker that asked, plain
questions stay in the worker's chat, and new cards take no taps for half a second.

## Context

The phone only holds the transcript of the chat it has open, and is often opened
after a card was raised, so it cannot learn of worker cards from events alone.

## Decision

- The phone asks the IDE for them (`coder_worker_permissions`, the chat's id), on
  opening a chat, on reconnect, and when a permission card opens or settles.
- An answer names the card's folder, session and call id in
  `coder_respond_to_prompt`. Only that session's card can take it, once. A card
  that no longer waits is refused and leaves the screen.

## Limits

- An IDE older than this shows the phone no worker cards.
- A card event lost on a slow link leaves the list behind until the next card
  event, reconnect or reopening the chat.
- The worker's name on the phone does not open the worker.

## Rejected alternative

**Collect the cards from live events, as the desktop does.** It would miss every
card raised before the chat was opened.
