# ADR 0171: Canopy answers every request an agent puts to the owner

Supersedes [ADR 0166](0166-canopy-local-permissions.md).

## Context

Canopy is the owner's assistant for the whole PC, separate from Rook's development, and agents in any workspace on it ask the owner things. ADR 0166 let Canopy show only one-time answers, and left chat-wide grants, session grants, cloud consent and agents' questions to the IDE. The owner then has to switch to the IDE for most cards, which is what Canopy is meant to spare them.

## Decision

- **A card carries its real options.** Canopy lists each open card with its kind (command, outside write, agent file, cloud, folder, Claude Code permission, question), the question text, and the exact options and ids the IDE offers: yes, yes for this chat, yes for this workspace's cloud models, Claude's "for this session", no, and a question's own choices, multi-select and free text. Cards from background workers and every session on this PC are listed, and an agent's own `ask_user` is tracked like the others.
- **One rule, not two.** An answer is the IDE's own answer (`QuestionAnswer`s) resolved on the same prompt registry that `coder_respond_to_prompt` uses. What an option means stays with whoever raised the card (`owners_answer` for host cards, `permission_response` for Claude Code). Canopy has no mapping of its own.
- **Binding and first answer wins.** An answer must name this workspace, an existing session, a call id open in that session, and a prompt still parked. It must use only question ids and option ids on the card. Typed text is taken only on a question: on a permission it would count as a no, so Canopy refuses it. A refused answer leaves the card open; a stale, mismatched or second answer is refused with "no longer pending".
- **Local only.** The channel stays the owner-only socket of this PC, outside model messages and SSH. Controlling a PC's Canopy over Tailscale may come later; it would need its own decision on authentication.

## Rejected alternatives

- **Keep grants and cloud consent in the IDE.** Safe, but it sends the owner back to the IDE for the answers that matter most.
- **Canopy-specific allow and deny buttons mapped to option ids.** A second rule per card kind that drifts from the IDE's.
- **List cards from saved history.** History cannot say whether a request is still live.
- **Voice or natural-language replies as answers.** Ambiguous for a permission.
