# ADR 0147: A yes can hold for the rest of a chat

Builds on [ADR 0142](0142-commands-ask-on-the-host.md) and [ADR 0143](0143-writes-ask-outside-the-project.md).
Claude Code turns ask through the same cards
([ADR 0146](0146-claude-code-turns-go-through-the-gate.md)), so a yes for the
chat holds for them too.

## Context

Every command on the host asked. Without a container that is nearly every step an agent takes: one ordinary job ran 19 commands. An owner who must click 19 times stops reading the cards, and then they protect nothing.

The owner decided on 2026-12-28 that a yes may hold for the chat.

## Decision

- The command card has a third answer, **Allow every command for this chat**, and the card for a write outside the project has **Allow writing outside the project for this chat**. Each covers only its own kind.
- The yes belongs to one chat, its sub-agents included, because they ask through it. It is kept in memory, so it ends when the app closes, and a new chat starts without it.
- Cards of the same kind already waiting in that chat are settled by it.
- **Agent files always ask** ([ADR 0144](0144-agent-files-ask.md)): the card has no such answer, and the asker refuses it if it is sent anyway.
- What the gate refuses outright (sign-in files, keys, login files) stays refused. The yes answers the question; it does not change the rule.

## Limits

An allowed command can do anything the owner can, so allowing commands also lets an agent write files the write rule would refuse. The card says "every command" for that reason.

## Rejected alternatives

- **Allow one command again, by its text.** Agents rarely repeat a command exactly.
- **Allow kinds of commands** (`git`, `cargo`). Both run any program a project names, so the smaller yes would only look smaller.
- **Remember it across restarts, or for a project.** A yes given for today's job would still hold for work nobody is watching next month.
