# ADR 0176: Measure the code graph by asking the same questions without it

## Context

The counts of [ADR 0173](0173-graph-usage-counts.md) say how often agents use the code graph, not what that saves: nobody sees the same chat without it. The owner wants to know, and wants the graph always on.

## Decision

- `scripts/measure-graph/run.mjs` asks ten fixed questions about this repository, each three times with the graph and three times without, and reports tokens, time, files read and correct answers with their spread.
- Each run is a new chat in Rook without a window, in its own copy of the project at a fixed commit. The app's data is apart from the user's. Both sides wait for the index first.
- The answers were found by hand before any run. An answer is a list, and is correct only when it has all of them and nothing else.
- Some questions are ones the graph is bad at: a call through a variable, two functions of one name, plain text, a call by the text of a name.
- `ROOK_MEASURE_WITHOUT_GRAPH=1` hides the tool and what the chat is told of it. It is for this script only and no setting shows it.
- It uses the owner's plan, so it says how many runs it will make and starts only on that number typed back.
- A run that fails is reported and not dropped. The report says plainly when the graph doesn't help, and claims a saving only when four in five of the questions compared had one, and no more questions used more of all tokens than used fewer. The first counts tokens without cache reads, and medians within 1% are the same. The report also says in how many questions all tokens, cache reads included, were fewer.

## Limits

- Ten questions about where things are and what uses them, on one repository. They say nothing of writing code.
- The user's own Claude Code settings and rules apply to both sides.
- Searches and reads made with shell commands are not in the counts of files read and searches. The report has the number of shell commands beside them, without those of sub-agents.
- Claude Code's variables of the chat that started the command are kept from the runs, so that an agent and a terminal measure the same.
- Claude Code keeps the transcripts of these chats among the user's own.

## Rejected alternatives

- **Turning the graph off in some real chats.** The owner wants it always on.
- **Letting a model judge the answers.** It would add its own mistakes and cost.
- **Asking Claude Code directly, without Rook.** It would measure other instructions and another tool list than users have.
