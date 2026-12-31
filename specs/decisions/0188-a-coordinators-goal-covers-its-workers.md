# ADR 0188: A coordinator's goal covers its workers

Amends [ADR 0178](0178-goals.md).

## Context

A coordinator could report its goal done while a worker's pull request was missing, and repeated "tests are running" while its worker sat idle.

## Decision

- **A spawned worker's task is its goal.** A session attached later gets none.
- **A steer is added to that goal's text**, never replaces it, and goes on with a goal that rested or was met. A goal the user set themselves on a worker keeps its text.
- **Two stops.** `abort_worker` pauses the goal until the coordinator steers again. A stop of the user's (stop, second stop, archive) pauses it until the user writes, also when it follows the coordinator's; a steer then runs a turn but leaves the goal paused.
- **One notice for each end** of a worker's goal (done, blocked, stuck, paused by the user), with the reason, when the turn is over. It takes the place of the notice about that turn. A worker with an active goal that ends a turn is not reported. The coordinator's own stop is not reported.
- **A coordinator rests** while its workers work. It is not asked about workers that have a goal, since each is looked after by its own.
- **`done` is refused** while an attached worker's goal is not met, naming each with its state. Workers that are not loaded are read from their files. `blocked` stays possible.
- **A worker need not push.** Its coordinator lands or publishes the branch, and is told when the commits are only on this PC. Refusing `done` until a push would ask the user to approve one for every worker.
- **The way out:** a worker that is disconnected, closed or landed, archived or deleted does not count, nor one given up with `abort_worker` and `give_up: true`. A later steer counts it again.
- Nothing here answers a permission card or an `ask_user` question.

## Rejected alternatives

- **Replace the goal with the steer.** A short nudge would lose the task.
- **Only `close_worker` as the way to give up.** It removes the worktree, so giving up on a worker with uncommitted work would mean dropping it.
- **Leave the user's stop to the coordinator to respect.** The goal's status records who stopped it.

## Limits

- A notice that was due when Rook closed is not sent again; the coordinator is told it was cut off, and `done` still names the worker.
