# ADR 0170: Canopy oversees sessions and does not touch code

Extends [ADR 0165](0165-rook-assistant.md). Canopy's tools may not answer cards: [ADR 0171](0171-canopy-answers-every-request.md) stays the only way, by the owner's click. The listing's order and the digest's fields and size are extended by [ADR 0208](0208-canopy-finds-what-needs-the-owner.md).

## Context

Canopy's chat ran as an ordinary coder chat in a folder-less workspace, so it had file and shell tools, and watching a session meant a 2000 character preview of its last answer. The owner wants Canopy to talk to them, then hand the work to the sessions and projects that need it, and to watch them cheaply.

## Decision

- **Seven tools, plus looking.** ([ADR 0172](0172-canopy-looks-at-the-screen.md)'s `look_at_screen` stays; it is not a code tool.) In the popup process only (`CoderHandle::set_overseer`), a chat's tools are `list_sessions`, `session_digest`, `session_detail`, `send_to_session`, `stop_session`, `start_session` and `project_graph`, and any other tool name is refused. They map to `RookAction` (`List`, `Inspect`, `Detail`, `Send`, `Stop`, `Start`, `Graph`) and run through the same per-workspace sockets (and desktop RPC `coder_new_session`, `coder_code_graph`) as the session list. A new session is created like the companion's, so the owner's open chat does not move. Chats of Claude Code and OpenCode carry their own file and shell tools, so Canopy refuses them.
- **Stopping asks the owner.** `stop_session` parks a question card, naming the session as the workspace reports it, and stops only on the owner's single plain yes.
- **No tool answers a card.** `RookAction` has no way to reach `CanopyRequest::Decide`; a test checks it. A digest says only that an `approval` or a `question` waits. A message sent to a session is not an answer to a card.
- **A digest, not a transcript.** `Inspect` returns status, project, last ask, last answer, tool calls as name and target (repeats counted, the call id kept for `Detail`), files changed, whether a card waits, and errors. Caps: ask 200 characters, answer 400, call target 80, tool name 40, 12 calls (older ones counted), 12 files (rest counted), 3 errors of 160. Worst case is under 6000 bytes, typically under 1000, and a test checks both. The workspace reads up to 300 events to build it; only the digest crosses the socket.
- **Detail on demand.** `Detail` returns one `ask`, `answer` or call in full, cut at 6000 characters. `Graph` returns the project's `code_graph` answer cut at 4000, so Canopy learns where code lives without reading any. A listing names at most 25 sessions, running first, with titles cut at 60 characters.
- **Rook's list shows the digest**, details on a click, and has a "New session" entry for this PC.

## Rejected alternatives

- Send the whole replay and let the model skim it: tokens grow with every tool result, and results carry file contents.
- A summarising model in the workspace: a second model call per look, and the transcript would go to a model for nothing a rule cannot do.
- Keep code tools on Canopy for small jobs: a session in the project has the sandbox, rules and review; Canopy would not.
- A confirmation the model attests to (`confirmed: true`): the model could set it.

Remote machines over Tailscale come later and need their own decision on authentication.
