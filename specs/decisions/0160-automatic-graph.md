# ADR 0160 — Automatic workspace graphs

Supersedes project activation in [ADR 0158](0158-code-graph.md).

## Context

An agent may need to trace a symbol before anyone opens the Graph tab.

## Decision

Rook indexes the active project on open and after changes. The Graph tab and
`code_graph` can also request a missing index, including for an inactive
project. An inactive project's existing index can lag behind external edits.

Rook offers the tool to every agent. Indexing still requires the built-in
sandbox and `uv`. The first use downloads Graphify without project access.
If indexing is unavailable, the tab and tool explain why.

## Alternative

A per-project switch leaves agents without a graph until someone enables it.
