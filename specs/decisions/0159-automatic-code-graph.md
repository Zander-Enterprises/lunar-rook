# ADR 0159 — Automatic code graph

Supersedes the opt-in and manual indexing decisions in [ADR 0158](0158-local-code-graph.md).

## Context

Agents need current relationships before they start reading source. Requiring the user to enable and rebuild each project's graph makes it easy to query stale data.

## Decision

Enable Graphify by default. A workspace opt-out disables both agent access and automatic indexing. Manual builds remain available. The first run may download the pinned tool through uvx. Code extraction stays local.

Index on activation and after batches of working tree changes, including external edits, moves and deletions. Ignore generated graph output. A change during a build schedules another pass. Agents querying an inactive project refresh it on demand because only the active project receives filesystem events.

Keep the sidebar and MCP queries on the same graph. Refresh existing browser exports too. Source remains authoritative while updates are pending.

## Alternatives

- Rebuilding on every write wastes work during saves and branch changes.
- Clustering every project adds CPU cost for a layout only the browser export uses.
- A separate watcher per agent duplicates indexing and misses edits between sessions.
