# Phase 20 — One queue for everything that needs the owner

STATUS: approved by the owner on 31 December 2026. A slice is built once its issue is closed.

## The problem

With many sessions running, the owner is what they wait for. What waits is
spread out, and some of it is not shown as waiting at all:

| What waits                    | Where it shows on the Sessions page today                    |
| ----------------------------- | ------------------------------------------------------------ |
| A permission or a question    | A card above the list, one at a time, in no order of urgency |
| A goal that is blocked        | A row in the session list; its reason after a click          |
| A failed turn or a stuck goal | A row further down                                           |
| A finished pull request       | "PR 7" in small text on a row marked Done or Idle            |

Canopy's small window shows the same single card, and nothing else that waits.

If this is skipped, each extra session adds more looking around for the owner,
and Phase 19, a board of issues that starts sessions by itself (#106 to #120),
makes it worse.

## What done looks like

The owner opens the Sessions page or Canopy and gets one list, in one order, of
everything that needs them in every open workspace on this PC. Each entry says
what is wanted and can be dealt with on the spot. When the list is empty,
nothing waits for the owner.

## Code does the queue, the model manages chats

Set by the owner on 31 December 2026:

- **Canopy brings approvals to the owner.** Plain code finds, orders and shows
  them. No model reads them, sums them up or suggests an answer, so the queue
  costs no tokens and works when no model can be reached. Only the owner's click
  answers ([ADR 0171](../decisions/0171-canopy-answers-every-request.md)).
- **Canopy's model opens and manages the chats the owner names:** start one, send
  it a message, give it a goal, stop it. It does nothing by itself.
- **Canopy never edits or reviews code.** The chats do that
  ([ADR 0170](../decisions/0170-canopy-oversees-sessions.md)).

## The queue

It takes the place of the single card, on the Sessions page and in Canopy.

| Order | Entry        | Shows                               | The owner can                        |
| ----- | ------------ | ----------------------------------- | ------------------------------------ |
| 1     | Permission   | what the agent wants to do          | choose one of the card's own answers |
| 1     | Question     | the question and its choices        | choose, or type an answer            |
| 2     | Blocked goal | what the agent says it needs        | send a message, which resumes it     |
| 3     | Stalled      | the error, or why the goal is stuck | send a message, or set it aside      |
| 4     | Pull request | its title and the session's goal    | open it, or set it aside             |

Within a group, the longest wait comes first. Every entry names its workspace,
project and session.

**Why this order.** In group 1 an agent has stopped in the middle of its work
and goes on the moment it is answered. A blocked goal needs some thought. A pull
request holds up nothing by itself.

Rejected: ordering by how many other sessions an entry holds up. Rook knows
which workers a manager waits for, but not which issue needs which. Phase 19
could add that later from "Depends on" in the issues.

**One rule decides what needs the owner.** The workspace process works it out
next to the session's state, in `crates/moon-coder/src/runner/session_state.rs`,
and sends it with the session's _facts_, which the page already gets: state, goal,
commits, pull request and stalls
([ADR 0187](../decisions/0187-sessions-page.md)). The page and Canopy only show
it.

Rejected: working it out in the page. Canopy's model lists sessions without the
page, so the rule would exist twice and drift apart.

**Setting aside** hides a stalled session or a pull request until that session
is written to again. The session list beside the chat already works this way
([ADR 0114](../decisions/0114-sessions-in-the-sidebar.md)), but the record is kept by
each workspace's own window. It moves into the workspace process, so setting something
aside in one place counts in both. Permissions, questions and blocked goals
cannot be set aside, because an agent is waiting.

## Slices

Each works by itself and gets its own issue.

### 20.1 — The Sessions page shows the queue

The rule, and the list with permissions, questions, blocked goals and stalled
sessions. Each entry has its answers or a message box. This comes first because
the other slices build on it, and because a mistake here is the worst one: a
click grants a permission.

**Check:** with two workspaces open, a question in one and a blocked goal in the
other both show, in order. Answering in the chat removes the entry from the page
within about a second. A double click never answers the entry that moved up. An
entry being typed in does not move or lose its text when the list changes. It
works with the keyboard alone.

**Critical code:** every branch is tested and someone else reviews it.

### 20.2 — Canopy brings the queue to the owner

Canopy's window is small, so it shows one entry at a time, in the same order,
with the number that wait. "What needs me?" shows the queue without asking the
model, as "show running sessions" already does for the session list.

Canopy's chat got a message when a goal was blocked or stuck
([ADR 0189](../decisions/0189-canopy-goals.md)). The queue shows the same, also
for what stopped while Canopy was closed, which the messages missed. So the
messages went ([ADR 0207](../decisions/0207-canopy-shows-the-queue.md)).

**Check:** the page and Canopy show the same entries in the same order. Opening
the queue and answering an entry sends nothing to a model. A goal that got stuck
while Canopy was closed is there when it opens.

**Critical code:** as 20.1.

### 20.3 — Canopy's model finds the chats it manages

To manage a chat, the model has to find it and know how far it is. Its list stops
at 25 sessions with the running ones first, so on a busy PC a blocked one can be
missing. Of the facts, it gets only the state and the goal.

Sessions that need the owner come first in its list. The digest, its short
summary of one session, adds the pull request, the last commits, what the session
waits for and how long it has stalled. Of a card it still learns only that one
waits, since the card is the owner's to answer. The digest already names the
start of each command a session ran, and that stays as it is.

**Check:** with 30 sessions, one of them blocked and not running, "tell the
blocked one to go on" reaches it. The digest says that a card waits and adds
nothing of its question or choices. The size limit of a digest in ADR 0170 is raised on purpose and
still tested.

### 20.4 — An entry can be set aside

**Check:** it disappears from the page and from "Needs you" in the session list,
stays away after a restart, and returns when the session goes on and stalls
again. An open question offers no such button.

### 20.5 — Finished pull requests wait in the queue

Rook knows a pull request's address, because the session printed it, but not
whether it was merged. Without that, merged ones would stay in the queue. So
Rook asks Forgejo or GitHub: only about pull requests of the sessions in the
list, when the queue opens and every minute while it is visible.

It uses the Forgejo login from slice 19.1 (#106), so that comes first.

Issue #123 adds a card with a Merge button after an agent has reviewed a pull
request. Such a card stands in group 4, and its pull request has no second entry.
Without an open card, for example after **Not now**, the pull request has an
entry of its own.

**Check:** an open pull request shows, and leaves within a minute of being
merged or closed on the website. If the server cannot be reached, the entry
stays and says so. An address on another server, or of a repository that is not
the project's own, is never asked about, so the login cannot be sent elsewhere.

**Critical code:** it handles a login.

## What this changes in Phase 19

Slice 19.6 (#120) starts the next issue when there is room. The owner decided on
31 December 2026:

- Nothing new starts while 5 or more entries of that workspace need the owner.
  This answers the open question in the Phase 19 plan.
- An issue does not start while one it depends on is still open.

Slice 19.5 (#119) moves a card to Needs you by the same rule as this queue.
Whichever is built second uses the rule of the first.

## Out of scope

- A model that answers for the owner, advises on an answer, or watches sessions.
- A summary of what happened while the owner was away. It is the next thing
  worth doing, and code can build it from this queue and the log.
- A pull request's "Done when" list with proof for each line, and a warning when
  two sessions change the same files.
- Merging, apart from the card of #123. Closed workspaces, other PCs, and the phone.
- New notifications. Each workspace already tells the owner once.

## Decided by the owner

1. Code runs the queue. Canopy's model opens and manages the chats the owner
   names, and nothing else.
2. Rook may ask Forgejo and GitHub about the sessions' pull requests once a
   minute while the queue is visible.
3. Starting by itself pauses at 5 waiting entries and waits for dependencies.

## Issues and records

Slices 20.1 to 20.5 are issues #124 to #128, in that order.

Two decision records: one for the queue and its rule, which extends ADR 0187 and
replaces the messages of ADR 0189, and one for what Canopy's model is told, which
amends ADR 0170. They take the next free numbers when they are written, because
Phase 19 starts at 0193.
