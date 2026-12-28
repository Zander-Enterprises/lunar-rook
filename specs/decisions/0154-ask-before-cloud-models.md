# ADR 0154: A project's text goes to a cloud model only after a yes

## Context

A chat sends its words, the files the agent reads and the output of commands to the model that answers. With Claude, ChatGPT or any other hosted model, that text leaves the user's computers. The app sent it without asking.

The owner decided on 2026-12-27, for the old Rook: project text goes to a cloud model only after their own click, once per project, never because of an agent or a job. On 2026-12-28 they decided that this rule comes along.

## Decision

- **A card asks, once per project.** It shows when a chat's model is a cloud one and its project has no yes yet, before anything is sent. It names the account and the project. It is the same kind of card as for a command on the PC ([ADR 0142](0142-commands-ask-on-the-host.md)): only the user can answer it, on the desktop or the phone, and anything but a plain yes is a no. After a no the turn ends and nothing was sent. The message stays in the chat, and goes along with the next one the user sends.
- **The yes counts for every cloud model in that project**, and lasts until it is taken back under Model settings > Accounts. Chats without a project count as one project of their own, the home folder. A worktree belongs to its project.
- **A cloud model is one that doesn't run on a computer of the user's own.** Their own are this PC, addresses of a home network, and those of a Tailscale network. The address decides, not the account's name. An address that can't be read counts as cloud.
- **One place enforces it.** Every request says which project its text comes from (`cloud::sending`), and `InferenceClient` refuses a cloud model without that project's yes. A request that doesn't say is refused too, so a forgotten caller sends nothing. Claude Code's turns, which don't pass there, have the same check.
- **Background work never asks.** Titles, commit messages, project summaries and sub-agents go ahead with a yes and are refused without one.
- **Other projects stay out.** In a chat with a cloud model, the file tools refuse files of an open project without a yes, and its summary is left out of the instructions. A chat on the user's own model may read them. If such a chat then changes to a cloud model, a card asks for each project it read from, since its earlier messages go along.
- **The yes is for the folder that was there.** It is kept in `cloud-projects.json` beside the chats, with the time the folder was made, so another folder at the same path is asked about again.

## Limits

- **Commands and searches can read other projects.** The sandbox lets an agent's command read files outside the project, and Claude Code has tools of its own. Only the app's own file tools hold other projects back.
- **Which other projects a chat has read is forgotten when the app closes.** What an agent read with a command is never known, nor what a worker of the chat reported from a third project unless the agent looked at that worker.
- **Not every file system knows when a folder was made.** There the path alone counts.
- **An own computer may pass the text on.** A server on this PC that forwards to a cloud model is not noticed.
- **The inbox and the terminal's command helper** send what a website lists or what the user typed. With a project open, the helper also sends its branch names, and so needs the project's yes. The inbox asks for none.
- **Copying chats to Hugging Face** is a setting of its own, and is not covered.

## Rejected alternatives

- **A yes per account.** More cards for the same question. The owner asked for one per project.
- **A setting to allow everything.** It would be switched on once and forgotten.
- **Refuse and say where to allow it.** One more step than a card, for the same yes.
