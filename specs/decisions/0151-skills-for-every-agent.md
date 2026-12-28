# ADR 0151: Skills for every agent, added from GitHub

## Context

A **skill** is a folder with a file `SKILL.md` that tells an agent how to do one kind of work, sometimes with scripts beside it. Agents read only its name and description at first, and the rest when a request fits. Many people publish theirs on GitHub.

`specs/coder.md` said that coder finds skills in a project's folders. No code did. The owner wants skills that every agent has in every project, added by pasting a GitHub link and ticking the ones to have (2026-12-28).

## Decision

- **A Skills page in the settings.** Paste a link, press _Look_, tick, press _Add_. The page lists what is added, where it came from, and removes it.
- **One folder for all of them**, `skills/` in the app's data folder, beside the workspaces.
- **Every kind of agent gets them.** Chats and sub-agents get their names, descriptions and paths in the system prompt and read the file with `read_file`. Claude Code turns get the folder as a plugin (`--plugin-dir`), so there a skill is called `rook:<name>`. A change reaches a chat with its next turn.
- **Programs that come with a skill run in the sandbox** ([ADR 0148](0148-built-in-sandbox.md)), which shows the folder read-only.

**A link is not trusted.** Only `github.com` is accepted, and the app builds the address for Git itself from the owner's and the repository's name. Links inside a repository are written as plain text files, since one could lead to a file of the user's. Only folders that were offered can be added, each under a name of letters, digits and dashes, up to 20 MB. Nothing in a skill runs when it is added.

**A skill can't set Claude Code up.** Claude Code takes more than a name from a skill's header: programs to start on the PC by themselves (`hooks`) and tools to allow without asking. So the app writes the header itself, with only the name and the description, and leaves hidden files behind. Shell lines that Claude Code would run while it reads a skill are switched off (`disableSkillShellExecution`), for the user's own skills too: they would run on the PC. The user's own hooks stay on, since they may be there for safety.

The app reaches GitHub only when the user presses _Look_.

## Limits

- **A skill is instructions, and agents follow them.** A bad one can mislead an agent. The page says so. What the agent then does still meets the gate and the sandbox.
- **No updates.** Adding a skill again replaces it with the newest.
- **A branch with a slash in its name** can't be told from a folder in a link, so its first part is taken as the branch.
- **Private repositories** work only if Git can reach them without asking for a password.
- **Skills inside a project** are still not found by coder. Claude Code finds its own.
- **The user's existing skills** in `~/.claude/skills` and `~/.agents/skills` are left alone. Claude Code reads the first of these anyway.

## Rejected alternatives

- **Install into `~/.claude/skills`.** Other programs own that folder, on the owner's PC through their dotfiles, and a removal here would reach them.
- **Download GitHub's archive instead of using Git.** It needs two more dependencies, and Git is required by the app already.
- **Put the whole text of each skill in the prompt.** Dozens of skills would fill it.
