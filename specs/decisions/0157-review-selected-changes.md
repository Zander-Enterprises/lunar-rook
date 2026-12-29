# ADR 0157 — Review selected changes

The editor needs to commit part of a file without sweeping unrelated changes into the commit. Other tools also use the project's Git index.

The Git checklist belongs to its folder. It starts with all changes included. Checkboxes select files, hunks or individual lines against HEAD. These are draft choices. They do not stage work in the shared index. Commit, message suggestion and the chat attachment use the same selected patch. A partial selection is valid only against the reviewed base and working text.

Build the selection in a private index and run normal commit hooks. Reconcile only the paths the commit changed, which includes what a hook added. What somebody else staged stays staged.

The private index starts from the last commit and takes a picked file as it is staged, or from disk if it changed since. So a staged deletion or mode goes in even if the disk doesn't show it. If a pick would change a file that isn't picked, as when a file takes the place of a folder, the commit is refused.

Hold `index.lock` from before the last commit is read until the shared index is up to date, as `git commit` itself does. Otherwise an agent could commit in between, and ours would silently put its files back. Repairing that afterwards was tried and rejected: moving a branch back can drop yet another commit. While a slow hook runs, other Git commands report that the index is locked. The next index is written to the lock and renamed, so it is never half done.

A commit to a new branch makes the branch and moves HEAD under the same lock. If the commit fails, HEAD goes back and the branch is removed, unless somebody has committed there.

A hook that fails halfway can leave files deleted (ADR 0015). So if there are hooks, all changed files are kept in Git before they run. After a failed commit the missing ones are put back. Files that only differ are left, because an agent may have edited them, and the message names the copy.

Files hidden from Git, with `skip-worktree` or `assume-unchanged`, are hidden in the private index too. Otherwise a hook that runs `git add -u` would commit them.

Once the commit is made, trouble with the shared index is a warning and not a failed commit. So are files that a hook added, and a branch that was switched meanwhile. After a commit, what was not selected stays out of the next one.

A selected file can have a staged version that is neither committed nor on disk. Committing it drops that version, so the user is asked first. The texts under review come from Git, not from disk, because Git may change line endings. Of a change with several lines, each added line goes where the removed one it replaces was. Undo of the last ordinary local commit moves its branch back one parent and keeps the files. It also takes the undone version out of the index, but nothing staged since. Reject a changed tip or a commit reachable from known remote tracking refs.

Rejected alternatives were staging everything on submit, which loses the selection, and staging on every click, which disturbs work staged outside Rook.
