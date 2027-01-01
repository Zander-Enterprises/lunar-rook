# ADR 0195: The rule to ask the graph first is part of the app

Supersedes where [ADR 0169](0169-graph-first-for-every-agent.md) keeps the rule.

## Context

ADR 0169 put the rule to call `code_graph` first in the base instructions, which the user can replace ([ADR 0162](0162-base-instructions.md)). The owner had saved a copy of their own before the rule was written, so their chats never got it: 11 of 89 saved sessions had called the tool. A worker in Claude Code did not even have the tool, because it came with the tools for starting workers. The owner asked for the rule to be fixed in the app, for every chat (2026-12-31).

## Decision

- **The app adds the rule itself**, in a section of its own after the base instructions, wherever the tool is offered. The base instructions no longer carry it, so nobody is told twice. Changing or emptying them doesn't remove it.
- **Every chat with a project gets the tool and the rule**: Rook's own, Claude Code, OpenCode, sub-agents and workers. Claude Code is told the name it sees, `mcp__rook__code_graph`.
- **A worker in Claude Code gets the graph and `report_goal`**, which it also lacked though its task is its goal ([ADR 0188](0188-a-coordinators-goal-covers-its-workers.md)). The tools for starting and managing workers are neither listed for it nor answered when called by name.
- **Canopy is told to ask `project_graph` first too**, before it opens a session's details or asks a session about code.

## Limits

- It is a rule, not a lock: a model can still search first. The counts of [ADR 0173](0173-graph-usage-counts.md) show whether it does.
- The sub-agents that Claude Code starts itself see the tool's description, not the rule.
- Canopy is answered from the project's own checkout. What a session in a worktree added is not in that index.

## Rejected alternatives

- **Add the rule to the owner's saved text.** The next person who saves their own loses it again.
- **Refuse searches until the graph was asked.** Plain text, settings and new files are not in the graph, and a refusal costs a call each time.
