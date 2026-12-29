# ADR 0158: A code graph as a tab, made in the sandbox

Replaces the first version of the same day, which was a sidebar panel.

## Context

To see what a change affects, an agent reads many files, and a person opens many. An index of which function uses which answers it at once. Graphify makes such an index without a model, by parsing the code.

The first version ran it on the PC for every project, from the moment that was opened, wrote a folder into each project, and installed a release that was hours old. The owner wanted it as a tab in the editor, with dots and lines as Obsidian has them.

## Decision

- **The Graph is an editor tab**, one per project, opened from the button above the editor or the command palette. Each file is a dot, larger the more others it is linked to, in the color of its folder. A click shows what uses it and what it uses. A double click shows the functions in it.
- **It is off until the user turns it on for a project.** Then it is brought up to date when the project is opened and after changes, at a low priority, with two processes. Turning it off deletes the index.
- **Graphify runs only in the app's sandbox** ([ADR 0148](0148-built-in-sandbox.md)). It sees the project read-only and has no network. Its index is in the app's own data, so nothing is added to a project.
- **It is installed once, the first time it is needed**, with `uv`. That step has the network and sees no project. The version is fixed, was weeks old when chosen, and nothing newer than that is installed with it.
- **Godot games get links of their own.** Graphify doesn't read GDScript, so the app looks for `res://` paths and for each script's `class_name`.
- **Agents ask with a tool, `code_graph`**, Claude Code's chats too. It is offered once a project has it on. It gives a place and the names around it, never whole files, and works only for the chat's own project.

## Limits

- **Linux only**, as the sandbox is, and it needs `uv`.
- **Names are matched, not types.** Two functions of the same name can be taken for one, and calls made through a variable are missed.
- **Only the open project is kept up to date.** An agent in another one gets its last state.
- **Languages that Graphify doesn't know**, apart from GDScript, are missing.

## Rejected alternatives

- **Graphify's own server for agents.** A program that keeps running for each chat, for what one lookup in a file does.
- **Every function as a dot at once.** Thousands of them are a blot.
- **A library for the layout.** One more dependency for about a hundred lines.
