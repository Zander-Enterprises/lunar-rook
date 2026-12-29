# ADR 0162: Base instructions for every chat

## Context

The owner's agents follow one text in every project, the Agent Bible: how to write readable code, to plan, to test in small steps, and what to ask before doing. It had to be copied into each project. The owner wants it to be what Rook starts from, for its users to add to or change (2026-12-29).

## Decision

- **The text comes with the app** (`crates/moon-coder/src/base_instructions.md`). It is the Agent Bible with the lines about the owner's own servers, tools and models worded for anyone.
- **The user can change it** on the Instructions page of the settings, and go back to the app's. Their version is one file in the app's data (`instructions.md`), for all workspaces. Until they change it, an update of the app updates it. An empty text means none.
- **What each workspace adds** stays as it was, on the same page.
- **It comes before the project's rules**, which win where the two disagree. The user's words for the workspace come last.
- **All chats get it**, those in Claude Code and OpenCode too. Sub-agents don't, as they don't get the project's rules either: their instructions are the task.
- **A project whose `AGENTS.md` carries the same text gets it once.** It is known by its title.

## Limits

- **About 2,300 tokens of every prompt.**

## Rejected alternatives

- **Write it into each project's `AGENTS.md`.** The app adds nothing to projects unasked.
- **Part of the app's own system prompt.** The user could not see or change it.
