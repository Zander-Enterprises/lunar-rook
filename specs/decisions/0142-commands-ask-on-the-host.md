# ADR 0142: A command runs freely in the container and asks first on the host

Builds on [ADR 0141](0141-ask-first-gate-from-rook.md), which brought Rook's ask-first gate in as the crate `moon-gate` without wiring it.

## Context

Coder ran every command without a question. Inside the workspace container that is the design: the container is the sandbox. But `resolve_bash_target` falls back to the host whenever there is no running container, the folder is not mounted in it, or the session is in host mode. On the host a command can read sign-in files and keys, delete anything the owner can, and change what starts at login.

Rook's gate refused every command, because Rook had no sandbox to run one in. Coder cannot work that way: `bash` is how it builds, tests and searches.

The owner decided on 2026-12-28: a command runs freely inside the container and asks first on the host.

## Decision

**The rule is in `moon-gate`** (`command.rs`). `judge_command(place, command)` answers `Run(Pass)` for `Place::Container` and `Ask(HostCommand)` for `Place::Host`. A `HostCommand` becomes a `Pass` only through `yes()`. The rule does not look at the command's text: `ls` on the host asks too, because a rule that guesses which commands are harmless is a rule an agent can learn to get past.

**Every tool that starts a command gets a pass first** (`command_pass` in `tools.rs`):

- `bash`, after `build_bash_command` has chosen the target, so the place asked about is the place the command was built for.
- `open_terminal`, for a new tab and for restarting a stopped one. Reusing a running tab starts nothing and asks nothing.
- `terminal_tab` with `restart`, which runs the tab's command again.

A target that is not exactly the container's name counts as the host, so a new kind of target cannot run unasked by accident.

**The question is an `ask_user`-shaped card** (`runner/host_command.rs`). The asker sends a `ToolCall` event named `ask_user` with the id `host-command:<tool call id>`, parks it in the session's `PromptRegistry`, and waits. The panel and the phone companion render and answer it with the code they already have (`coder_respond_to_prompt`). The card is never written to the session file and never reaches the model: the model only reads the tool's result, which is the command's output or "not run".

**Only a plain yes is a yes.** The answer must be for the card's one question, pick "Run it" alone, and carry no typed text. These are all a no:

- sending a composer message instead, which resolves the prompt as skipped;
- Esc, which aborts the turn;
- both answers ticked, or any typed text, since neither is plainly a yes to this command;
- a card whose sender was lost.

**Who is asked.** A top-level session and a worker ask in their own panel. A sub-agent has no panel, so it carries its parent session's asker (`Subagent::host_asker`) and the card appears in the parent's panel; nested sub-agents pass the same one down. Where there is nobody to ask (a tool context made without an asker, or a resumed sub-agent whose parent is no longer mounted) the command is refused.

**An agent cannot answer for the owner.** `respond_to_worker_prompt` lets a coordinator answer a worker's parked `ask_user`. It refuses a card whose id starts with `host-command:`, since otherwise an agent would approve its own worker's command.

## What is not done

- **File writes are not gated.** `write_file` and `edit_file` still write anywhere, absolute paths outside the workspace included (ADR 0025). The gate's path rules from Rook are in `moon-gate` and not called.
- **MCP servers** are started on the side `bash` runs on. On the host that is a command nobody was asked about.
- **Turn-end formatter commands** (`flush_format_queue`) run a project's formatter and lint-staged configuration, on the host when there is no container. An agent can edit that configuration, so this is a way to run a host command without a card.
- **Detached `bash`** asks once, when it starts. What it does later is not asked about.
- **Browser and web tools** have no rule.
- **Claude Code turns do not go through the gate.** A session on the Claude plan hands the whole turn to the installed `claude` program (`runner/claude_code.rs`, [ADR 0135](0135-claude-plan-through-installed-claude-code.md)), which runs on the host and uses its own tools, not coder's. Its own permission questions arrive as cards, but with its rules: edits inside the project folders are accepted without a question (`--permission-mode acceptEdits`), a command can be allowed for the whole session, and nothing there knows the container from the host. A coordinator can also answer such a card for its worker, since only a `host-command:` card is refused in `respond_to_worker_prompt`.
- **No "always allow".** Every host command asks, which is noisy without a container. Whether some yes should last longer is the owner's decision.
- **The card looks like any other question.** It reuses the `ask_user` card, so it has no warning colour and nothing that marks it as a safety question.
- **Not tested end to end.** The rule, what counts as a yes, and the three tools are tested. The asker itself (event, parked prompt, cancel) and the `respond_to_worker_prompt` refusal have no test, because they need a mounted session; nobody has clicked the card in a running app.

## Rejected alternatives

- **Ask before every command everywhere.** Safer, but a card for nearly every step, when the container already is the sandbox.
- **Judge the command's text** (allow `ls`, ask for `rm`). A shell command can do anything through pipes, substitutions and scripts it writes first; a list of harmless ones would be wrong in ways that matter.
- **A new event type and a new card.** The cleaner end state, but it changes the protocol, the TypeScript bindings, the panel and the companion, in files other work is changing now. Reusing the `ask_user` card needs no frontend change.
- **Checking in the dispatch loops** (`dispatch_tool_calls`, the sub-agent loop). The target is chosen inside the tool, so a check in the loop could ask about one place while the command runs in another.
- **Refusing host commands from sub-agents.** Simpler, but without a container a sub-agent could then run nothing.
