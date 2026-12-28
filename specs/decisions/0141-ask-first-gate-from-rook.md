# ADR 0141: Bring Rook's ask-first gate in as the crate `moon-gate`

## Context

This fork is becoming Lunar Rook: Rook, the owner's agent app, living inside moon-ide instead of carrying an IDE of its own. Rook's main safety rule is its **ask-first gate**: every tool call an agent wants to make (read a file, write a file, run a command) is judged before it runs, and the answer is "go ahead", "ask the owner" or "refused".

moon-ide's coder has no such gate. [`specs/coder.md`](../coder.md) says "No popups. The user's safety boundary is the workspace container", and `bash`, `mcp_call` and writes to absolute paths outside the workspace run without a question. If the two are merged without the gate, an agent in this app can do what Rook was built to refuse: read sign-in files, browser profiles and keys, or change the files that start programs at login.

In Rook the gate is the folder `rook/app/src-tauri/src/policy/` of the zanmarchy repository. It has no tie to Tauri and needs only `libc`, `serde` and `serde_json`.

## Decision

Copy Rook's policy as it stood at zanmarchy commit `64dc94c` into a crate of its own, `crates/moon-gate`, with its tests. Nothing calls it yet. This change only makes the rules available here, compiled and tested, so the wiring can be a separate change that is reviewed on its own.

What the crate offers:

- `Call::read(tools, name, input)` turns a tool's name and JSON arguments into a call the gate understands, or refuses an unknown tool or field.
- `Policy::judge(session, call)` answers `Verdict::Ask(approval)` or `Verdict::Refuse(why)`. There is no "allow" answer: a read inside the session's folder comes back as an approval the mode has already said yes to.
- `Policy::approve(approval)` judges the call again, because a path may have been swapped since the question was shown, and only then returns the `Pass`. No other code can make a `Pass`.

Three things differ from Rook's copy, all forced by leaving Rook:

- **The write order is gone.** In Rook a yes to a change did not let the agent write: Rook's own writer wrote exactly the bytes the card showed (`policy/write.rs`, tied to Rook's `change` and `replacer` modules). Those modules stay behind, since moon-ide has its own editor and file tools. The gate still judges a write and still refuses the ones no yes may allow, but `approve` answers every write with "can't make a change yet", as it did in Rook.
- **`fd_path` is a local function** in `paths.rs` instead of an import from Rook's `replacer`.
- **Items that were `pub(crate)` are `pub`.** In Rook the chat, the engines and the sandbox were in the same crate. Here they will be other crates. A `Pass` still has a private field, so nothing outside can forge one.

The crate uses the workspace's edition (2021), tabs and `rustfmt` settings, so `bun run fmt` and the pre-commit hook treat it like every other crate.

## What is not done

- **Coder does not go through the gate.** The call has to be made in three places: `dispatch_tool_calls` in `runner.rs`, the sub-agent loop in `subagent.rs`, and `rerun_tool_call`. A check only in `ToolRegistry` would miss the worktree, worker and sub-agent tools.
- **Every shell command is refused**, as in Rook (`call.rs`). Coder cannot work that way, so what a command needs before it runs is an open product question for the owner.
- **A write cannot be approved**, for the reason above. Rook wrote the shown bytes itself, which closed the gap between the question and the write. How coder's `write_file` and `edit_file` keep that promise is to be designed.
- **MCP tools, the browser tools and web fetches have no rule.** The gate knows only read, write, search and shell.
- **The owner's other rules are not in this code** and never were part of `policy/`: cloud only after a click per project, and memory saved only on "remember".
- **The spec still says "No popups".** `specs/coder.md` changes in the same commit as the wiring, when the sentence stops being true.

## Rejected alternatives

- **Rewrite the rules for moon-ide's tools.** The rules come with about 3,700 lines of tests; most of them are about paths, links and sign-in files, which do not depend on the tool. Copying keeps the tests.
- **Wire it in the same change.** `runner.rs` is 16,000 lines and is being changed by other work at the same time. A crate that nothing calls cannot break coder, and it can be reviewed against Rook's copy line by line.
- **Depend on the zanmarchy repository.** That would pull a path or git dependency on a repository this one is replacing parts of.
- **Keep edition 2024 for this crate.** `cargo fmt` and the hook's `rustfmt --edition 2021` then disagree about import order, so every commit would fight the hook. The code builds unchanged on 2021.

## How it was checked

`cargo clippy -p moon-gate --all-targets -- -D warnings` is clean, and `cargo test -p moon-gate` passes 100 tests. The tests make scratch folders under the temporary directory and nothing else. `tests/write.rs` from Rook is not here, because it tested the write order.
