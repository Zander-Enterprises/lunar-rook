# ADR 0201: A finished pull request is reviewed, and merged on the owner's click

Builds on [ADR 0150](0150-models-per-job.md) and [ADR 0200](0200-pull-request-clean-up.md).

## Context

The chat that wrote a change is a poor judge of it, and a review had to be
started by hand.

## Decision

- When a pull request holds all of its chat's work (the moment of the clean-up),
  Rook starts a chat on the Review job's model. It is listed and opens like any
  chat, and does not move what the owner has open.
- Its work folder stands on the pull request's exact commit, detached: git allows
  a branch in one folder only, and the author may need theirs. The clean-up's
  "pushed" and "branch" rules don't fit it: it goes to the trash when the
  review's turn ends, also a failed or stopped one, and stays if anything in it
  changed.
- The pull request's branch and commit are what the forge says (ADR 0200), asked
  again right before a review starts: a merged or moved one gets none. A review
  that fails to start is not tried again until a later turn ends.
- `reviews.json` beside the project's chats records reviewer and commits per
  pull request: one review per commit, by the same reviewer. An unreadable
  record starts none.
- A verdict counts only for the commit its turn began on, and a reviewer moves to
  a new commit only between turns. A review that fails to start leaves no record
  and no checkout. The
  reviewer's chat is saved as soon as it is named, so a crash leaves no record
  of a reviewer that does not know it is one.
- A reviewer has no file-writing or delegating tools, is not told the task flow,
  and never gets a reviewer.

## The merge card

- A reviewer ends with `finish_review`, which raises a card through the prompt
  registry ([ADR 0171](0171-canopy-answers-every-request.md)), so it is in the
  chat and in Canopy and the first answer counts: **Merge**, **Send the findings
  to the author**, **Not now**.
- Rook merges, squashing, only from that resolved answer, and only when the card's
  own option is picked alone with nothing typed. The address and commit are
  Rook's record, not the model's words; no agent can answer the card.
- The address comes from agent output: owner, repository and number are read
  from its end, checked, and must match the project's `origin`. The forge is
  given the reviewed commit and refuses a moved branch. Forgejo goes through
  `forgejo-api`, which holds the sign-in; GitHub through `gh`.
- This narrows [ADR 0120](0120-pr-state-controls.md)'s "no agent reaches
  these": an agent may now ask, and the owner's click still does it.
- A card is not kept across a restart: nothing is merged then.
- The card waits as long as it takes: Claude Code would give the call up after
  about 28 hours, so a reviewer's server entry raises that to 24 days and its
  calls are never moved to the background.

## Rejected alternatives

- **The reviewer runs the merge after a yes:** it could merge another commit, or
  without a yes.

- **A `task` sub-agent:** cannot run on a Claude plan, and has no chat to talk to.
- **A review on the author's branch:** git refuses a second checkout of it.

## Limits

Commands can still write in the sandbox. A pull request a `task` sub-agent opens
is not noticed. A model run through OpenCode gets no Rook tools.
