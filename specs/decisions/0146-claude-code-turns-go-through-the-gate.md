# ADR 0146: Claude Code turns go through the gate

Closes a gap named in [ADR 0142](0142-commands-ask-on-the-host.md) and [ADR 0143](0143-writes-ask-outside-the-project.md). Changes how [ADR 0135](0135-claude-plan-through-installed-claude-code.md) hands out permissions for commands and file edits.

## Context

A session on a Claude plan hands its whole turn to the installed `claude` program (`runner/claude_code.rs`). That program runs on the host, as the user, with its own tools, so nothing in coder's `bash`, `write_file` or `edit_file` is involved, and the gate of ADR 0141 to 0144 never saw the turn.

Claude Code has its own permission rules, and what they want asked arrived as a card. But those rules are not the owner's:

- A read-only command (`ls`, `cat`, `git status`) runs without a question.
- "Allow for this session" lets a command rule, or every file edit, go unasked for the rest of the session.
- The user's or the project's own Claude Code settings can allow anything, for example `Bash(*)`.
- Nothing there refuses a write to a login file, or asks about `AGENTS.md`.
- A coordinator could answer its worker's permission card with `respond_to_worker_prompt`, and so approve its own worker.

The owner decided on 2026-12-28 that these turns must go through the gate before 1.0.0.

## Decision

**Every command and every file edit is asked of this app.** Each `claude` process is started with `--settings '{"permissions":{"ask":["Bash","Edit","Write","NotebookEdit"]}}'`. Claude Code checks ask rules before the permission mode and before every allow rule, and a tool matched by an ask rule is never approved by itself, so these tool uses come to `answer_control_request` as `can_use_tool` requests whatever other settings say.

**The gate answers them** (`GatedTool` in `runner/claude_code.rs`), with the same code paths coder's own tools use:

- `Bash` is a command on the host, always, since Claude Code never runs in the container. It gets the host-command card of ADR 0142: the whole command, "Run it" or "Don't run it", and only a plain yes is a yes.
- `Write`, `Edit` (and its older name `MultiEdit`) and `NotebookEdit` are host writes. The path is read from the folder `claude` runs in. Inside a bound folder the write is allowed without a card; outside it asks (ADR 0143); an agent's instruction or settings file asks wherever it is (ADR 0144); and what the gate's rules refuse is denied without a card. `ToolRegistry::host_write_pass` judges it and never treats it as a container write.
- A request that names no command or no file is denied.

The answer goes back in Claude Code's terms: `allow` with the input unchanged, or `deny` with the gate's words, which tell the model not to try another way.

**No "for this session" for these tools.** The gate has no "always allow" (ADR 0142), so the option is not offered for a command or an edit. Grants stored from before are still passed on the command line, but an ask rule comes before them. The gate's own yes for a chat came later ([ADR 0147](0147-allow-for-this-chat.md)) and covers these turns.

**Only the owner answers a permission.** Every permission card of a Claude Code turn, the gate's and Claude Code's own for its other tools, now has an id that `respond_to_worker_prompt` refuses. Claude's own question tool (`AskUserQuestion`) stays answerable by a coordinator: it is a question, not a permission.

## What is not done

- **Not tried against the real program.** The tests use a stand-in script that sends `can_use_tool` requests. That the installed Claude Code (2.1.354 here) sends one for every `Bash` call under a bare `Bash` ask rule, read-only commands included, comes from its documentation and has not been watched happening. If it does not, a read-only command still runs unasked. The `--settings` flag does exist in that version.
- **Claude Code's other tools keep its own rules**: web fetches, MCP tools, and whatever else it adds. They still show Claude Code's own card, with "for this session".
- **Reads are not gated**, as with coder's own tools. Claude Code's own rules decide them.
- **The moment between the answer and the write** is open here too: Claude Code writes after it is told "allow".
- **The stream-json control messages are not a documented interface.** This runner already depended on them before this change.

## Rejected alternatives

- **A PreToolUse hook passed in the settings.** A hook is checked before everything else and its deny cannot be overridden, which is stronger than an ask rule. But a hook is a command Claude Code runs: it would need a small program of ours that talks back to the app, where the ask rule reuses the permission channel that is already there.
- **`--setting-sources` to shut out the user's and the project's settings.** It would also drop the user's own model, MCP and tool settings, and the ask rules already come before any allow rule.
- **Keep Claude Code's cards and only add the gate's refusals.** Then read-only commands and session-wide allows stay, which is the gap the owner asked to close.
