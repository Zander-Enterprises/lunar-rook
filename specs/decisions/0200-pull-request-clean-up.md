# ADR 0200: A finished pull request sends the chat's work folder to the trash

Builds on [ADR 0044](0044-idempotent-worktree-removal.md), [ADR 0063](0063-stale-worktree-reconciliation.md) and [ADR 0178](0178-goals.md).

## Context

Agents leave their work folders (git worktrees) behind: one repository had seven, about 5.7 GB. They were told to propose a clean-up, and forgot. The owner decided that opening the pull request means the work is finished.

## Decision

- **Rook does it, at the end of a turn that went through**, for every kind of agent. A pull request counts when a shell call opened one and did not fail; the rule is the Sessions page's ([ADR 0187](0187-sessions-page.md)). Its branch and commit are what the forge says; the `--head` or `"head"` the command names, or the folder's branch, is only a first guess.
- **Only a folder on that branch, directly under a project's `.worktrees/`, that Rook made for the chat (`made_worktree` on its header) or that the chat added is cleaned.** One it merely entered is the user's.
- **A folder the chat added with `git worktree add` counts**, as Claude Code and OpenCode do: the command went through and the worktree appeared there during that turn. The chat is not moved (Claude Code resumes only where it began) and is told with its next message how to add the folder again, and again after a restart while the folder is still gone.
- **The forge is asked for the pull request's state, branch and commit** before anything is cleaned, sent back or reviewed (see below). A folder whose HEAD is not that commit is kept and nothing is reviewed. A pull request of the default branch is left alone. One that is merged or closed is taken off the chat's record, as is one Rook merges, and one whose address is not the project's own repository.
- **Complete means** `git status` lists nothing (ignored files aside) and every commit is on a remote's branch of the same name. An upstream of `origin/main` is not a push. The remote-tracking ref is read; nothing is fetched. A commit found pushed once stays pushed, so a branch deleted after the merge asks for nothing.
- **Incomplete work goes back to the agent** up to three times; then the folder is kept and the user told.
- **Kept while something uses it:** an active goal, a running job or sub-agent, another busy chat there, or unsaved files in the editor, which the editor reports and which are checked again right before the move. It is looked at again until that ends. Text that becomes unsaved too late is kept by the editor in new tabs.
- **Forgetting the worktree must lose nothing.** Forgetting deletes the folder's git directory (only that one entry: a plain `git worktree prune` would also take other folders that are only away, such as on an unmounted drive): a folder with submodule repositories there stays, and commits only its HEAD history reaches are first saved under `refs/rook/kept/`. A failed check keeps the folder.
- **The folder goes to the system trash**, then git forgets the worktree. Nothing is deleted for good, and the branch stays. Any failure (git, trash, reading the other chats) keeps the folder.
- **The chat remembers the folder and branch.** Before its next turn, and before a file change is reapplied, Rook makes the folder again at the same path (Claude Code finds its conversation by folder) on the same branch. If it cannot, the turn does not run and the chat says why; it never falls back to the main checkout.
- **The folders made for the chat's workers and `task` sub-agents go too** (only ones Rook made), when every chat in one is the chat's own attached agent, is at rest, and the folder holds nothing the pull request's branch lacks on the remote. A disconnected worker's folder is the user's. Work that reached the pull request as a squash or cherry-pick is not recognised, so that folder is kept.
- **One lock** covers cleaning up, entering a work folder and the start of a turn, so no turn starts in a folder that is going away.

## Rejected alternatives

- Telling the agent to clean up: agents forget, and would use `rm`.
- `git worktree remove`: it deletes ignored files for good.
- Reading the remote with `git ls-remote` or a fetch: a second network call for what the forge's answer and the remote-tracking ref already say.
- Trusting the command for the branch: `gh pr create --fill`, a variable or a file on stdin name none, and the guess can be the main checkout's branch.

## Rook calls the forge on its own (awaiting the owner's yes)

Not approved yet. Without a yes this call has to go, and with it the automatic
clean-up and review.

- **When:** after a turn that went through, in a chat whose record has a pull
  request, once nothing of the chat's is still at work. Never at start-up, and
  not for a reviewer's own turns. (The merge on the owner's click is ADR 0201.)
- **How often:** once per such turn when it answers; the answer is kept for 5
  minutes, so a folder something still holds has it asked again after that. Once
  more right before a review starts. Unanswered, again after 1,
  5 and 15 minutes, then hourly, and given up after a day with one line in the
  chat. The end of a later turn starts over. Each call has 60 seconds.
- **What:** reads only. Forgejo: the pull request. GitHub: the pull request and
  the repository's default branch. Only for the project's own `origin`.
- **With what sign-in:** Forgejo through `forgejo-api`, which holds the owner's
  token; GitHub through the owner's `gh`. Rook reads neither.

## Limits

- A push to a URL without a named remote leaves no tracking ref, so the folder is kept.
- Trashed folders use disk space until the trash is emptied.

## Addendum: every task runs to a pull request (issue #118)

Rook itself tells each chat of the owner's in a project to plan, wait for the
yes, work in a work folder, finish, and only then open the pull request; that
yes covers the commits, the branch push and the pull request, not a merge or a
push to main. Workers, sub-agents and chats without a project are not told.
It is a section of its own because base instructions are left out for projects
that carry the Agent Bible (ADR 0162) and an owner's edited copy gets no updates.
Claude Code and OpenCode have no `enter_worktree`; the folder they add with git
is found from the command, as above.

### Start on an issue is the yes to its plan

[ADR 0198](0198-chats-on-issues.md) keeps an issue's chat at work until its pull
request is open, while this flow had it wait for a yes. The owner decided on
2027-01-01 that pressing Start counts as that yes.

- **Start, and dropping a card on Working, which is the same**, save the yes with
  the issue's chat. Its instructions then say to go on, also where a project's
  `AGENTS.md` asks for a yes to the plan. It still stops for a product question
  the issue does not answer.
- **Only the plan is covered.** The merge needs its own yes, and a later task that
  is not the issue needs a plan and a yes as in any chat.
- **A chat that Todo started by itself has no yes**, since nobody pressed
  anything. It reports its goal as `blocked` with its plan, which puts the card in
  Needs you. Start or an answer sends it on. Whether switching Todo on should
  count too is the owner's to decide.
- **The yes stays**, also when Rook later goes on with the chat by itself.

Rejected: telling the chat in its task only. Its standing instructions would
still say to wait, and the two would contradict each other.
