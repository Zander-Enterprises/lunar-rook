# ADR 0177: A chat goes on when its background jobs end

Amends [ADR 0102](0102-background-work.md) (which jobs wake a chat, and what a restart does to them) and [ADR 0135](0135-claude-plan-through-installed-claude-code.md) (one `claude` process per turn).

## Context

Workers started a long test run, ended their turn, and never came back. A nudge hours later found the run finished. The causes:

- A Claude Code chat's background commands belong to the `claude` process, and only that process tells its model of their end. Rook ended it seconds after each turn, with SIGKILL. The job was then unwatched. Sometimes it ran on, though it was reported as stopped.
- A turn waited for as many answers as it had sent messages. Claude Code answers several at once, so such a turn never ended, and the coordinator never heard of it.
- Rook's own jobs were known only in memory. A wake-up that failed was dropped without a word. A message that arrived in the moment a turn ended could be queued after the last look at the queue.

## Decision

- **`claude` stays while it has background jobs.** The turn still ends when Claude rests. When a job ends, Claude goes on by itself, and Rook runs that as a turn. Without jobs the process ends with its turn, as before.
- **Claude Code's own signals say when a turn is over:** its session state, and the receipt of each message. A `claude` that sends no state is given a few seconds after its answer, as before.
- **Every job is on record in the chat's file:** running, done, failed, timed out, cancelled, or lost, with its exit code, and whether the agent was told. A job ends once and is told once. This holds for Rook's own jobs and for Claude Code's.
- **Nothing is run again.** After a restart, a job that was running is _lost_: the chat gets one message that says so and asks it to look at the output first. A cancelled job stays cancelled and wakes nobody. A job whose Rook still runs is left to that one.
- **Rook asks `claude` to end** (SIGTERM), which stops its jobs. Rook's own jobs are stopped with everything they started.
- **Waiting is not finished.** `observe_worker` and `list_workers` give `waiting_for`, and the coordinator is told that the worker only ended a turn.
- **A wake-up that fails shows as an error in the chat**, and through it reaches the coordinator. The news comes with the next turn.
- **A running job that wakes a chat holds off idling** (a logind `idle` lock, Linux only), for four hours at most: Claude Code doesn't say which commands are servers that never end. Putting the PC to sleep by hand still works.

OpenCode needs none of this. It runs in the sandbox, which ends everything with the turn, and its model is told so.

## Rejected alternatives

- **Keep the turn open until the jobs end.** A server started in the background would hold it open for good, and the user's messages would queue behind it.
- **Forbid Claude Code's background commands** and offer only Rook's `bash`. It would lose its own tool, and ask the model to know the difference.
- **Look at the jobs at intervals.** Claude Code tells of the end at once.
- **Run a lost command again.** It may have finished, or have changed something.
- **Block sleep instead of idling.** It would also refuse the user's own "Suspend".
