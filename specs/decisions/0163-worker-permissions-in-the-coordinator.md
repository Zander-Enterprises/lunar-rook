# ADR 0163: A worker's permission card can be answered in its coordinator's chat

Builds on [ADR 0142](0142-commands-ask-on-the-host.md),
[ADR 0147](0147-allow-for-this-chat.md) and
[ADR 0149](0149-sessions-from-any-chat.md).

## Context

A worker asked for permission only in its own chat. With several workers the
user had to open each one to click a card, while each worker stood still. The
coordinator's chat said only that a session needed an answer.

## Decision

- Open permission cards of a chat's workers show above that chat's composer,
  oldest first, each with the worker's name. The name opens the worker.
- It is the worker's own card shown in a second place, not a copy: an answer in
  either chat settles both.
- **Only the user answers.** The card is not sent to the coordinator's model,
  and `respond_to_worker_prompt` still refuses it.
- **A yes stays with the worker that asked.** "This chat" on the card reads "this
  worker's chat" here, and a yes covers neither the coordinator nor other workers.
- The cards take no clicks for half a second after the list changes: an answered
  card lets the next slide under the pointer, where a double click would
  approve it unread.
- A worker's plain questions (`ask_user`) stay in its own chat, since the
  coordinator may answer those.

## Limits

- Desktop only. The phone companion still shows the card in the worker.
- A disconnected worker keeps showing its cards in its former coordinator, as
  its session stays listed there.
- After the window reloads, a card already open shows once the worker's chat is
  opened, because the panel learns of cards from live events.

## Rejected alternatives

- **Ask through the coordinator's session in the backend**, as sub-agents do.
  The prompt would belong to a session whose turn isn't waiting, and a message
  typed to the coordinator would count as a no to the worker.
- **One yes for all workers.** Fewer clicks, but it allows commands from
  workers whose requests the user has not seen.
