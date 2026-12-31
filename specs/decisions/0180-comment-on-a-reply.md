# 0180: Comment on part of a reply

## Context

Answering one point of a long reply meant retyping or pasting it, so the
agent had to guess what "that" referred to.

## Decision

Select text in an agent reply, comment on it, and the pair becomes a
composer chip. Chips stack and ride in the trailing `<context>` block as
`<reply_quote>` elements (wire shape in [coder.md](../coder.md)). The
draft being typed is never touched. Only reply text can be quoted, not
tool output, thinking or user messages.

It works in the main chat, the sub-agent view, a pull request's "Ask the
agent" and the phone companion, where the Comment button sits above the
message box so it stays clear of the system's selection menu.

Quotes are read back only from the head of the block, which the app
alone writes, so a captured file cannot pose as the user's comment.

## Rejected

- Pasting `> quote` into the draft: it clutters what the user is typing.
- An inline `@`-token like code selections: the quote's life would then
  depend on the draft text.
