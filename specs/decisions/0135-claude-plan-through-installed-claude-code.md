# ADR 0135: Claude plans through the installed Claude Code

Supersedes [ADR 0133](0133-remove-claude-code.md), and replaces the design of [ADR 0131](0131-claude-subscription-through-claude-code.md).

## Context

A Claude Pro/Max plan covers Claude Code, not other tools: Anthropic's
terms forbid a third-party app from offering the Claude sign-in or
holding its token, and allow running the unmodified CLI, `-p` mode
included, under the user's own sign-in. ADR 0131 did run the CLI, but
installed a second copy, kept a `setup-token` token in moon-ide's
keyring, and bypassed every permission.

## Decision

- Provider kind `claude_code`. A turn is one `claude -p` process in
  streaming JSON mode, resumed by Claude Code's session id. `base_url`
  holds the command, `claude`.
- **moon-ide never handles the sign-in.** It runs the user's installed
  CLI and asks `claude auth status`. API-key variables are dropped from
  its environment, so the plan pays and not a key that happens to be set.
- **Claude Code's permission rules apply.** What they want asked shows
  as a question card with the full command or path. Only an explicit yes
  allows; skipping the card, or stopping the turn, refuses. "For this
  session" grants stay in memory and are never written to the project.
- **It runs on the host**, where the sign-in is, also when the workspace
  has a container. The permission rules are the boundary there.
- One-shot calls (commit messages, branch names, titles) go to
  `claude -p --restricted` without tools, on `haiku` unless the provider
  names a cheap model.
- A session can't be rewound while it runs in Claude Code: Claude Code's
  own transcript wouldn't follow. It can move to another provider, which
  gets the whole conversation from our records. Moving to Claude Code,
  also for the second time, starts a new session there, handed the
  conversation as text. (At first a session stayed in Claude Code for
  good. When another plan's limit ran out, continuing with Claude then
  meant never getting back.)
- moon-ide's own sub-agents can't use it; Claude Code brings its own.

## Rejected alternatives

- **The subscription token in moon-ide's own loop.** Forbidden.
- **`bypassPermissions`.** Without a container it lets a model run
  anything as the user.
