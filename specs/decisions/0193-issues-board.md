# ADR 0193: A board of the workspace's issues, read from Forgejo

Plan: [phase 19](../roadmaps/phase-19-issues.md). Extends [ADR 0073](0073-forgejo-support.md).

## Context

The owner wants one board that the project's work runs from. Their repositories have a self-hosted Forgejo as `origin`. Rook could not reach it: it knew only logins that the `fj` program saves, and assumed that a server is not in a sub-folder, while this one is at `https://<host>/git`.

## Decision

- **An Issues screen** shows the issues of the workspace's project folders on a board. Each folder's `origin` counts, each repository once. Worktrees and second remotes are left out: a second remote is often an old copy with the same issues.
- **Forgejo is where issues are stored.** Rook keeps no copy on disk.
- **The column is on the issue.** Forgejo's API does not offer its boards. An open issue without a status label is in Backlog; `status/todo`, `status/working` and `status/needs-you` are the next three columns; closed in the last 30 days is Done. With several of these labels, the one furthest along wins. Labels with a `/` can be scoped, and Forgejo then allows one for each scope.
- **The login in `~/.config/forgejo/`** (`url` and `token`, where the owner's `forgejo-api` command keeps them) is read for the server it names, before one of `fj`. The address must be plain `https`. A token that other users of the PC can read is refused, as the command does, and so is an address they can change.
- **The saved address decides where the login goes.** A repository's remote only names the repository, so its port, scheme or user name can't send a login elsewhere. Its path must be plain names: `..` would lead out of Forgejo to another app on the same server. The same goes for a login of `fj`, which is used only for the exact address it was made for, port and folder included. A redirect is followed only within the same Forgejo.
- **No issue is missing silently.** Every page is read, and read again until nothing new turns up, since an issue that closes meanwhile moves others past the next page. A page that fails makes that repository show its error, rather than some of its issues. So does one that takes over 30 seconds, or whose `origin` can't be read. Repositories are read at the same time and fail separately.

## Rejected alternatives

- **An open-source tracker beside Rook**, as Notes runs Trilium. Kaneo was the closest: a second server with its own database, a second copy of every issue, and one repository for each project.
- **Asking the owner to install `fj` and sign in again.** The login is already on the PC, and `fj` would not have helped with the sub-folder.
- **Treating every open issue as Todo.** Repositories have hundreds, and Todo is what Rook will start work from.
- **Columns kept by Rook.** The website, other PCs and agents would not see them.

## Limits

- The board is read-only until issue #111, and is read again only when opened or with its button.
- Checking out a pull request of a Forgejo repository still needs `fj`.
- GitHub repositories are named on the board, without issues, until issue #114.
