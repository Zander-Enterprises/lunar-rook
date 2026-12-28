# ADR 0141: Lunar Rook is licensed AGPL-3.0-or-later

## Context

Lunar Rook is a fork of moon-ide, which is MIT-licensed, and is about to be made public. The owner decided on 2026-12-28 that one license has to cover it and Trilium, which is AGPL-3.0-or-later.

## Decision

- The project is AGPL-3.0-or-later: `LICENSE` holds the text, and the Cargo and npm manifests name it.
- moon-ide's MIT notice is kept in `NOTICE`. MIT requires it, and it ships with any copy of the code.

## Rejected

- Staying MIT: would not cover Trilium, whose code cannot be relicensed.
- MPL-2.0, used by the owner's other projects: same problem.

## Consequences

- Changes made here cannot go back to moon-ide under MIT unless their authors also offer them under it.
- Anyone who lets people use a changed version over a network has to offer them its source.
