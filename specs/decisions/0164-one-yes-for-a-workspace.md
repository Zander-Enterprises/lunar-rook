# ADR 0164: One yes to cloud models covers the whole workspace

Supersedes the scope of the yes in [ADR 0154](0154-ask-before-cloud-models.md). What counts as a cloud model, and that only the user can say yes, stay as they are there.

## Context

ADR 0154 asked once per project and held every other project back. In a workspace with several folders, an agent that was asked to look at a second one was refused, and no card appeared: the user had to open a chat in that folder to find it. Saying "I allow it" in the chat changed nothing.

The owner decided on 2026-12-29: a folder in a workspace is available to the whole workspace, once they approved it.

## Decision

- **The card asks once per workspace.** The yes covers every folder in it, their worktrees, chats without a project, and folders the user adds later. A folder taken out is no longer covered; adding it back covers it again.
- **Each workspace has its own yes, and it never covers another workspace's text.** Not file tools, not background checks, not notes: the same folder in another workspace goes by that one's. It is taken back under Model settings > Accounts, for the workspace as a whole.
- **An agent that adds a folder asks first.** `add_folder` and `clone_repo` show a card that only the user can answer, with any model. Without it, an agent could widen the yes by itself. The card shows the real place, and a folder that leads elsewhere after the yes is refused. `init_repo` makes an empty folder and doesn't ask.
- **The yes is for the workspace that was there.** It is kept with the time the workspace's own folder was made, so a new workspace with a deleted one's name is asked about again.
- **Notes** ([ADR 0155](0155-memory-on-remember.md)) reach a cloud model only if the project they were said in is covered here. A note from another workspace never does.

Yeses given per project don't count any more. Each workspace asks once.

## Rejected alternatives

- **A card for each folder, shown in the chat that needs it.** No dead end either, but the user already chose the folders by adding them.
- **Allow what is in the workspace at the time of the yes.** A folder added later would bring the refusal back.
