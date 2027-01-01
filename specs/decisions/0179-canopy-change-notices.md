# ADR 0179: Canopy reloads its session list on change notices

Extends [ADR 0165](0165-rook-assistant.md). Extended by [ADR 0207](0207-canopy-shows-the-queue.md): Canopy also subscribes while it shows the queue, on this PC only.

## Context

The session view asked every workspace for its full list every 15 seconds, changed or not, and showed changes late.

## Decision

- **A notice has no content.** Each workspace process (desktop and headless) listens on `<workspace>/rook-changes.sock`: owner-only, same-user peers, outside the container mount, like the other Canopy sockets. It writes one byte on connect and one per coder event that moves a list row. It reads nothing. Canopy then lists as before.
- **Remote machines** use the same SSH target: `moon-remote assistant --watch` follows that PC's sockets and prints a line per burst, until stdin closes.
- **Lifetime.** Canopy subscribes while the session view is mounted. A lost stream is retried with doubling backoff, capped at 5 s locally and 30 s over SSH. The catalog is re-read every 30 s for added or removed local workspaces.
- **Coalescing.** Notices within 1 s become one reload of the machines that changed.
- A process or `moon-remote` without this shows changes only on open or refresh.

## Rejected alternatives

- The `coder_events` stream on `instance.sock`: headless workspaces do not offer it, and it carries the whole transcript token by token.
- A new `RookAction`: that enum is a one-shot request and is forwarded over SSH as such.
- Watching session files: misses turns starting and ending.
