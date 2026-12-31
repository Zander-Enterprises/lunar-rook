# ADR 0181: A turn's media shows in the chat

Date: 2026-12-31
Status: accepted

## Context

A model that makes a picture, video or sound usually does it with a command,
and the chat had no record of which files a command made.

## Decision

The panel decides from the transcript plus each file's modification time, with
no new event or stored record. The contract is in
[frontend.md](../frontend.md#media-a-turn-made); the logic is
`src/lib/turnMedia.ts`. A file the turn only names counts when it changed
between that turn's user message and the next one, so reading or mentioning a
file never shows it. Files are reached through `fs_absolute_path` / `fs_stat`,
so only the workspace's own files show.

## Rejected

- **The backend scans after each turn and keeps copies**: survives deletion
  and later overwrites, but adds an event, a session record and disk use.
- **Every named path**: shows files that were only read.
- **Only `write_file` and markdown**: misses nearly all generated media, which
  is binary and comes from commands.

## Not covered

- A file a command writes but nothing names, or one moved with its old time
  (`mv`, `cp -p`).
- A named file deleted or rewritten later leaves its turn without a notice.
- Sandbox- or container-only files (outside the workspace).
