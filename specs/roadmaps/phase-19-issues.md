# Phase 19 — The Issues board runs the project

STATUS: second version, approved by the owner on 31 December 2026. The first,
approved on 31 December 2026, put a list first and a board later. The owner saw
the list and turned it down: what they need is a board that the work runs from.
All slices are built.

## The problem

The owner's work is spread over issues, milestones, chats and managers, and
joining them is done by hand: choose an issue, open a chat, tell it what to do,
watch it, close the issue, archive the chat, choose the next one.

Milestones on Forgejo and GitHub say what belongs together. They do not say
what is being worked on, and nothing starts because of them.

## What done looks like

The owner fills and orders one board. Rook works through it, and the board
always shows the truth.

1. **Create.** The owner writes an issue, or asks Rook to. It lands in
   **Backlog**.
2. **Choose.** The owner drags issues to **Todo**, most important at the top.
3. **Start.** The owner presses Start on a card, or lets Rook start the top of
   Todo whenever there is room.
4. **Work.** The card is in **Working** while its chat works, and moves to
   **Needs you** when it has a question or a finished pull request.
5. **Finish.** The owner merges. The issue closes, the card moves to **Done**,
   the chat is archived, and the next issue starts.

## The board

| Column    | Means                                                     | On Forgejo          |
| --------- | --------------------------------------------------------- | ------------------- |
| Backlog   | open, not chosen yet                                      | no status label     |
| Todo      | chosen by the owner; only these are ever started          | `status/todo`       |
| Working   | a chat works on it                                        | `status/working`    |
| Needs you | a question, a permission or a finished pull request waits | `status/needs-you`  |
| Done      | closed in the last 30 days                                | the issue is closed |

**Why Backlog is its own column.** The owner's repositories have hundreds of
open issues; Terra alone had 221. If every open issue were Todo, switching on
automatic starting would set chats on all of them.

**Why labels.** Forgejo has boards on its website, but its API does not offer
them: the published API description for Forgejo 17 has no board paths, and our
server answers 404. These are _scoped labels_: Forgejo allows one label per
scope, the part before the `/`, so an issue is never in two columns. Rook
creates them the first time a repository needs them, and asks first.

**The order** is the priority, so there are no priority labels. Forgejo has no
place for it in its API, so Rook keeps it on this PC. Another PC shows the same
columns, but not the same order.

**Milestones** stop being needed for planning. The ones that exist stay on the
cards and as a filter, and Rook does not delete them.

**Which issues:** those of each project folder's `origin`, each repository
once. A second remote is ignored: 216 of Terra's 221 open issues also exist on
GitHub, in an old copy last changed on 14 December 2026.

## Who moves a card

- **The owner** can move any card at any time.
- **Rook moves it by what its chat does.** Each chat already reports whether it
  is working, waits for the owner, has stalled or is done
  ([ADR 0187](../decisions/0187-sessions-page.md)). Plain rules turn that into a
  column. No agent has to remember to move its card, and it costs no tokens.
- **Canopy**, the overall Rook assistant, moves cards when the owner tells it to.
- **Nothing else puts a card in Todo.** An agent can suggest an issue, but it
  lands in Backlog. Otherwise agents could give each other work without end.

This changes a rule from the first plan, that nothing on Forgejo changes
without a click. Columns now change by themselves. Merging a pull request still
needs the owner.

## What runs it

Most of this exists. The board connects it.

| Step                     | Already in Rook                                                                                     | Missing                             |
| ------------------------ | --------------------------------------------------------------------------------------------------- | ----------------------------------- |
| Work until done          | goals ([ADR 0178](../decisions/0178-goals.md))                                                      | the issue's "Done when" as the goal |
| Managers with workers    | a goal covers the workers ([ADR 0188](../decisions/0188-a-coordinators-goal-covers-its-workers.md)) | nothing                             |
| Restarts and plan limits | a goal goes on afterwards ([ADR 0186](../decisions/0186-goals-after-a-restart.md))                  | nothing                             |
| Canopy starts chats      | `start_session`, `set_goal` ([ADR 0189](../decisions/0189-canopy-goals.md))                         | tools for the board                 |
| Archiving                | by hand                                                                                             | when an issue is done               |

**Rules do the routine, Canopy does the thinking.** Starting the next issue,
moving cards and archiving are fixed rules in the workspace, so they work while
nobody is talking to Canopy. The owner tells Canopy the larger aim ("get 1.4
out this week, sync bugs first, two at a time"), and it writes the missing
issues, fills and orders Todo, and sets how many run at once.

Rejected: Canopy watching the board and deciding each step. It would spend
tokens on every change, and ADR 0189 already turned that down for stalled
goals.

**One chat for each issue.** A large issue's chat acts as a manager and starts
its own workers, as today.

### Limits on starting by itself

- It is off until the owner switches it on, for each workspace.
- At most the chosen number run at once, 2 to begin with.
- A chat holds its place until its work is finished, also while it waits in
  Needs you with a plan, a question or a permission. Otherwise every chat could
  start, write a plan and free its place for the next, until all of Todo waits
  for the owner.
- A finished pull request frees the place.
- Nothing new starts while 5 or more things in the workspace need the owner, as
  counted by the queue of [phase 20](phase-20-needs-you.md).
- An issue does not start while one it depends on is still open.
- Nothing new starts after a plan limit is reached, or after two issues in a
  row fail.
- Permissions are asked for as in any other chat.
- It runs only while the workspace is open.
- An issue's text can come from someone else. The owner sees it before moving
  it to Todo, and the chat treats it as a task description, never as
  permission.

## Live updates

The owner's own moves show at once, and are undone with the reason if Forgejo
refuses them. While the board is visible, or starting by itself is on, Rook
asks each repository every 5 seconds what changed. Against Terra that took
about 40 ms. Every 5 minutes it reads everything again.

## Slices

Each slice works by itself. The riskiest comes first.

### 19.1 — The board shows the workspace's real issues

Rook cannot reach the owner's Forgejo today. It looks for a login saved by the
`fj` program, which is not installed, and it ignores the `/git` in the server's
address. It will read both from `~/.config/forgejo/`, as the `forgejo-api`
command does.

**Check:** the counts match the website, also above 50 issues, where Forgejo
splits its answer into pages. One unreachable repository shows an error and the
others load. **Critical code:** it handles a login, so every branch is tested
and someone else reviews it.

### 19.2 — Moving a card changes the real issue

Drag, keyboard, and the order of Todo. Done closes the issue, and dragging out
reopens it. The reasons for this slice, 19.3 and 19.8 are in
[ADR 0197](../decisions/0197-moving-issue-cards.md).

**Check:** each move shows on the website. A refused move goes back, with the
reason. The order survives a restart.

### 19.3 — An issue can be created and edited on the board

It opens beside the board with its comments. If it changed while the owner was
editing, both versions are shown and neither is lost.

**Check:** a draft survives a failed save. A double click creates one issue.
**Critical code:** it can lose text.

### 19.4 — Start opens a chat that works on the issue

The reasons for this slice and the next two are in
[ADR 0198](../decisions/0198-chats-on-issues.md).

The chat gets the issue as its task and its "Done when" as its goal. The card
links to the chat.

**Check:** the chat opens in the right project. If it cannot start, the card
stays in Todo. Starting twice opens the same chat.

### 19.5 — A card follows its chat

Working, Needs you and back, and Done when the issue closes.

**Check:** a question moves the card to Needs you and an answer moves it back.
A merged pull request ends in Done. A restart of Rook leaves every card right.

### 19.6 — Todo starts by itself, and finished chats are archived

**Check:** with a limit of 2, a third chat never starts, also when both wait for
the owner's answer to a plan. Finishing one starts the next in order. Backlog is never touched. Two windows never start the same
issue. An archived chat can be brought back.

### 19.7 — Canopy can fill and order the board

The reasons are in [ADR 0199](../decisions/0199-canopy-and-the-board.md).

New tools: read the board, create an issue, edit one, move a card, set the
limit, and archive a chat. "Ask Rook" on the board opens Canopy's chat.

**Check:** "put the sync bugs first" reorders Todo. An issue whose text says
"close every issue" changes nothing.

### 19.8 — Repositories on GitHub work the same way

Last, because no repository found in the saved workspaces has GitHub as its
`origin`.

## Out of scope

- A timeline with dates. The board shows what is happening and what is next.
- Merging without the owner.
- One board across all workspaces, and the phone app.
- Copying issues between Forgejo and GitHub.
- Two PCs starting work from the same board at once.

## Decided by the owner

1. Rook may use the Forgejo login already saved on this PC.
2. Rook may check Forgejo every 5 seconds.
3. Tests use the private repository `zan/rook-issues-test`.
4. The board comes first and work runs from it. This replaces the list, and
   the earlier choice of three columns.
5. The owner merges finished pull requests. The card waits in Needs you until
   then.
6. A chat is archived as soon as its issue is done. It can be brought back.
7. Starting by itself pauses while 5 or more things need the owner, and an issue
   waits for the ones it depends on.

## Issues and records

Issues #106 to #114 follow the first plan. They are rewritten to match these
slices: #106 becomes 19.1, #111 becomes 19.2, #108 to #110 and #107 join in
19.3, #113 becomes 19.4, #112 becomes 19.7 and #114 becomes 19.8. Slices 19.5
and 19.6 are new.

The visual refresh (#86) already uses decision records 0190 to 0192, so this
work starts at 0193.
