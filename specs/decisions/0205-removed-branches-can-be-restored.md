# ADR 0205: A removed branch can be restored for 7 days

Builds on [ADR 0204](0204-trashed-folders-expire.md); changes [ADR 0109](0109-land-and-close-workers.md). Issue #146.

## Context

Finished branches stayed in the branch list for good: git has no trash, so
deleting one feels risky. Where Rook did delete a branch, its commits could be
lost at once, as with `close_worker` with `delete_branch` and `force`.

## Decision

- **Removing a branch renames it out of sight:** to
  `refs/rook/removed/<unix seconds>/<name>`, on the same commit. Git no longer
  lists it as a branch, and its commits stay.
- **Every way Rook removes a branch does this:** `land_worker`, `close_worker` and
  Merge & remove. What git refuses is still refused: a branch that is checked
  out, and an unmerged one without force.
- **The hidden reference is written first.** If that fails, the branch stays.
- **The branch menu lists them** under "Recently removed", with the days left and
  Restore. Restoring never overwrites: if a branch of that name exists again, the
  owner is told.
- **The daily look drops them after 7 days**, by the rule of ADR 0204.

## Rejected alternatives

- **Git's own history of the branch:** git deletes it together with the branch.
- **A tag per branch:** tags are listed, and can be pushed by accident.

## Limits

- A restored branch no longer tracks its remote one.
- A branch deleted in a terminal, by an agent or the owner, is not kept.
- Branches on the remote are not touched.
