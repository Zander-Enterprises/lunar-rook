# ADR 0196: One map of all sessions' work, for Canopy and the Graph tab

Extends [ADR 0170](0170-canopy-oversees-sessions.md) with a ninth tool, and builds on [ADR 0158](0158-code-graph.md) and [ADR 0187](0187-sessions-page.md).

## Context

To say what is going on, or whether two sessions are in each other's way, Canopy read one digest per session and looked up each file. The Graph tab showed the code of a project, and nothing of its sessions. The owner asked for Canopy to follow the sessions' work through the graph (2026-12-31).

## Decision

- **The workspace process makes one map per project**, without a model. For each session it gives the files it changed, the files that use those (`affects`), the sessions that changed the same files (`same_files_as`), and those whose changes its own files use (`uses_changes_of`).
- **Git says what counts as changed**: what differs both from where the branch began and from the default branch as last fetched. So shell edits count, and work that was merged, also by a squash, does not. In a worktree with one chat, that is all of its work. Where chats share a checkout, as they and the user do in the project's own, only the files that the chat's own file names count. Where Git can't tell within three seconds, the chat's file alone decides.
- **The same chats as the Sessions page**: changed in the last 7 days or open, not archived. At most ten for each project, latest change first. A session whose worktree is gone is left out, since it was landed or given up.
- **A worktree is answered from its own index**, or from the project's while it has none. The map never starts an index: Canopy would wait for it. Without any, shared files are still found.
- **Canopy gets it as the tool `work_map`**, for one workspace or all open ones. Long lists are cut, and the oldest sessions left out and counted when it gets long. A project or workspace that fails is named, and the others are still shown. It is told to ask it first about what sessions work on, and before it starts one on code that another may be changing.
- **The Graph tab rings the changed files**, in red where two sessions changed the same one. Choosing a session shows only its files and what they affect. The map is read again after a turn ends and after the index is updated, not on a timer.

## Limits

- **Shell edits are missed where chats share a checkout**: nothing says which chat made them.
- **A merged file counts again** once someone else changes it on the default branch, until the branch is updated, or once anyone changes it again in a checkout that chats share. So does everything in a repository without a remote default branch.
- **Links are between files.** Two sessions that change unrelated parts of one file meet in it.

## Rejected alternatives

- **Index the chats themselves with Graphify.** It reads code. Chats would need a model for each, and their text would leave the workspace process.
- **Only the files named in the chat.** It missed shell edits, and kept merged work for a week: on one real branch 67 files had changed and 14 were not merged yet.
- **Let Canopy join digests and lookups itself.** That is many calls, paid for each time.
