# ADR 0173: Count how agents use the code graph

## Context

The graph ([ADR 0160](0160-automatic-graph.md)) is meant to save agents reading
files. Nothing recorded whether they use it, so later changes to it had nothing
to be compared with.

## Decision

Rook counts, per project, and shows the totals in the Graph tab:

- each `code_graph` lookup as answered, empty (no match) or failed, and of the
  answered ones those where no match has a `used_by`, which can be wrong today;
- the size of answers in tokens, estimated as a quarter of their length;
- files named in an answer that the same chat then opened, once per chat;
- searches and file reads that worked, made with the file tools of Rook's own
  loop, its sub-agents, Claude Code and OpenCode. A sub-agent counts as its
  parent chat.

The totals are `usage.json` beside the project's index, in the app's data, and
hold numbers only. The names to match follow-ups with stay in memory, on the
open chat, which its sub-agents and calls in flight share. Deleting the chat
empties and closes that for good, and a rewind keeps it. Writes are locked, off
the chat's path, and a failure or a damaged file is only logged.

Paths are matched by their text, never by asking the filesystem, which is the
host's. So some follow-ups are missed rather than guessed.

## Limits

- A path with `..` is counted as a read, never as a follow-up, and a link to a
  file is another file than its target.
- A sub-agent resumed while its chat is not open counts no follow-ups.
- Searches and file reads made with shell commands (`cat`, `rg`) are NOT
  counted: telling them apart in a command line is guesswork.
- What a chat was told of is lost on a restart. A file named before it and
  opened after it is not a follow-up, and one named again can count again.
- A Claude Code chat in a worktree is answered from the project's index, and
  its follow-ups are matched against the worktree's files.
- Canopy, the Rook assistant and the phone ask the graph outside any chat
  (`code_graph_in`). Those lookups are not counted.
- OpenCode's lookups come through its per-turn server
  ([ADR 0169](0169-graph-first-for-every-agent.md)) and count for its chat.
- The counts don't show that the graph saved anything, and the app doesn't say so.

## Rejected alternatives

- **A log of every lookup.** It would keep names, paths and questions.
- **Guessing reads from shell commands.** Wrong counts are worse than missing ones.
