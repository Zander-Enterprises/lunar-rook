# ADR 0143: A file write goes ahead inside the project and asks first outside it

Builds on [ADR 0141](0141-ask-first-gate-from-rook.md) (the gate crate) and [ADR 0142](0142-commands-ask-on-the-host.md) (commands ask on the host).

## Context

`write_file` and `edit_file` wrote anywhere. [ADR 0025](0025-coder-arbitrary-path-fs.md) lifted the workspace-root check on purpose, so an absolute path outside every bound folder was written on the host whenever no container was running. An agent could change `~/.bashrc`, a key in `~/.ssh`, or any file of the owner's, without a question.

The owner decided on 2026-12-28: a write inside the project folder goes ahead, a write anywhere else asks first, and sign-in files, keys and login files are refused outright, as Rook's rules already do.

## Decision

**The rule is in `moon-gate`** (`write.rs`), on top of the path rules that came from Rook:

- `Policy::judge_write_in_project(folder, below)` gives the pass at once, unless a rule refuses the path.
- `Policy::judge_write_outside(path)` refuses the path, or returns an `OutsideWrite` that waits. `OutsideWrite::yes` judges the path again before it gives the pass, because the path may have been swapped while the question was open.
- `write_in_container()` gives the pass for a write inside the workspace container, which is the sandbox, as a command there needs no question either.

Rook's rules judge a path from a folder that exists. For a write outside the project, that folder is the nearest existing folder above the file.

**Both write tools get a pass first** (`pass_for_write` and `write_pass` in `tools.rs`). The probe for "is the container running" is made once and its answer is handed to the write, so the place that was judged is the place that is written. Before this change the write probed again by itself, and a container that stopped in between would have sent an unasked write to the host.

**The question** uses the card and the asker of ADR 0142, with its own wording ("Write this file on your PC, outside the project?") and the whole path. What counts as a yes, who is asked, and that an agent cannot answer for the owner are the same.

**What no yes allows**, inside the project and outside it, is what Rook's rules refuse:

- private places: SSH and GPG keys, sign-ins of agents and cloud tools, browser profiles;
- the files that decide what runs at login (`.bashrc`, `.profile`, `/etc`, `/usr`, `/boot` and the like);
- the Git side: `.git`, hooks, `.husky`;
- agents' settings: `.claude`, `.codex`, `.opencode`, `.agents`, `.mcp.json`;
- agents' instruction files: `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursorrules` and the like;
- a path that leaves its folder through a link, and a file with a second name.

## What changes for someone using coder

- **An agent can no longer edit `AGENTS.md`, `CLAUDE.md`, `.husky/*`, `.claude/*` or `.mcp.json` in a project.** This is Rook's rule, kept as it was: an agent that can rewrite its own instructions or settings can remove its own limits. In an IDE the owner may want to ask an agent to update `AGENTS.md`; whether that should be a question instead of a refusal is the owner's decision, and it is not made here.
- **"Rerun" on a past `write_file` or `edit_file` outside the project is refused**, because that path has nobody to ask (`rerun_tool_call` builds a context without an asker).

## What is not done

- **The gap between the pass and the write.** Rook closed it by writing the bytes itself through the folder it held open. Here the tool writes by path after the pass, so a path swapped in that moment (for example by a command running in the container at the same time) is written unjudged.
- **The rules run on the async runtime.** Judging a write walks parts of the home folder; the coder test suite went from about 11 to 22 seconds. It is not moved to a blocking thread yet.
- **Linux only.** `moon-gate` uses `openat2` and `/proc/self/fd`, and `moon-coder` now depends on it, so the workspace no longer builds on macOS.
- **Claude Code turns do not go through the gate**, so their file edits follow Claude Code's own rules (see [ADR 0142](0142-commands-ask-on-the-host.md), "What is not done").
- **Reads are not gated.** `read_file`, `list_dir` and `grep` still read anything, a key included.
- **MCP servers, the turn-end formatter commands, and the browser and web tools** are as ADR 0142 left them.
- **Not tested in a running app.** The rule, both tools and the card's wording are tested; nobody has clicked the card.

## Rejected alternatives

- **Ask for every write.** Safer, but it would stop the agent at nearly every edit.
- **Ask instead of refuse for instruction and settings files.** It weakens a rule Rook had on purpose; the owner has not decided it.
- **Judge writes in the dispatch loop.** The target (which folder, container or host) is resolved inside the tool, so only there is the judged place the written place.
- **Keep ADR 0025's free writes and rely on the container.** Without a running container there is no boundary at all.
