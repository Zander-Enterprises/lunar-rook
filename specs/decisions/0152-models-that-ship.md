# ADR 0152: The owner's choice of models ships with the app

Builds on [ADR 0139](0139-one-model-list.md), the list of models to choose from, and [ADR 0150](0150-models-per-job.md), the models for each kind of work.

## Context

The owner has worked out which model is good at what. Someone who installs the app starts with nothing chosen, so every job goes to the model of the chat. The owner asked on 2026-12-28 for a profile, "Zan's Defaults", that holds their models for the jobs and the other workers and ships in every release. The main model is not part of it.

## Decision

- **One file, `crates/moon-coder/zans-defaults.json`**, built into the app. It holds the list to choose from, the models for each job, the sub-agent model and each account's model for small jobs.
- **It holds while the user chose nothing.** A job they never changed goes to the model in the file, and the list to choose from is the file's until they make it theirs. Neither is copied into their settings, so a new release can bring better ones, and an account signed in later is used at once.
- **What the user chooses comes first, job by job.** Emptying a job is a choice too. The Jobs page says which jobs follow the file and has a button to go back to it.
- **Small jobs and sub-agents are filled in when an account is added**, because those are settings of the account. They are the user's from then on.
- **A model is named with the kind of its account**, and with the address where it is a server someone typed in. A model is left out where the user has no such account.
- **`bun run save:defaults` writes the file from the owner's own settings**, before a release. It shows the result first and writes with `--write`. It takes no names, ids or keys, and leaves out servers that only the owner's PC or network has.

## Limits

- **The main model isn't in it.** New chats start with the account the user signs in to first.
- **People who had accounts before** get the jobs and the list, but their accounts' settings stay as they are.
- **A model that is retired** stays in the file until the next release.

## Rejected alternatives

- **Copy the file into the settings on first start.** No account is signed in then, and later releases couldn't change anything.
- **Several profiles to pick from.** Nobody asked for a second one.
- **Fetch it from a server.** The app would call out by itself, and it would work only online.
