# ADR 0157 — Review selected changes

The editor needs to commit part of a file without sweeping unrelated changes into the commit. Other tools also use the project's Git index.

The Git checklist belongs to its folder. It starts with all changes included. Checkboxes select files, hunks or individual lines against HEAD. These are draft choices. They do not stage work in the shared index. Commit, message suggestion and the chat attachment use the same selected patch. A partial selection is valid only against the reviewed base and working text.

Build the selection in a private index and run normal commit hooks. Reconcile only committed paths with HEAD. A selected file can have a staged version that is neither committed nor on disk. Committing it drops that version, so the user is asked first. The texts under review come from Git, not from disk, because Git may change line endings. Of a change with several lines, each added line goes where the removed one it replaces was. Undo of the last ordinary local commit moves its branch back one parent and keeps the files. It also takes the undone version out of the index, but nothing staged since. Reject a changed tip or a commit reachable from known remote tracking refs.

Rejected alternatives were staging everything on submit, which loses the selection, and staging on every click, which disturbs work staged outside Rook.
