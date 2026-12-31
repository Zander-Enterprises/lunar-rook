# ADR 0174: Show each chat an upper bound on what the code graph spared it

Supersedes one limit of [ADR 0173](0173-graph-usage-counts.md): the app now says what the graph can have saved, as an estimate. The Graph tab still doesn't.

## Context

The owner wants to see in the chat header whether the graph helps. The counts of ADR 0173 are per project and say only how often it is asked. What a chat would have read without the graph can't be observed.

## Decision

The header shows the chat's lookups, an exact count. Its card shows

    reading avoided = files named - what was read of them - the answers

in tokens, a quarter of the length in bytes:

- a file named by any number of answers counts once, at its size on the workspace host;
- what was read of it is what the reading tool returned, at most the whole file, also if the chat read it before an answer named it;
- a file whose size can't be told counts as empty.

It is worded "up to", or "none so far" when it isn't above zero, and says what it assumes. Sub-agents count for their chat. It is kept in memory with the names of ADR 0173, so it starts again when Rook does.

## Limits

- It is an upper bound on reading in full with the file tools, not a measurement: without the graph an agent may have searched, or read only a part.
- Reads made with shell commands are not seen, which makes it too high.
- It says nothing of time or of whether answers were right. Issue #39 measures all three by asking the same questions with and without the graph. Its result should replace the "in full" assumption.

## Rejected alternatives

- **A percentage or a time saved.** There is nothing to take a share of.
- **Counts only.** They don't answer the owner's question.
- **Turning the graph off in some real chats to compare.** The owner wants it always on.
