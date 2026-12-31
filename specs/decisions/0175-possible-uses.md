# ADR 0175: The code graph says what it may have missed

Extends the tool of [ADR 0158](0158-code-graph.md).

## Context

Graphify matches names and misses calls made through a variable. Asked what uses `refresh_code_graph`, which is called as `host.refresh_code_graph(...)`, the tool answered `used_by: []`. An agent that believes this can delete code that is in use, and [ADR 0169](0169-graph-first-for-every-agent.md) has every agent ask the graph first.

## Decision

- Asked about a name, the tool also searches the project's text for it, as a whole word. Places that the graph has no link for are returned as `possible_uses`, apart from `used_by`: they are mentions, not proven uses.
- The definition, and lines inside something that `used_by` already has, are left out.
- A `note` says when no use was found, that this is no proof; when the name is in more places than were looked at; and when the text could not be searched. The graph's own answer arrives in every case.
- The search is bounded to 3 seconds and 400 mentions, and at most 20 places are listed.
- The files of `possible_uses` don't count as files the graph pointed to ([ADR 0173](0173-graph-usage-counts.md)): a plain search finds them too, so they are not the graph's doing.

## Limits

- The index has where a thing starts and not where it ends. A mention after a known user, in code the index has no name for, is taken for part of that user and left out.
- Mentions in comments and documents are listed too.
- A use that never writes the name, such as one through a macro or a string put together at run time, is still missed.
- A search that takes too long is no longer waited for, but runs to its end.

## Rejected alternatives

- **Adding the mentions to `used_by`.** It would mix proven links with guesses.
- **Resolving types.** That is a language server's work, for each language.
- **Only a warning in the tool's description.** The agent would have to search each time, which is what the graph is to spare it.
