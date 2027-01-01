# ADR 0208: Canopy's model finds every chat that needs the owner

Extends [ADR 0170](0170-canopy-oversees-sessions.md) and [ADR 0194](0194-needs-you-queue.md).

## Context

`list_sessions` named 25 sessions with running ones first, so on a busy PC a blocked chat could be missing and "tell the blocked one to go on" failed. The model got a session's state and goal, not how far it was.

## Decision

- **Those that need the owner come first and are all listed**, in the queue's order, however many there are. The others fill what is left of 25. The rule is the session's `need` (ADR 0194); there is no second one.
- **A listed row says the kind only** (`needs_owner`). A card's text, options and `why` are never told.
- **The digest adds, when there is something to say:** the pull request (200 characters), the last 3 commits and the first 3 things waited for (80 each, the rest counted), whole minutes of the current stall and of the ended ones. Goal text and note are cut at 200.
- **All of it is data**, as titles and goals are: other sessions wrote it, the pull request's address included.
- **A whole `session_digest` result stays under 21 000 bytes**, up from 6000. The old figure covered the digest alone and plain letters. This one covers every field at its cap in four-byte characters. A usual result is far smaller.
- **A one-line cut drops control characters**, which JSON would write as six bytes each.

## Rejected alternatives

- A higher cap on the listing: any number can be outgrown.
- A second tool for what waits: one more call, and the model has to know to make it.
- Give the model times: it has no clock, and would have to work out lengths.

## Limits

- The listing grows with the number of sessions that need the owner.
- The listing groups by workspace, so the queue's order holds within each one.
- A session that has no facts (closed workspace, or not open and last written over 7 days ago) is not known to need the owner.
- Session and call ids are not cut, since they are passed back. The 21 000 bytes assume 64 characters or fewer.
