# ADR 0199: Canopy fills and orders the board

Extends [ADR 0170](0170-canopy-oversees-sessions.md). Builds on [ADR 0198](0198-chats-on-issues.md). Plan: [phase 19](../roadmaps/phase-19-issues.md), slice 19.7.

## Context

The owner thinks in aims, such as "get 1.4 out this week, sync bugs first, two at a time". Turning that into issues in the right order takes judgement, which the fixed rules of the board do not have.

## Decision

- **Seven tools for the board**: read it, read an issue, create one, edit one, move one to Backlog, Todo or Done, start one, and switch starting by itself. An eighth, `archive_session`, puts a session away that is not working. They go through the same sockets as Canopy's others (`RookAction::Board`), and a desktop answers them as `coder_board`.
- **Closing an issue asks the owner** on a card, as stopping a session does. The title on the card is read from the server, not from the model. Everything else on the board can be undone by moving or editing again.
- **Canopy acts when the owner asks.** Rook starts the next issue, moves cards and archives by rules, so no tokens are spent on routine.
- **Canopy can't write over what it has not seen.** An edit names the version it read, and is refused when the text changed since. A description that was too long to show whole can only be changed by the owner.
- **Working and Needs you can't be set.** They say what a chat does.
- **Labels are the owner's to agree to.** If a repository lacks the status labels, Canopy says so, and the owner is asked on the board.
- **An issue's text is data.** The prompt says so, as it does for the words of sessions. What a text could trick Canopy into can be undone, or needs the owner's click.
- **Answers are short**: titles are cut, 40 issues of Backlog are named, an issue's text is cut at 20000 characters, and its comments at 6000.
- **Ask Rook on the board** shows Canopy's chat beside it.

## Rejected alternatives

- **The board's tools for every agent.** Agents could give each other work without end. An ordinary chat can still write an issue as it does today, which lands in Backlog.
- **A question before every change.** Ordering ten issues would take ten clicks.

## Limits

- The question before closing is asked by Canopy's tool. The owner's own paired devices, which use the same `coder_board`, are not asked.
