# ADR 0156: OpenCode answers in Rook's own chat

## Context

The owner keeps OpenCode as an entry of its own in the app switcher (2026-12-28), and chose Rook's chat screen for it over OpenCode's own interface. The old Rook drove OpenCode through its web server, with local models only.

## Decision

- **An OpenCode account** names a model server, by default the Ollama on this PC. A chat on it runs its turns in OpenCode, as a chat on a Claude plan runs them in Claude Code ([ADR 0135](0135-claude-plan-through-installed-claude-code.md)). Titles and other small requests go to the server directly.
- **The switcher's OpenCode button** (since 2026-12-29 only the command `Screen: OpenCode`; the owner wanted the settings in its place) opens the chat screen with only those chats listed. A new chat there uses the OpenCode account. Without one, the button opens the form to add it.
- **The app talks to it over the Agent Client Protocol** (`opencode acp`), one line of JSON a message. OpenCode asks through it before each change to a file, with the whole new text.
- **OpenCode runs only in the app's sandbox** ([ADR 0148](0148-built-in-sandbox.md)), its commands with it. So the sandbox holds it to the project, whatever its settings say. Without the sandbox there is no OpenCode.
- **What needs a yes gets the usual card**: a file that agents take instructions from, and any file outside the project. After a yes the app writes the text that OpenCode showed, because the sandbox can't. It never replaces a file that holds something else than what OpenCode worked from. Files outside the project are not shown in the sandbox, so only new ones can be made there.
- **A no doesn't end the answer.** OpenCode stops when a call is refused, so the app tells the model what became of the call and lets it go on, at most twelve times a turn.
- **Its settings are the app's.** They name one server and one model, no web search, plugins, skills or sharing. A project's own OpenCode settings are ignored, since they could start programs or name another server. The app passes on the project's `AGENTS.md`, the skills and the notes itself.
- **Each chat has a folder of its own** for OpenCode's copy of it, below `opencode` beside the chats. It goes when the chat is deleted. A chat taken back to an earlier point starts a new session there.

## Limits

- **Only a server on the user's own computers that needs no key.** The sandbox shows OpenCode's settings to the commands it runs, so a key in them would be no secret. Cloud models need a go-between that holds the key, as the old Rook had.
- **Linux only**, as the sandbox is.
- **OpenCode has to be installed** in `/usr`, `/opt` or `~/.opencode/bin`. The app doesn't bring it. Tested with 2.6.6; other versions are not refused.
- **A message sent while it answers waits** until the answer is done.
- **A chat can't go on from a single step**, only from one of the user's messages.
- **The context size is what the app knows of the model**, not what Ollama loaded it with. Ollama cuts a longer conversation without saying so.
- **It can't start workers or use the app's other tools.**

## Rejected alternatives

- **OpenCode's own interface in the window.** Its questions would look unlike the app's cards. The owner chose against it.
- **The web server the old Rook used.** It has to be asked again and again for what waits, and its interface can do far more than its tools.
- **Letting only one version run.** The old Rook did, because OpenCode's own rules were part of its protection. Here the sandbox is.
