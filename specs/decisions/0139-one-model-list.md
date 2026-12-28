# ADR 0139: One list of models across accounts

## Context

The composer's menu listed the providers, then the models of one of them,
then the effort levels. To use a model of another account the user first
switched provider, opened the menu again, and picked. The settings were
built the same way: a tab per provider, two model fields and a catalog
that filled whichever field was clicked last. A second click on "Claude
subscription" added a second, identical Claude.

## Decision

- **The user chooses from one list of models**, whatever account each
  comes from. The composer's menu shows that list and the thinking levels,
  nothing else. `src/lib/modelList.ts` builds it.
- The list is the user's: `model_list` in the settings, an ordered list of
  account and model. While it is empty the app fills in: every model of an
  account that lists 12 or fewer, and the chosen model of the others. The
  first change makes it the user's own. The default is always on it.
- **Accounts that can't answer aren't offered**: signed out, without a key,
  or removed.
- Picking a model picks its account with it, for that chat. A chat that ran
  in Claude Code can't leave it (ADR 0135), so picking another account's
  model there opens a new chat and takes the draft along.
- **A computer has one Claude sign-in**, so several `claude_code` entries
  show as one account. Removing it removes them all. The entries are not
  merged on disk, because chats and pinned workspaces point at their ids.
- The settings have a page each for models, accounts, instructions, tools
  and the rest, and every change saves as it is made. The model for
  sub-agents is one choice for all accounts; the backend still keeps one
  per account.

## Rejected alternatives

- **Grouping the menu by account.** It is the list the user wants to read,
  not the billing. The account shows beside each model.
- **Keeping the list in the browser's storage.** It would differ between
  windows opened on different backends, and the phone could never use it.

A client that doesn't know `model_list` leaves it out when saving, and the
saved list stays.
