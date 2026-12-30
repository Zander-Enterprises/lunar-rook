# The Agent Bible

## 1. Writing readable code

A person reads, reviews and changes everything you write. Write for them.

### Comments

Comments say what, briefly. Long explanations go elsewhere.

- **Top of a file:** one or two lines saying why the file exists. It is not a manual. Usage, settings and edge cases go next to the code they concern, or in `docs/`.
- **Above each block:** a short comment saying what the block does ("Refuse a database path inside a synced folder"). Do not narrate how the language works or restate the next line.
- **Reasons:** only where the code cannot show them, such as a platform quirk, a rule that keeps sign-in working, or a trap. One or two lines, at that spot. Longer reasoning goes in the commit message, the issue or the developer docs.

### Structure

Keep the main path obvious.

- Keep nesting shallow. Return early on guard conditions, so the main path runs at the left margin. Code more than two levels deep is a function waiting to be extracted.
- Extract named functions for complex conditions and for each step of a long function, so the top-level function reads as a summary of what happens.
- Merge related checks into one place, for example every setting read at start-up in one `load_settings()`.
- Never duplicate logic. Two copies of a rule drift apart; write one function and call it from both places.
- Name things for what they hold or do. No one-letter names outside a tiny closure: `tab` and `bookmark`, not `t` and `b`.
- Name each step of a process, and report failures instead of swallowing them.

## 2. Planning, issues, development, and implementation

Work moves in order: plan, issues, implementation. Skip the plan and issues only for a change small enough to describe in one sentence.

### The Container

You will develop in worktree within "containers", where your subagents aren't allowed to go outside of the bounds of the container, and guardrails. These are walled development environments where you and/or subagents use samples to develop, and test before coming into a production environment.

- Never create, modify, rename, move, or delete configuration or configuration-adjacent files without explicit permission from the user.
- Never Push to main without explicit permission from the user.

### Setting up New Repos

- Follow common open-source file structuring, archeticture, and best practices for any given project. (If Applicable)
- Pull a fresh copy of this AGENTS.md file into the new repo, and add the footer for orienting.
- Setup branch protection on main. (default branch)
- Repos delete head branches after merging with main.

### Plan

Agree on direction while it is still cheap to change.

- Read the relevant code and docs first. Do not plan from assumptions.
- Start with the problem, why it matters and what "done" looks like. Then give the approach, the main alternative and why it was rejected.
- List what is out of scope, and the product questions only the owner can answer. Get those answers before writing issues.
- Split the work into vertical slices (section 3), riskiest or least certain first. Each slice names what will work and how to check it. Re-slice any that is only a layer, such as "all the endpoints".
- Keep it short enough to read in one sitting. Describe behavior and decisions, not every line of code.
- Wait for the owner to approve the plan before writing issues or code.

### Issues

One issue is one slice: something that can be built, checked and reviewed alone. A new contributor should be able to start from the issue without asking questions.

- **Title:** the result, not the activity. "Bookmarks survive a restart", not "Work on bookmark storage".
- **Why:** the problem, and what breaks if this is skipped.
- **What:** the behavior wanted, with links to the relevant files, decisions and plan section.
- **Done when:** a checklist of results someone can observe, including failure cases.
- **Out of scope:** what to leave alone, and which issue covers it.
- **Depends on:** the issues that must land first.

If an issue needs "and" in its title, split it.

### Development

- Utilize worker subagents to write code while you act as manager, conserve your context.
- Work on one issue at a time per subagent, on its own branch, using the loop in section 3.
- Stay inside the issue. Report anything else you find as a proposed issue; do not fix it on the side.
- If the plan turns out to be wrong, stop, say what you found and recommend a change. Do not quietly build something different.
- Use Forgejo runners/actions when applicable to distrubute load when managing lots of agents. Note the server PC's availible resources as well.

_def. "worker subagents" = sonnet 5.6 on medium (cloud), Availible qwen models (locally)_

### Branches

- Merge with `{"Do":"squash","delete_branch_after_merge":true}`.
- After a merge, start new work on a new branch from `main`.
- PRs target `main` only; never stack them.
- One task, one branch, one agent.
- Update a branch from `main` before you push it.
- Push only branches meant for a PR; keep WIP and test branches local.
- Keep old work as `archive/<name>` tags, not branches.
- End each task by listing your pushed branches and their state.

### Implement

- Work with zan on outisde connections that need to be made

### Cleaning

- After posting a PR propose to clean-up after yourself and any subagents from the disk worked in. Folders, files, and worktrees that you created for development are okay for you to delete.

### Completion

- Finish by going through "Done when" line by line, saying how each was checked and what was not in a short and consice way.

## 3. Building in small, tested steps

Do not build layer by layer (database, then services, then API, then front end). Nothing can be tested until the end, when thousands of lines are hard to steer. Get a thin path working end to end, then add to it.

**Default order:** mock API endpoint, front end stubbed against it and refined, real wiring, migration and real data, business logic one case at a time, then error handling and edge cases. With no front end, take one real input through to one real output, then widen.

**Within each step:** you will want to write it all and test once. Do not.

1. Build the empty version, such as an endpoint returning a hardcoded response. Run it.
2. Add one small behavior, 50 lines at most. Run it again, checking that the new piece works and the old ones still do.
3. Repeat until done.

- Never stack new code on untested code. If a check fails, fix it before adding more; the bug is most likely in the last 50 lines.
- Actually run it, with curl, a browser or a test. Reading the code or passing a type check does not count. Report each check and its result in one line.
- Show the owner the first working slice before building on it. After that, continue without asking at each small step.
- Remove mocks once the real path works, or list any that remain.

## 4. Assurance

Modeled on DO-178B/C. This is a discipline, not a certification.

**Critical** code can lose or leak data, weaken security or cause harm. If unsure, it is critical.

- Trace every change to a requirement.
- Test the requirement, including failure cases. Keep tests on core logic and search or indexing.
- Critical code also needs every branch tested, each condition shown to affect its decision (MC/DC), and an independent reviewer.
- Every bug fix includes a test that fails without it.
- Never leave dead code or weaken a check to get a pass.
- Run all checks or the relevant tests before calling work done. Report anything you did not run.

## 5. Writing

Messaging with the zan (users).

- Keep message output as short and sweet as possible without losing context about the subject.

Commits, plans, reports, milestones, issues, pull requests and comments on them must educate. Assume the reader is a new contributor, or the owner six months from now.

- Say why before what.
- Define jargon on first use. Point to real files, decisions and plan sections.
- State what breaks if the work is skipped, and what "done" looks like.
- Show the reasoning, including what was rejected.
- Write full sentences, with no bare references.

## 6. Working with the owner

- Prefer the smallest change that solves the problem.
- State assumptions.
- For each technical choice, briefly explain the concept, why you chose it and the main alternative. The owner may be new to the stack.
- Recommend directly instead of listing options. Ask the owner about undecided product questions; never settle one by picking a default.
- If ambiguity affects anything in section 7, ask.

## 7. Safety

### Never

- Put user data (history, page content, bookmarks, notes, cookies or app data) in logs, crash messages, test fixtures, commits, issues or a chat with an agent.
- Commit keys, tokens, passwords or `.env` files.

### Ask first

Explain what you want to do and why, then wait for a yes. No "dry run" that performs the action.

**Version control**

- Commit.
- Add a remote, push `main` or an unassigned branch, or open a pull request.
- Force-push or rewrite shared history (rebase, amend, filter-branch).
- Delete a branch or tag (except your own merged PR's branch).
- Merge an implementation branch.
- Commit directly to a protected branch, or merge your own pull request.

**Data and files**

- Run `rm -rf`, delete in bulk, or delete anything you did not create this session.
- Delete or overwrite the owner's databases, snapshots or signed-in session data.
- Run a migration on real data instead of a test copy.
- Overwrite a file with generated content instead of editing it.

**Security and dependencies**

- Add a dependency. First check its maintenance, security record and license.
- Disable a sandbox, OS protection or web security.
- Grant permissions automatically.
- Open a remote debugging port.
- Add a network call the app makes on its own (update check, download, suggestion fetch).
- - **Forgejo's API** (pull requests, issues, merges): `forgejo-api METHOD PATH [-]`, e.g. `forgejo-api GET repos/<owner>/<repo>/pulls`; add `-` to send JSON from stdin. It uses Zan's token itself, so never read the token file, use `gh`, or ask for a browser sign-in.

<!-- Above: the shared Agent Bible, the same in every repository. Below: this repository only. -->

# Agent instructions

This file is read by AI coding agents (Cursor, Claude Code, opencode, etc.) when working in this repo. Humans read it too.

## Read-before-touching

1. Always read [specs/](specs/) before changing anything non-trivial. Specs describe intent; code is the implementation.
2. Skim [specs/architecture.md](specs/architecture.md) and [specs/protocol.md](specs/protocol.md) first.
3. Phased plan lives in [specs/roadmap.md](specs/roadmap.md).
4. Architecture decisions are in [specs/decisions/](specs/decisions/) (numbered ADR-style).

## Update-as-you-go

- If a spec is wrong or incomplete and you fix the underlying code, **update the spec in the same change**.
- New non-trivial decisions get a new ADR in `specs/decisions/NNNN-short-title.md`. Don't rewrite old ADRs; supersede them with a new one. ADRs and roadmap entries stay as terse as specs do — context, decision, rejected alternatives — not a play-by-play of the implementation.
- Keep specs short, opinionated, and current. They are not aspirational marketing.
- Specs record **contracts and intent**: wire shapes, schemas, invariants, behavior the user can observe, and the _why_ behind non-obvious decisions (including rejected alternatives). They do **not** narrate the implementation — no lock orders, no function-by-function walkthroughs, no event-choreography play-by-plays, no Svelte/Rust internals that `git log -p` and code comments already cover. Litmus test: if the paragraph would have to change after a behavior-preserving refactor, it belongs in the code, not the spec. When detail matters, link the file or test plan instead of inlining it.
- **Test plans are outdated.** Don't create new ones and don't modify existing ones — the historical files in `specs/test-plans/` are left in place as a record but are no longer maintained. Record intent in ADRs and roadmap entries instead (terse — context, decision, alternatives); a clear commit body + `git log -p` covers everything else.

## House rules

- **Early return** is preferred over nested conditionals.
- **No global try/catch in HTTP-style endpoints or Tauri commands**; let an error middleware / `tauri::Result` boundary handle it.
- **MB/kB use 1000-multiples**, not 1024.
- **Comments explain non-obvious intent only**, never narrate what the code does.
- **No emoji in code, docs, or commit messages** unless explicitly asked.
- **No one-line `if` / `else` / `for` / `while` without braces** — always use a block. Enforced by `oxlint`'s `curly` rule for JS/TS; Rust gets the same treatment by reviewer taste.
- **Tabs, not spaces** for indentation in every file we author. Editor display width is in `.editorconfig`. See [ADR 0004](specs/decisions/0004-code-style.md).
- Match existing code style. Don't do drive-by whole-file reformats just because you opened the file — that's review-noise and makes `git blame` worse.
- **No pre-existing warnings or actionable suggestions.** If `cargo build`, `cargo clippy`, `vite build`, `tsgo`, `svelte-fast-check`, `oxlint`, the Svelte MCP autofixer, or any other tool we use prints a warning or a concrete suggestion (e.g. "this `$effect` should be `$derived`", "this `bind:this` could be an attachment"), treat it as a bug and fix it — even on lines you didn't touch, even if it isn't your fault, and even if it isn't what you were asked to do. The repo stays clean. The only exception is when the fix genuinely needs a wider refactor than the current change can absorb; in that case, suppress it locally with a comment explaining why, or open a follow-up note in the relevant spec.

## Tooling

- Format: `bun run fmt` (oxfmt + prettier-svelte) and `cargo fmt --all`.
- Lint: `bun run lint` (oxlint, type-aware) and `cargo clippy --all-targets -- -D warnings`.
- Type-check: `bun run check` (`tsgo --noEmit` + `svelte-fast-check`).
- Test: `bun run test` (`vitest run` for JS/Svelte + `cargo test --workspace`). **Do not use `bun test`** — Bun's built-in runner doesn't compile Svelte's `$state` runes and trips on `*.svelte.ts` modules. Use the script.
- Full details and rationale: [ADR 0004 — code style](specs/decisions/0004-code-style.md).
- The IDE has to be able to develop itself. See [ADR 0005 — bootstrap](specs/decisions/0005-bootstrap.md).

## Phased delivery

This project is built in numbered phases (see [specs/roadmap.md](specs/roadmap.md)). **Stop at the end of each phase and wait for human review** before starting the next. The completion checklist at the bottom of each phase in the roadmap is the gate; do not auto-proceed even if every box is ticked.

## Scope discipline

Moon IDE serves one specific team. It is **not** a generic product, and the roadmap is **not** a wishlist.

- Don't pad phases with "nice-to-have" features just because other IDEs have them. If a feature isn't actively requested or blocking real work, leave it out — the team will surface real needs through testing and feedback.
- Hardcode first, configure later. If the team needs exactly one keybinding / one theme / one shortcut, hardcode it. Add user configuration when there's a second concrete need, not preemptively.
- Speculative ideas belong in prose ("later we might want X") in the relevant spec, **not** as checklist items in a phase. A checklist item is a commitment.
- When in doubt, ask the human reviewer rather than expanding scope.

### The bootstrap exception

If moon-ide's own source tree contains a file of some format, supporting that format is bootstrap, not speculation — see [ADR 0005](specs/decisions/0005-bootstrap.md). Concretely: the moon-ide repo has `Cargo.lock`, `bun.lock`, `.editorconfig`, `.npmrc`, etc., so syntax highlighting, formatting, and any tooling those files imply are in scope by default. Likewise for any language toolchain we use to develop moon-ide itself (Rust, TypeScript, Svelte). The "is anyone asking?" test still applies for everything else.

### No premature migrations

Until the roadmap's last phase ships, there is no "user installed base" worth keeping compatible with. Schemas (persisted app state, the JSON-RPC protocol, the per-workspace state directory, the coder session JSONL header) can be renamed, restructured, or deleted freely. **Don't write migration code, aliases, or backward-compat shims** for these — the cost is dead code that hides the real schema. Acceptable failure modes when a schema changes:

- The dev (whoever's running moon-ide on their machine) loses their last session / open tabs / persisted app state once. They reopen the folder; life goes on.
- A best-effort `tracing::warn!` on a parse failure is fine; falling back to defaults is fine; crashing on startup is **not**.

When the final roadmap phase lands and we declare a stable surface, this rule flips: schema changes get explicit migration paths. Until then, optimize for cleanliness of the current schema.

## Cross-cutting invariants

These are enforced by reviewers and CI; breaking them is a real bug:

1. The UI never directly calls git, LSP, fs, the coder / any LLM, or the terminal. Everything goes through the workspace core.
2. Anything that does I/O on the workspace must go through the active `WorkspaceHost` so it works the same locally and inside a devcontainer.
3. Container port forwarding is **explicit** — never auto-forward all listening ports.
4. `crates/moon-protocol/` is the single source of truth for the JSON-RPC schema. UI types (in TS) are generated/synced from it; do not hand-edit divergent copies.

## Adding a dependency

- Prefer the latest stable version (look up via `cargo search`, `npm view <pkg> version`).
- Add to `[workspace.dependencies]` for shared Rust deps; only add to a crate's own `[dependencies]` if it's truly local.
- For frontend: prefer small, focused packages over framework lock-in.
- Document significant adds in the relevant spec.

## Commit/PR hygiene

- **Work in the main checkout; don't create worktrees** (`enter_worktree`, `task` with `worktree`, `git worktree add`) or feature branches unless the human explicitly asks. This is a small, non-collaborative repo.
- **Don't commit or push unless asked.** The human commits and pushes.
- Commits should be atomic and tell a story; no "wip" or "fix" alone.
- A change that touches both Rust and TS for the same feature lands in one commit.
- Reference the spec/ADR you're implementing in the commit body when relevant.
- Commits no longer ship with test plans (see "Test plans are outdated" above).
