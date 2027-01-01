# ADR 0207: Canopy shows the queue

Extends [ADR 0194](0194-needs-you-queue.md). Replaces "News of a blocked or stuck goal is a message" of [ADR 0189](0189-canopy-goals.md).

## Context

Canopy's small window showed permission and question cards only. Blocked and stuck goals were told as messages in Canopy's chat, which missed whatever stopped while Canopy was closed.

## Decision

- **Canopy shows the Sessions page's queue**, with the same component, so entries and order cannot differ. One entry shows at a time, with previous, next and a count. It starts at the first, stays on the shown entry while the list changes, and returns to the first when that entry goes. The guards of ADR 0194 hold, and a new shown entry delays clicks too.
- **Nothing shows while nothing waits.** Problems still show.
- **"What needs me?"** (or "what needs my attention", optionally after Canopy's or Rook's name) is answered by code: it shows the first entry, or that nothing needs the owner. No model reads the words or the queue.
- **It loads only while the window is shown**: on opening and on each change notice ([ADR 0179](0179-canopy-change-notices.md)), for this PC's workspaces. Its watch opens no SSH connection to other machines; only the session view's does.
- **Something moving the entry delays clicks**, also a reply growing or an error beside the queue.
- **The goal messages are gone.** The queue shows the same and also what stopped earlier, costs no model context, and keeps other sessions' words out of Canopy's transcript. Messages already saved in a chat stay.

## Rejected alternatives

- Keep the messages beside the queue: two reports of one stall, and the message puts another session's words before the model.
- A separate small card component: a second place for the order and the click guards, which would drift.
- The whole list in the small window: it would not stay small.

## Limits

- Cards are no longer polled every 2 seconds. A card whose opening sends no change notice waits for the next one.
- Hiding Canopy or opening its session view drops what was typed into an entry.
- Closed workspaces are not listed.
