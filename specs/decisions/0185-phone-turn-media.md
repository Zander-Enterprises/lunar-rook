# ADR 0185: The phone fetches a turn's media over the bridge

Date: 2026-12-31
Status: accepted

## Context

[ADR 0181](0181-turn-media.md) decides which media a turn shows. The phone holds
the same transcript but cannot reach the IDE's files.

## Decision

- The phone applies the same rule (`companion/src/lib/turnMedia.ts`), so no
  event or stored record is added.
- `workspace_media_stat` and `workspace_media_read` answer for one bound folder,
  which the call must name. `..` and links are resolved first, and only regular
  files with a media name are served.
- A file travels inside the end-to-end encrypted calls, 256 kB at a time, one
  file after another. Over 16 MB it is not sent and the phone says so.
- Files are fetched as they come near the screen and kept while their chat is
  open.

## Rejected

- **A file URL on the relay:** the relay would see the files, or need its own
  keys and access checks.
- **The whole file in one reply:** large replies miss the relay's forward
  timeout.
- **Data in transcript events:** every reopened chat would download all of it.

## Not covered

- Files outside the folder, which the desktop can draw when a reply embeds an
  absolute image path.
- The relay's local (same-machine socket) carrier caps a reply at about 8 kB,
  so only tiny files pass it.
