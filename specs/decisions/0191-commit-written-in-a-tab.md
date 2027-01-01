# ADR 0191: The commit is written in an editor tab

Changes the Git panel's layout; ADR 0157's selection rules are unchanged.

## Context

The commit form sat under the file list in a 260px panel, squeezing both.
Its description, amend and new-branch choices lived in the component and were
lost on a project switch.

## Decision

- The Git panel shows branch context, comparison, History, the file checklist
  and remote actions. "Commit N files" opens a `compose://commit` tab.
- The whole draft belongs to its project, like the file selection. A result
  or suggestion that arrives after a switch is not applied to another project.
- Cancel closes the tab and keeps the draft. A failed commit keeps it and
  shows why. Escape no longer clears the message.
- A commit never pushes. A merge commit is refused if the active folder
  changed while it was being checked.
- Aborting a merge asks first.

## Rejected

- A modal: it covers the diffs and the agent while the message is written.
- A larger sidebar form: the file list is what the panel is for.

## Amend names its target

Choosing Amend records the full branch ref and commit ID, and the host refuses to amend anything else. Only choosing Amend again takes a new target; the message is never replaced silently.

Rejected: comparing in the UI, which leaves a gap between the check and the commit. Still open: `index.lock` does not stop a ref moved without the index, and the older `git_commit(message, amend)` used by the remote protocol has no target.
