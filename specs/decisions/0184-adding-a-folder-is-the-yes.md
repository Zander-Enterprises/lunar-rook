# ADR 0184: Adding a folder to the workspace is the yes for it

Supersedes the card of [ADR 0167](0167-one-yes-for-a-workspace.md) for the folders of a workspace. What counts as a cloud model stays as in [ADR 0154](0154-ask-before-cloud-models.md).

## Context

Rook asked before a project's text went to a cloud model, first per project, then per workspace. The user had already chosen the folders by adding them, so the card asked the same thing twice. Where it asked per project, a chat was refused folders of its own workspace and showed no card.

The owner decided on 2026-12-31: every folder that is added to the workspace is accessible to the model.

## Decision

- **A folder in the workspace needs no card, with any model.** That holds for its worktrees and for folders added later. Taking the folder out of the workspace takes the access back.
- **A chat in a folder that was taken out is refused** a cloud model, and no card offers it.
- **A worktree is bound without a card only from its project's own `.worktrees/`.** Otherwise an agent could put a link to another folder there and have it added.
- **An agent still asks before it adds a folder** (ADR 0167). That card is now what keeps an agent from widening its own access, and it says that any model can then read the folder.
- **A chat without a project keeps its card**, once per workspace. It works in the home folder, which nobody added. A yes given for a workspace before this counts for these chats.
- **Notes said in a chat without a project** reach every chat of the workspace without that yes. The user typed them for other chats to know.

## Consequence

A private project that must not reach a hosted model has to stay out of a workspace whose chats use one. Nothing warns when such a folder is added.

This decision does not limit what an agent reads outside the workspace. Its file tools open any file whose whole path it names (ADR 0025), and its commands read what the sandbox shows them. Before, the card stood in front of the first such read of a workspace. After a yes it held nothing back either.

## Rejected alternatives

- **Keep one card per workspace.** It asks about folders the user has already chosen.
- **Drop the card for chats without a project too.** The home folder holds far more than the user chose to share.
