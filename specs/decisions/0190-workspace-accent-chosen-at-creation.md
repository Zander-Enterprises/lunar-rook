# ADR 0190: The workspace accent is chosen at creation

Supersedes the colour derivation of ADR 0047 as amended by ADR 0134.

## Context

The approved visual design gives each workspace an accent the owner picks
when creating it. Deriving only the hue turned greys neutral and changed the
lightness of a picked pastel.

## Decision

- `workspace_create` takes an optional colour and stores it only with a new
  entry. A name that already exists switches to that workspace unchanged.
- The stored value is exactly what was picked. The painted accent is that
  colour, moved toward white (dark) or black (light) only until it reaches
  4.5:1 on the strongest surface. Greys stay grey.
- The accent drives identity, current markers and primary actions. Focus
  stays blue; status, git, diff, syntax and link colours never follow it.
- No colour means the stylesheet defaults.

## Rejected

- Creating, then calling `workspace_set_color`: the new window can open
  between the two writes, and it would repaint an existing workspace.
- A separate theme preference: a second source for the same identity.
