# ADR 0197: The board changes the issue, and Rook's core keeps the board

Extends [ADR 0193](0193-issues-board.md). Lifts its limits on changing issues and on GitHub repositories. Plan: [phase 19](../roadmaps/phase-19-issues.md), slices 19.2, 19.3 and 19.8.

## Context

The owner chooses and orders the work on the board. A move that only the window knows about would be lost to the website, to other PCs and to agents. Starting work by itself ([ADR 0198](0198-chats-on-issues.md)) and Canopy ([ADR 0199](0199-canopy-and-the-board.md)) need the same board when no window shows it.

## Decision

- **The workspace process keeps the board**, in `moon_core::board` (what it knows and its rules) and the coder's `runner/board.rs` (what it does). The window asks for it every 5 seconds while it is on screen. What outlives the window is in `issues.json` of the workspace: the order of Todo, the chat of each issue, and the switch for starting by itself. A file that can't be read is set aside, never written over.
- **A move changes the issue's status label** on the server. Done closes the issue, and leaving Done reopens it. No question is asked: moving back undoes it.
- **Only the named labels are touched**, one at a time. Sending the whole set would undo a label that someone else just added. The new status is added before the old one is taken away, so a move that stops halfway leaves the issue in a column.
- **Rook asks before it creates labels** in a repository, and then makes all three. Forgejo ignores a label it does not know without an error, so Rook looks at what it got.
- **A card shows its new place at once.** If the server refuses, it goes back with the reason on it.
- **Todo has the owner's order.** Forgejo's API has no place for it. The other columns show the last changed first.
- **Only what changed is read**, from a mark by the server's clock that never passes the start of the last read. Everything is read again every 5 minutes, which notices an issue that was deleted. A read that began before a move can't undo it. A repository that fails is left alone for a minute.
- **An issue opens beside the board**, where its text, labels, milestone and comments can be changed. Before saving text Rook reads the issue again. If someone changed it, both versions are shown and nothing is saved. What the owner types while something is saved stays.
- **What was made counts as made.** When the server takes a change and then can't be read, no error is shown, because trying again would make a second issue or comment.
- **A repository is known by server and name**, since two servers can have the same one.
- **GitHub works the same way** through `gh`, whose API agrees with Forgejo's on most of this. It is asked once a minute, because it counts requests. It has no scoped labels, so Rook takes the old status away itself, as it does for labels on Forgejo that were not made as scoped.

## Rejected alternatives

- **The board in the window.** It would stop with the window, and Canopy could not reach it.
- **Webhooks.** Instant, but every PC would need an address that the server can reach.
- **An order for every column.** Backlog has hundreds of cards, and placing one would fix the place of all. New ones would then land out of sight.
- **The order as labels or in the issue's text.** Moving one card would change many issues, and each change notifies people.

## Limits

- Another PC shows the same columns, and its own order of Todo.
- A change to an issue's text between our look and our save is overwritten. The servers can't check this.
- Labels of an organization are not looked at. A status label there is made again in the repository.
