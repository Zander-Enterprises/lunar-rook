# ADR 0211: Finished pull requests wait in the queue until they are merged

Extends [ADR 0194](0194-needs-you-queue.md) and [ADR 0210](0210-setting-a-stalled-chat-aside.md). Logins as in [ADR 0193](0193-issues-board.md).

## Context

A finished pull request waits for the owner, but showed only as small text on a row. Rook knows its address, because the session printed it, but not whether it was merged. Without asking, merged ones would stay in the queue for ever. The owner agreed that Rook asks Forgejo and GitHub.

## Decision

- **What is listed.** The pull request of a recent or open chat in a project that is finished with it: no `need`, not working or waiting for a job, not archived. One entry for each address, of the chat written last. Open ones, and ones never answered or last known to be open that could not be asked about, which say why. One last known to be merged or closed is not listed.
- **Of whom it is asked.** Only the server of the project's own `origin`, and only when the printed address is exactly `<that repository's page>/pulls/<number>` (`/pull/` on GitHub), host, owner and repository compared without case. Only the number is taken from it. Anything else is never asked about and is not listed.
- **What.** One read: `GET /repos/<owner>/<repo>/pulls/<number>`. It takes the state, whether it was merged, the title and when it was opened. Less than all four is no answer.
- **With what login.** Forgejo: the one saved for that server in `~/.config/forgejo/`, else `fj`'s, as for the Issues board. GitHub: `gh`'s.
- **When.** Only when the queue asks: as it opens, every minute while visible, when it becomes visible after a minute or more, and after the owner set a pull request aside or answered a Merge card. No timer in the workspace process, and no look on change notices.
- **How much.** A question asked less than 50 seconds ago is not asked again, so several windows together ask once a minute. A merge is final. One Rook does itself is known at once: it waits behind no question, and a look that comes meanwhile waits for it. One question at a time for each address, 4 at once, 30 for each workspace and look, newest chat first. One request has 10 seconds, a look 20.
- **Setting aside** hides the address of that chat until the chat is written to again, whichever chat names it, and it is not asked about meanwhile. The workspace takes the address from the chat. The caller sends the one the owner saw, which is only compared: when the chat names another by now, nothing is set aside. It is the second list in `set_aside.json`.
- **A review's Merge card** ([ADR 0201](0201-review-and-merge.md)) stands in the same group, and its pull request has no second entry. The card names it from the workspace's record of the review, not from its text, spelled as the queue spells it where the project's `origin` matches.
- **Canopy's model** gets no tool for any of this.

## Rejected alternatives

- The owner clears merged ones by hand: a queue that never empties stops being looked at (ADR 0210).
- A timer in the workspace process: it would use the login while nobody looks.
- Asking through the printed address: an agent's output would say where the login goes.

## Limits

- With two windows open, one can reuse an answer of nearly 50 seconds and look again a minute later, so an entry can take up to about two minutes to leave.
- A pull request of another repository or server than the project's `origin` is not listed, and neither is one of a chat outside a project.
- A chat last written more than 7 days ago that is not open is not read.
- What is past the cap of 30 is not listed until others leave. It is logged.
- What was learned is kept in memory only.
- A question cut off by the 20 seconds of a look is not remembered, so another window may ask again sooner.
- A merge that takes longer than a look shows "the server took too long" until the next one.
- With the same repository in two open workspaces, each keeps its own marks.
- A mark ends when anything writes the chat, as in ADR 0210.
