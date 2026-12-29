# ADR 0160: Skills that come with the app

Builds on [ADR 0151](0151-skills-for-every-agent.md).

## Context

A new user had no skills until they pasted a link. The owner keeps a public collection, [zans-skills](https://github.com/Zander-Enterprises/zans-skills), and wants every install to start with it (2026-12-29).

## Decision

- **The whole collection is in the program**, all of it on. Nothing is downloaded. `scripts/update-skills.mjs` copies it into `crates/moon-coder/skills/`, which names the commit it is from.
- **Each skill can be turned off**, those the user added too. One that is off lies in a folder of its own (`skills/off/`), so that no agent finds it, Claude Code included.
- **The app's skills are put in place when it starts**, once for each version of them. One that is off stays off. They can't be removed, since the next version would bring them back.
- **A skill of the user's with the same name goes before the app's.** Removing it brings the app's back.
- **Descriptions share a limit** in the prompt. With fifty skills each gets 200 characters instead of 600.

## Limits

- **About 3,000 tokens of every prompt** say which skills there are. On a small local model it can pay to turn most off.
- **Someone who has the same skills in `~/.claude/skills`** sees them twice in Claude Code's chats, there as `rook:<name>`.

## Rejected alternatives

- **Download them on the first start.** The app would reach the network by itself, and an install without one would have none.
- **Files beside the program.** Each kind of package would need to find them in another place.
