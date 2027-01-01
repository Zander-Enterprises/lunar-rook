# ADR 0202: A turn that goes silent ends

Extends [ADR 0177](0177-workers-resume-after-jobs.md) (when a turn is over).

## Context

Workers were left alone for a night and showed "Writing" for six hours. They had finished. Rook waited for one more answer that never came, and the coordinator's messages queued behind the turn. ADR 0177 removed that cause, but every engine could still wait without end: for a program that hangs, a connection that dies without closing, or a signal that a new version no longer sends. A worker that shows as busy and isn't is worse than one that stopped: nobody looks at it.

## Decision

- **Silence has a limit.** A turn ends with an error in the chat when its program says nothing for:
  - 15 minutes while its model should be at work. Claude Code gives its own model ten before it asks again, and a local model can need minutes to read a long chat.
  - 60 minutes while a tool runs. Most tools say nothing until they end, and commands have shorter limits of their own.
- **An answer without its end is an end.** When Claude Code has answered all it was sent and is silent for a minute, the turn is complete, not failed.
- **Waiting for the user is not silence.** An open card stops the clock.
- **Only work counts.** Claude Code's `keep_alive` and `tool_progress` say that the program is there, not that it gets on.
- **The coordinator hears of it** as of any failed turn. What was done stays, and the next message goes on in the same session.
- **Rook's own model requests** have the 15 minutes for each piece of a reply. Running out counts as a network failure: it is sent again as those are, and the chat shows each new try.

## Rejected alternatives

- **A limit on the whole turn.** Good work can take hours.
- **Ask the program whether it is still there.** A hung turn in a healthy process says yes.
- **Only mark the chat as "maybe stuck".** It would go on holding back the messages behind it, and someone has to be there to see it.
- **Go on by itself.** A turn that hangs for a reason would hang again, all night, on the user's plan.
- **A setting.** Nobody has needed another limit yet.
