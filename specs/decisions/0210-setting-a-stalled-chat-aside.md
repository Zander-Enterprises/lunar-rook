# ADR 0210: A stalled chat can be set aside

Extends [ADR 0194](0194-needs-you-queue.md). Replaces "Dismissals are per workspace" of [ADR 0114](0114-sessions-in-the-sidebar.md).

## Context

A chat that failed days ago stayed under "Needs you", and a queue that never empties stops being looked at. The session list could dismiss its row, but each window kept that record, so the queue knew nothing of it.

## Decision

- **The workspace process keeps the record**, in `set_aside.json` beside the project's chats: the chat's id and when the chat was last written as it was set aside. A mark holds until the chat is written to again. It is forgotten when the chat is deleted, and the oldest fall off after 500. The file has a list per kind of entry; the second is for pull requests ([ADR 0211](0211-pull-requests-in-the-queue.md)).
- **Only a stall can be hidden**, and since ADR 0211 a pull request. The one rule of ADR 0194 gives a stalled chat with a mark no `need`; its state stays `stalled` and its facts say `set_aside`. A card or a blocked goal shows with or without a mark.
- **Only the owner sets aside**: the queue's button (`RookAction::SetAside`, refused unless the chat is stalled now) and "dismiss" in the session list, which also takes finished rows and refuses one with an open card. Canopy's model has no tool for it.
- **What the Issues board counts** before it starts more work is the same `need`, so a chat that was set aside no longer holds it up.
- **A record that can't be read counts as empty.** Its chats only show again.
- **No migration.** What was dismissed before shows once more.

## Rejected alternatives

- A flag in the chat's own file: writing it changes the file's time, which is what the mark is compared with.
- A record per window, as before: setting aside in one place would not count in another.
- End a mark by the chat's last message instead of its file time: more to read for the same answer.

## Limits

- Anything that writes the chat ends the mark, also renaming or archiving it.
- Two Rook processes with the same project setting aside at the same moment can lose one mark.
- A stalled chat that was set aside keeps its card in Needs you on the Issues board, and its place among the chats at work.
