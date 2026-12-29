# ADR 0158 — Local code graph

## Context

Tracing callers and dependencies by reading entire files can fill an agent's context. Developers also need a way to inspect the relationships an agent finds.

## Decision

Use Graphify's local code index in `graphify-out/` for both the Graph sidebar and an optional workspace MCP preset. Build explicitly per project through the workspace host. Pin the same Graphify release for extraction and queries. Disable LLM extraction and Graphify query logging.

Advertise a short query example so agents can skip the full MCP catalog. Default to an 800-token retrieval budget. Source remains authoritative.

## Alternatives

- Automatic indexing on open or save would download tools or consume CPU without an explicit request.
- Embedding generated HTML would run project-controlled scripts inside the IDE. Show a searchable neighborhood from graph data and keep the full browser export separate.
- Sending the whole graph with each turn would defeat the context savings.
