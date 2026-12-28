# ADR 0149: Any chat can start a session with any of the user's models

Builds on [ADR 0125](0125-any-session-runs-workers.md),
[ADR 0135](0135-claude-plan-through-installed-claude-code.md) and
[ADR 0139](0139-one-model-list.md).

## Context

In a Claude chat the owner asked for Astra. Claude Code has no tool for
that, so Claude started the `codex` program with a shell command. The work
then happened outside the app: no session to open, nothing to steer or stop,
and no permission cards. Chats on other providers had `spawn_worker`, but
could not say which model a worker runs on.

## Decision

- **`spawn_worker` takes a `model`**, by the name a person would use. It is
  looked up among the models the user chooses from, so an agent can't use one
  they left out. A name that fits none or several is refused with the choices,
  before a branch or session is made. The tool's description lists them.
- **Claude Code turns get the same worker tools** as every other chat. They are
  an MCP server of type `sdk`: Claude Code sends its messages over the turn's
  own pipe (`mcp_message` control requests) and we answer there
  (`runner/claude_tools.rs`). No port, no program to start.
- The tools are allowed without a question, as in other chats. What the new
  session then does is judged there, by the same gate.
- Four of them are always in Claude's view; it looks up the rest when needed,
  so a chat that starts no sessions pays little for them.
- **Agents are told not to reach another model through its own program**
  (`codex`, `claude` and the like). It is an instruction, not a rule of the
  gate: the program may be what the user wants to work on.
- A session takes over what the user allowed for the chat that starts it
  ([ADR 0147](0147-allow-for-this-chat.md)), since the chat could have run the
  same commands itself. Later answers aren't shared.
- The chat is told when its session finishes **or stops with an error**, such
  as a plan's limit. It isn't told about a permission card there: only the user
  can answer it, and the chat's activity line and the sessions list show it.

## Rejected alternatives

- **An MCP server on a local port.** Any program of the user's could call it.
- **Making a Claude chat's own `Task` run other models.** Claude Code runs its
  sub-agents itself and only with Claude's models.

## Limits

The `sdk` server type is documented for Anthropic's Agent SDK, not for programs
that speak the protocol themselves, as this one already does for permissions.
Checked against Claude Code 2.1.354.
