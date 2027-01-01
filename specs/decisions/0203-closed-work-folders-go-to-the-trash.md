# ADR 0203: A closed work folder goes to the trash

Changes [ADR 0044](0044-idempotent-worktree-removal.md), [ADR 0068](0068-stale-worktree-leftovers.md) and [ADR 0109](0109-land-and-close-workers.md); follows [ADR 0200](0200-pull-request-clean-up.md). Issue #136.

## Context

The clean-up after a pull request trashes a work folder (a git worktree), but
closing one still deleted it: an agent's `land_worker` and `close_worker`, the
owner's discard button, and Merge & remove. With force, uncommitted work went
too, and an agent can pass force without a click. The owner wants no work folder
deleted at once.

## Decision

- **Every way to close a work folder moves it to the system's trash**, through
  the one function they already shared. Then git forgets the worktree.
- **If the trash fails, the folder stays**, git still knows it, and whoever asked
  is told why.
- **Changed or new files still need force.** Force now means "with its changes",
  not "lose them".
- **Commits only the folder's history reaches are saved first**, as in ADR 0200.
- **Submodule repositories** live in git's own directory for the folder, which the
  trash does not hold. An agent can't close such a folder, also not with force.
  The owner can, after the confirmation names it: a row must always be closable
  (ADR 0044).
- **Leftovers of a half-gone checkout** go to the trash too. An empty directory is
  simply removed.
- **The folder of a chat that failed to start is still deleted.** It was made a
  moment ago and git refuses if anything in it changed.

## Rejected alternatives

- **Trash only for agents:** two rules for one action, and the owner's own click
  can be a mistake too.
- **No confirmation any more, since it can be undone:** the restored folder is no
  longer a worktree, so its changes have to be copied out by hand.

## Limits

- A folder restored from the trash holds the files, not the link to git. The
  branch and its commits are in the project.
- On a drive whose top folder the owner can't write to there may be no trash, and
  a folder there can't be closed in Rook.
- Where the trash is on another file system than the folder, moving is copying and
  then deleting. If that stops halfway, for example at files a container made as
  root, the full copy is in the trash directory but may not be listed.
- Nothing empties the trash yet (#145), and a branch deleted with force is still
  lost at once (#146).
