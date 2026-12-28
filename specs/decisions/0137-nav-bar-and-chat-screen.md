# ADR 0137: A nav bar for screens, and a Chat screen

Builds on [ADR 0136](0136-editor-in-the-middle.md).

## Context

A conversation with the agent sometimes needs the whole window, and more
such screens are expected. There was no place to switch between them.

## Decision

- A thin bar at the top of the sidebar holds one icon button per
  **screen**: `Editor` and `Chat`. The inbox button follows them, so it is
  there on every screen. All are one size and packed to the left, so none
  moves when a screen gives the bar another width.
- Left of them, an icon opens a menu of the workspaces, with
  `New workspace…` and the full switcher. Before, only shortcuts and the
  empty editor led there.
- On `Chat` the open chat takes the middle, and the sidebar lists the
  sessions instead of the files. The editor, terminals and file tree are
  hidden but stay mounted.
- Opening a file, diff or page goes to the `Editor` screen, as do
  `Ctrl+J` (terminal) and `Ctrl+0` (files).
- The last screen is a per-machine preference.

## Rejected alternatives

- **A vertical strip beside the sidebar**, as VS Code has. It costs width
  on every screen for two buttons.
