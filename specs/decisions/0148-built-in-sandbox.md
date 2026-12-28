# ADR 0148: Agents' commands run in a sandbox that comes with the app

Builds on [ADR 0142](0142-commands-ask-on-the-host.md): a command in the sandbox runs freely, a command on the PC asks. Changes [ADR 0146](0146-claude-code-turns-go-through-the-gate.md) for Claude Code's commands.

## Context

The only sandbox was the workspace container, which needs Docker installed, running, and open to the user. On the owner's PC it isn't: the Docker socket refuses their account. So every command fell back to the PC, and every command asked.

The owner decided on 2026-12-28 that the container must come with the app, so that it exists on any machine, and that commands inside it must not ask.

## Decision

**The sandbox is made with bubblewrap** (`bwrap`, crate `moon-sandbox`), a small program that starts another one with its own view of the files, using Linux namespaces. It needs no daemon, no image to download and no setup. WebKitGTK, which draws this app's window, already depends on it on Arch, Debian, Ubuntu and Fedora; our `deb` and `rpm` packages now name it too.

**Where a command runs** (`ToolRegistry::bash_target`): in the workspace container while one is running, as before; otherwise in the sandbox; and on the PC only where the sandbox doesn't work or the chat is set to "Force host". The app sets the sandbox up when a workspace opens and starts a program in it to see that it works. If it doesn't, commands ask, as before this change.

**What is inside:**

| There                                                                            | Not there                                                                         |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| The workspace's folders, writable                                                | The rest of the home folder: SSH keys, sign-ins, browser profiles, other projects |
| `/usr` and `/opt`, read-only, and what programs need of `/etc`                   | The rest of `/etc`, `/run`, the Docker and Wayland sockets                        |
| Developer tools from the home folder (cargo, rustup, mise, bun, node), read-only | The app's environment variables, which can hold keys                              |
| The network                                                                      | The PC's other processes and the login's keyring                                  |
| A home folder and `/tmp` of its own, kept between commands                       |                                                                                   |

A folder that is, or holds, the home folder or something private isn't shown at all: its commands ask.

**What could reach out is locked** (`locks.rs`). The app runs `git status` on the PC by itself, and Git starts programs that a repository's settings name. So an agent that could change those settings, or lead Git to others, would run a program outside the sandbox without anyone starting it. Two things stop that:

- _In the sandbox_ these are read-only: a repository's settings, its hooks, files the settings name inside the project, the files that tie a worktree to its repository, and `.husky`. The folders above them can't be moved away. A project folder without a repository gets an empty `.git` in its place, so that an agent can't make one there with settings of its own. A repository gets a file `commondir` that names itself: Git follows that file if there is one, so an agent mustn't be the one to make it.
- _On the PC_ every Git the app starts goes through `moon_core::git::command`, and so do the settings Claude Code is started with. It asks no program which files changed, doesn't look inside repositories nested in the project, which have settings of their own, and takes no plain folder for a repository.

Agents' instruction and settings files are read-only too, since changing them asks ([ADR 0144](0144-agent-files-ask.md)). Nothing is locked through a link, which an agent could have pointed at a key. A worktree brings its repository's Git folder only if that folder names the worktree in turn.

`tests/escapes.rs` plants a program in each of these ways and then looks at the project as the app does.

**When an agent needs the PC**, for example to `git push` with the owner's key, it says so and the owner is asked: `on_host: true` on `bash`, and `dangerouslyDisableSandbox: true` for Claude Code.

**Claude Code's commands go in the same sandbox.** The gate answers its permission request with the command wrapped in the sandbox's own line of shell, so it needs no card.

**Files in `/tmp`.** Agents write a file there and then name it in a command. The sandbox has its own `/tmp`, so `write_file` and `edit_file` write there from inside the sandbox, without a question. A read falls back to the PC's `/tmp` when the sandbox's doesn't have the file.

## Limits

- **Linux only**, like `moon-gate`.
- **The network is open**, so a command can reach servers on this PC and send the project's own files anywhere. Package managers need it.
- **What the project itself starts is not locked.** An agent can change `package.json`, a `Makefile` or a build script, and the owner may run it on the PC later.
- **The owner's own `git` in a terminal** doesn't have the app's settings. In a project where an agent made a nested repository, or made the project folder look like a repository itself, a `git status` typed by hand can start a program the agent planted. `git config --global safe.bareRepository explicit` closes the second.
- **A rebase an agent left half done** can name commands, which run if someone continues it on the PC.
- **`git worktree add` and `git init` don't work inside the sandbox.** The app's own tools for both do, or `on_host`.
- **Submodules** with changes inside them no longer show as changed in the app.
- **Locks cover the top of each folder.** An `AGENTS.md` in a subfolder, or one that doesn't exist yet, can be written by a command.
- **Claude Code's commands** lack two of the extra limits, because Claude Code starts them itself: an empty kernel keyring, and no abstract sockets (which X11 listens on).
- **Agent terminals, MCP servers and turn-end formatters** still run on the PC. A new agent terminal still asks.
- **Some distributions switch off unprivileged namespaces.** There the trial start fails and commands ask.

## Rejected alternatives

- **Add the owner to the `docker` group.** Whoever reaches the Docker socket is root on the PC, agents included, and every machine would need it done by hand.
- **Rootless Podman.** Still something to install, configure and download images for on each machine.
- **Ship a container image with the app.** Gigabytes, and the project's tools would have to be installed again inside it. The sandbox uses the ones the PC has.
- **Rook's own sandbox as it was.** It was built to hold a whole engine to a few ports and left private files inside the project out one by one. It is the source of the ideas and the kernel limits here, but it allowed no general commands.
