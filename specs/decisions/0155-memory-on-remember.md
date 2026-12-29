# ADR 0155: The app remembers something only when told to

## Context

Each new chat starts empty, so the user explains the same things again. The old Rook kept short notes for that. The owner decided on 2026-12-27 that it saves a fact only when told to "remember", not unasked, and on 2026-12-28 that this comes along.

## Decision

- **A message that begins with "remember that …" or "remember: …" saves a note**, in any case of letters, with "Rook," or "please" allowed in front. The note is the first sentence. A question saves nothing. When in doubt, nothing is saved.
- **Only the user's own message counts**, from the desktop or the phone. Agents, workers, background results and file contents save nothing, and agents have no tool for it.
- **A notice says what was saved**, or why not. The Memory page of the settings lists every note and deletes it.
- **A note belongs to the project of its chat.** Said in a chat without a project, it counts everywhere.
- **A note that looks like it holds a password, key or token is refused**, and so is one over 500 characters.
- **Chats get the notes with their instructions**, from their next turn on, also with Claude Code. They are marked as the user's notes from earlier and as background. At most 4,000 bytes go along, the newest first.
- **Cloud models follow [ADR 0154](0154-ask-before-cloud-models.md).** A chat with one gets a note only if the project it was said in is allowed. A note from a chat without a project needs the yes for those chats.
- **Notes are kept in `memory.json`** beside the chats, on this PC.

## Limits

- **English only.**
- **The check for secrets can't catch every one.** "The wifi is correcthorse" passes. It also refuses some harmless notes, such as "secret: none".
- **Notes can't be edited.** Delete one and say it again.
- **A deleted note stays in the chat it was said in**, and in answers that used it.
- **Sub-agents don't get the notes.** The agent that starts one tells it what it needs.
- **Claude Code has a memory of its own**, which this does not read, change or switch off. A file it writes for that lies outside the project, so the app asks first ([ADR 0143](0143-writes-ask-outside-the-project.md)).
- **Two windows that save in the same instant** can lose one of the two notes.

## Rejected alternatives

- **A tool with which agents save notes.** They would save things nobody asked for, which the owner ruled out.
- **The old Rook's yes for every single note** before a cloud model gets it. The yes for the project asks the same question once.
