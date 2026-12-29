# ADR 0164: A chat keeps its model

## Context

A chat stored a model only when the user picked one in its model menu. Any
other chat followed the default from the settings on every turn. So when the
default went from Astra to Opus, every chat that had never been touched went
with it, in the middle of its conversation. Only chats with a pick stayed.

## Decision

- **A chat's first turn saves its account and model with the chat.** From
  then on only the chat's own model menu changes them. A change of the
  default, an account's model or the workspace's pin leaves it alone.
- The default is what new chats start with. A chat without messages still
  follows it.
- A chat from before this decision keeps what its next turn uses.
- A chat whose account was removed is not given another one to keep.
- An account whose own program chooses the model (Claude Code with no model
  set) keeps the account and leaves the model to the program.

The thinking level still follows the default until it is set in the chat.

## Rejected alternatives

- **Saving it when the chat is created.** An empty chat left open would
  ignore a default the user changed before writing the first message.
- **A lock button.** The user would have to press it in every chat to get
  what they already expect.
