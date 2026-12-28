# ADR 0136: Files and git left, editor in the middle, agent right

Supersedes the placement in [ADR 0114](0114-sessions-in-the-sidebar.md).

## Context

The agent sat between the sidebar and the editor, the file tree was
closed by default at the far right, and git shared one column with the
session list. Panel widths were fixed, so on a narrower window the
editor was cut off, and a drag that crossed a terminal or browser tab
could stick.

## Decision

- **Left:** projects, then a `Files` or a `Git` tab. `Git` is the commit
  form, the changed files and the recent commits. It stays open after a
  commit.
- **Middle:** the editor, with the terminal under it.
- **Right:** `Chat` or `Sessions`. Opening a session, or anything that
  asks for the composer, brings the chat forward.
- Widths are per-machine preferences. The side panels shrink before the
  editor does, and nothing is pushed off the window.
- One resize handle component. It captures the pointer, stops at the
  neighbour's minimum, resets on double-click and takes the arrow keys.
- Fields and selected rows are filled, not outlined; lines are left
  between the columns and around things that float.
