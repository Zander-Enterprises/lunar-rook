# ADR 0169: The code graph comes first, for every agent

Supersedes the offer in [ADR 0160](0160-automatic-graph.md): the graph is still indexed automatically, but the tool is no longer offered unconditionally.

## Context

Agents read and grep whole files to learn what uses what, which costs context. The index exists ([ADR 0158](0158-code-graph.md), 0160), but nothing told agents to use it, OpenCode chats could not call it, and Canopy's folder-less chat was offered a tool that always fails with `NoActiveFolder`.

## Decision

- **The base instructions say so** ([ADR 0162](0162-base-instructions.md)): for relationships between code call `code_graph` first, read only the lines it points to, and fall back to grep when the index is unavailable. Native, Claude Code and OpenCode chats all get that text.
- **Offered wherever a project exists.** Native sessions, coordinator workers (ordinary sessions) and sub-agents get it through `graph_definition_for`. Claude Code gets it through Rook's MCP server and sees it without searching (`alwaysLoad`).
- **OpenCode gets it through a loopback MCP server** (`runner/graph_mcp.rs`), started per turn on a random port and handed to OpenCode in `session/new` with a random key. It serves `code_graph` only and stops with the turn. This replaces the "no app tools" limit of ADR 0156 for this one tool.
- **A session with no project is not offered it.** That is Canopy's chat, which delegates code work to Rook sessions that do get the rule.

## Rejected alternatives

- **A stdio MCP program for OpenCode.** It would run inside the sandbox with no way to reach the app's index.
- **Leave the tool offered everywhere and let it fail.** Each failure costs context for nothing.
- **A separate always-on prompt section.** It would ignore the user's edits to the base instructions, which ADR 0162 promises.

## Limits

- A project whose `AGENTS.md` carries the Agent Bible title gets the base text once, from the project, so the rule only reaches it if that copy has it.
- Any program in OpenCode's sandbox can read the key and call `code_graph` of that project during the turn; it reads nothing the sandbox does not already show.
