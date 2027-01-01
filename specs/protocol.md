# Protocol

STATUS: partial — Phase 0 ships fs operations via Tauri commands. Streams (`fs.watch`) and the JSON-RPC framing for remote mode land in Phase 2.

## Source of truth

[`crates/moon-protocol/`](../crates/moon-protocol/) is the single source of truth. Every method, every type, every event lives there. The Svelte UI's TS types in `src/lib/protocol.ts` mirror it.

## Transport

- **In-process (Phase 0)**: Tauri commands. The Svelte UI calls `invoke('fs_read_dir', { path })` etc.
- **Cross-process (Phase 2+)**: JSON-RPC 2.0 framed over a Unix socket. Same method names (snake_case in Rust, camelCase exposed as Tauri command). Notifications used for streams.

## Categories

### `workspace.*`

- `workspace.openFolder({ path }) -> WorkspaceId` — register a folder as the active workspace.
- `workspace.list() -> Workspace[]` — for multi-repo (Phase 7).
- `workspace.activeId() -> WorkspaceId | null`

### `fs.*`

- `fs.readDir({ path }) -> DirEntry[]`
- `fs.readFile({ path }) -> { bytes, encoding, mtimeMs }`
- `fs.writeFile({ path, bytes }) -> { mtimeMs }`
- `fs.stat({ path }) -> Stat`
- `fs.revealInFolder({ path })` — host-side: opens the desktop file manager with the (absolute) path selected via `tauri-plugin-opener`. Not a `WorkspaceHost` method; the file manager always runs on the host. See [ADR 0051](decisions/0051-tab-rename-reveal-live-previews.md).
- `fs.watch({ path }) -> SubscriptionId` (event stream `fs.event`)
- `fs.unwatch({ subscriptionId })`

### `editor.*` (later phases)

- `editor.openFile({ path }) -> EditorId`
- `editor.save({ id })`
- `editor.close({ id })`

### Git checklist ([ADR 0157](decisions/0157-review-selected-changes.md))

- `fs_git_review_text({ folder, path }) -> { base, working }` returns a changed file as the last commit has it and as Git would store it now.
- `fs_git_staged_apart({ folder, picks }) -> string[]` lists the picked files whose staged version a commit would drop. `replaceStaged` below is the user's yes to that.
- `fs_git_head_commit() -> GitHeadCommit | null` reads the last commit's message together with its `GitHead` (full branch ref, empty when detached, and full commit ID).
- `fs_git_commit_selected({ folder, message, amend, picks, replaceStaged, newBranch }) -> GitCommitResult` commits only checked paths, on a new branch if `newBranch` names one. `amend` is null, or the `GitHead` to replace (never together with `newBranch`): the host compares it with `HEAD` while it holds `index.lock` and refuses, changing nothing, if branch or commit differ. The lock keeps out Git commands that write the index, not a ref moved by other means (`update-ref`, `reset --soft`) between that check and the commit. Its `warning` says what went wrong after the commit was made. Each `GitPick` has a relative path and either a null partial or the reviewed base, working and selected text. Null base or working text means the corresponding file is absent.
- `fs_git_selected_patch({ folder, picks }) -> string` returns up to 64 kB of the proposed diff. `coder_suggest_commit_message` accepts the same picks, or null for a full working-tree suggestion.
- `fs_git_undo_commit({ folder, branch, sha })` checks the named branch and short HEAD before undoing a local single-parent commit.

### Code graph ([ADR 0160](decisions/0160-automatic-graph.md))

- `graph_files(path)` gives the project's files and which uses which, whether indexing is available, and why if unavailable.
- `graph_inside(path, file)` gives the functions and types of one file.
- `graph_usage(path)` gives the project's `GraphUsage`: counts of lookups by outcome, estimated answer tokens, named files then opened, searches and file reads ([ADR 0173](decisions/0173-graph-usage-counts.md)). Searches and file reads made with shell commands are not counted.
- `graph_chat_usage(session_id)` gives one open chat's `GraphChatUsage`: the same counts, the estimated tokens of the files its answers named, and how much of those it read ([ADR 0174](decisions/0174-graph-savings-estimate.md)). All zero for a chat that isn't open.
- `graph_work(path)` gives the project's `WorkMap`: what each recent session changed and hasn't merged, what that affects, and where sessions meet ([ADR 0196](decisions/0196-a-map-of-the-sessions-work.md)).
- The event `graph:updated` tells that an update began or ended, and its error.

### `pr.*` (ADR 0113)

- `pr_current() -> PullRequestDetail | null` — the open GitHub PR for the active folder's branch: description, state, review decision, checks and the review threads. `null` when there is no PR, the remote isn't GitHub, or `gh` can't answer.

- A pull request tab reads in three calls, so the description is on screen before the slow part ([ADR 0115](decisions/0115-pr-tab-without-a-checkout.md)). The tab names the bound project folder it reads through (`folderPath`) rather than relying on the active one, since it stays open across folder switches ([ADR 0121](decisions/0121-pr-tabs-belong-to-the-workspace.md)):
  - `pr_detail({ folderPath, number }) -> PullRequestDetail` — pull request `number` of that folder's repository, with `threads` empty. Carries `mergeStatus` (GitHub's verdict on merging it now) and `mergeMethods` (what the repository allows, the viewer's default first).
  - `pr_threads({ url }) -> PrThread[]` — the review threads of the pull request at `url`.
  - `pr_diff({ folderPath, number, baseRef, headSha }) -> PrDiff` — fetches the head into `refs/moon/pr/<number>` and returns the merge base with the base branch and the files changed between the two, each with its added / removed line counts (`null` for a binary file) and `isTest`, the core's reading of the path ([ADR 0123](decisions/0123-test-files-step-back-in-review.md)). Both revisions can then be read with `fs_git_ref_content`. Errors when the fetch fails.
- `PullRequestDetail.conversation` — top-level comments and review summaries, oldest first. Comments GitHub hides are left out, as are reviews that carry nothing but inline threads.
- `pr_act({ url, action })` — changes the state of the pull request at `url` ([ADR 0120](decisions/0120-pr-state-controls.md)). `action` is `ready`, `draft`, `close`, `reopen`, or `merge` with a `method` and the `headSha` the user was shown; GitHub refuses the merge when the branch has moved since. Errors carry what `gh` said.
- `github_asset_urls({ repo, urls }) -> (string | null)[]` — for images attached to a pull request or issue of a private repository (`github.com/user-attachments/assets/<id>`), which GitHub serves only to a signed-in browser: a signed URL per address that loads without one, valid a few minutes. `null` for anything else. Obtained by having GitHub render the addresses as Markdown for the `gh` user.
- `issue_open({ folderPath, number }) -> IssueDetail` — issue `number` of that folder's repository: title, state, author, labels, assignees, body and comments ([ADR 0117](decisions/0117-issue-tab.md)).
- `fs_publish_pr_review`'s request takes an optional `prNumber`: the review goes to that PR instead of the current branch's. The command, like `fs_git_ref_content`, takes an optional `folderPath` naming the bound folder to act in instead of the active one.

Shapes: [`crates/moon-protocol/src/review.rs`](../crates/moon-protocol/src/review.rs).

### `issues.*` (ADR 0193, 0197, 0198)

A card is named by `repo#number`, where `repo` is the `id` of a repository: its server and name.

- `issues_list({ whole }) -> IssueList` — the board: repositories, issues in board order, and whether Todo starts by itself. Reads what changed since the last time, unless that was less than 4 seconds ago. `whole` reads everything, also from a repository that is left alone after a failure. A repository that can't be read carries `error`, and its issues stay as they were last. `column` comes from the issue's state and its `status/…` label, which `labels` leaves out.
- `issue_move({ request: { repo, number, column, spot, createLabels } }) -> IssueMove` — puts an issue in a column, on the server. `spot` is its place in Todo. `moved` carries the board afterwards. `needs_labels` names the status labels the repository lacks: nothing was changed, and the caller asks the owner before it calls again with `createLabels`.
- `issue_start({ request: { repo, number, createLabels } }) -> IssueMove` — starts a chat on an issue, or goes on with the one it has.
- `issues_starts({ isOn, limit }) -> IssueList` — whether Todo starts by itself, and how many at once (1 to 8). `starts.rests` says why nothing new starts.
- `issue_read({ repo, number }) -> IssueText` — one issue with its text and comments.
- `issue_create({ draft }) -> IssueMade` — `problem` says what went wrong after it was made, such as a label that was refused. It is not an error, because trying again would make a second one.
- `issue_sort({ request })` (labels and milestone) and `issue_comment({ repo, number, body })` answer nothing. Read the issue again to see it.
- `issue_edit({ request: { repo, number, was, now } }) -> IssueEdit` — saves title and description, unless they are no longer `was`. Then nothing is saved, and `changed` carries `theirs`.
- `issue_options({ repo }) -> IssueOptions` — the repository's labels and open milestones.

Canopy reaches the same board through `coder_board({ ask })` ([ADR 0199](decisions/0199-canopy-and-the-board.md)).

Shapes: [`crates/moon-protocol/src/issues.rs`](../crates/moon-protocol/src/issues.rs).

### `inbox.*` (ADR 0112)

- `inbox_fetch({ watchedAuthors }) -> InboxSnapshot` — one poll of GitHub through the host's `gh`, limited to the bound folders' GitHub repositories (echoed in `repos`; empty means nothing was asked). Never errors for GitHub's sake: `status` reports a missing or logged-out `gh`, and `failures` lists the sources whose rows are absent from this snapshot.
- `inbox_mark_read({ threadId })` — marks a notification thread read.
- `inbox_digests({ subjects: [{ repo, number }] }) -> InboxPrDigest[]` — per pull request: open and resolved review threads, the first changed paths, the start of the description ([ADR 0119](decisions/0119-inbox-signals-and-groups.md)), and the lines changed in test files (`testAdditions` / `testDeletions`, `null` for a pull request of more than 100 files). Apart from `inbox_fetch` so a poll stays cheap; one that can't be read is missing from the answer.
- `inbox_group({ request: { items, existing } }) -> InboxGrouping` — one model call sorting `items` into named groups, reusing `existing` ones by name. An item the model leaves out has no assignment. Errors when the coder isn't signed in or the answer can't be read.
- `inbox_open_pr({ folderPath, branch }) -> { workspace, folderPath }` — makes `branch` available for review without moving the project's checkout: returns the bound worktree already on it, the project itself when it is on it, or a new worktree under `<project>/.worktrees/`. `folderPath` must be a project folder, not a worktree.

Shapes: [`crates/moon-protocol/src/inbox.rs`](../crates/moon-protocol/src/inbox.rs).

### `git.*` (Phase 5), `lsp.*` (Phase 4), `coder.*` (Phase 6), `term.*` (Phase 3), `lint.*` (Phase 8)

Defined per-phase. Each follows the same pattern: requests with structured params, streaming events for long-lived subscriptions.

## Events

Pushed by the core to the UI. In Tauri this maps to events; in remote mode to JSON-RPC notifications.

- `fs.event` — `{ subscriptionId, kind: 'create'|'modify'|'remove'|'rename', path }`
- `lsp.diagnostics` (Phase 4)
- `term.output` (Phase 3)
- `coder.event` (Phase 6 — every loop event: `agent_start`, `turn_start`, `message_*`, `tool_execution_*`, `turn_end`, `agent_end`, `error`)
- `coder.sync_state` (Phase 6 — bucket-sync status pip)

## Error model

All requests return `Result<T, MoonError>`:

```ts
type MoonError =
	| { code: 'NotFound'; message: string }
	| { code: 'IoError'; message: string }
	| { code: 'PermissionDenied'; message: string }
	| { code: 'HostUnavailable'; message: string } // remote host disconnected
	| { code: 'Internal'; message: string };
```

UI components must handle `HostUnavailable` gracefully (Phase 2+).

## Versioning

Single integer `protocol_version` advertised by the core. The agent must match. Bump on breaking changes; describe in CHANGELOG.

### Local Rook

`coder_local_rook({ folder, request }) -> LocalRookReply` runs only for the
active local host folder. [The request and reply types](../crates/moon-protocol/src/local_rook.rs)
cover Ask, Search, Graph, Repair and Apply. Only a successful repair can issue
a review ticket. Apply accepts that ticket, never patch text or a command.
See [ADR 0168](decisions/0168-local-rook.md).
