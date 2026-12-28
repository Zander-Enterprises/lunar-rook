# ADR 0157 — Review selected changes

The editor needs to commit part of a file without sweeping unrelated changes into the commit. Other tools also use the project's Git index.

The Git checklist belongs to its folder. It starts with all changes included. Checkboxes select files, hunks or individual lines against HEAD. These are draft choices. They do not stage work in the shared index. Commit, message suggestion and the chat attachment use the same selected patch. A partial selection is valid only against the reviewed base and working text.

Build the selection in a private index and run normal commit hooks. Reconcile only the paths the commit changed, which includes what a hook added. What somebody else staged stays staged.

The private index starts from the last commit and takes a picked file as it is staged, or from disk if it changed since. So a staged deletion or mode goes in even if the disk doesn't show it. If a pick would change a file that isn't picked, as when a file takes the place of a folder, the commit is refused.

An agent can commit between filling the private index and the commit made from it. Ours would then silently put its files back. So the parent of the new commit is checked, and if it isn't the one we started from, the branch moves back and the user is told. Holding `index.lock` all the while would prevent it, but every other Git command would fail while slow hooks run, and a crash would leave the lock behind.

Once the commit is made, a shared index that is busy is a warning and not a failed commit. After a commit, what was not selected stays out of the next one.

A selected file can have a staged version that is neither committed nor on disk. Committing it drops that version, so the user is asked first. The texts under review come from Git, not from disk, because Git may change line endings. Of a change with several lines, each added line goes where the removed one it replaces was. Undo of the last ordinary local commit moves its branch back one parent and keeps the files. It also takes the undone version out of the index, but nothing staged since. Reject a changed tip or a commit reachable from known remote tracking refs.

Rejected alternatives were staging everything on submit, which loses the selection, and staging on every click, which disturbs work staged outside Rook.
