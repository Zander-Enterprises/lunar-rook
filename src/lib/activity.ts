// What a chat is doing right now, in a few words, from what the app
// already knows. The model isn't asked and spends nothing on it.

import type { CoderRow } from './coder.svelte';

export type Activity = {
	text: string;
	/** The command or file it is about, when there is one. */
	detail: string;
	/** Start (ms), for the running time; `null` when unknown. */
	since: number | null;
	/** Nothing moves until the user answers. */
	waiting: boolean;
};

export type BackgroundAgent = { toolCallId: string; folder: string; rows: readonly CoderRow[] };

/** A session of its own that this chat started. */
export type NestedSession = { toolCallId: string; name: string; waiting: boolean };

export type ChatState = {
	rows: readonly CoderRow[];
	busy: boolean;
	awaitingInput: boolean;
	agents: readonly BackgroundAgent[];
	sessions: readonly NestedSession[];
	/** Commands left running in the background. */
	commands: readonly string[];
};

/** `null` when the chat is idle. */
export function describeActivity(chat: ChatState): Activity | null {
	if (chat.awaitingInput) {
		return { text: 'Waiting for your answer', detail: '', since: null, waiting: true };
	}
	if (chat.busy) {
		const asked = chat.rows.findLast((row) => row.kind === 'user' && !row.queued);
		const since = asked?.kind === 'user' ? asked.createdAt : 0;
		return { ...currentStep(chat.rows), since: known(since), waiting: false };
	}
	const [session] = chat.sessions;
	if (session !== undefined) {
		return describeSessions(chat, session);
	}
	const [agent] = chat.agents;
	if (agent !== undefined) {
		return { ...describeAgents(chat.agents, agent), since: startOf(chat.rows, agent.toolCallId), waiting: false };
	}
	const [command] = chat.commands;
	if (command !== undefined) {
		const more = chat.commands.length - 1;
		const text = more > 0 ? `${more + 1} commands running in the background` : 'Command running in the background';
		return { text, detail: more > 0 ? '' : command, since: null, waiting: false };
	}
	return null;
}

/** The chat waits when one of its sessions does: they ask in their own chat,
 *  where the user isn't looking. */
function describeSessions(chat: ChatState, first: NestedSession): Activity {
	const waiting = chat.sessions.filter((session) => session.waiting);
	const [asking] = waiting;
	if (asking !== undefined) {
		const text = waiting.length > 1 ? `${waiting.length} sessions need your answer` : 'Session needs your answer';
		return { text, detail: waiting.map((session) => session.name).join(', '), since: null, waiting: true };
	}
	const text = chat.sessions.length > 1 ? `${chat.sessions.length} sessions working` : 'Session working';
	const detail = chat.sessions.map((session) => session.name).join(', ');
	return { text, detail, since: startOf(chat.rows, first.toolCallId), waiting: false };
}

function describeAgents(agents: readonly BackgroundAgent[], first: BackgroundAgent): { text: string; detail: string } {
	if (agents.length > 1) {
		return { text: `${agents.length} sub-agents working in the background`, detail: '' };
	}
	const step = currentStep(first.rows);
	const text = `Sub-agent working in ${first.folder}`;
	return { text, detail: [step.text, step.detail].filter((part) => part !== '').join(': ') };
}

/** The tool that is running, else whether the model writes or thinks. */
function currentStep(rows: readonly CoderRow[]): { text: string; detail: string } {
	const tool = rows.findLast((row) => row.kind === 'tool' && !row.hasResult && row.name !== 'ask_user');
	if (tool?.kind === 'tool') {
		return describeTool(tool.name, tool.args);
	}
	const last = rows.at(-1);
	const isWriting = last?.kind === 'assistant' && last.text !== '';
	return { text: isWriting ? 'Writing' : 'Thinking', detail: '' };
}

function describeTool(name: string, args: unknown): { text: string; detail: string } {
	const given = (key: string): string => {
		const value: unknown = typeof args === 'object' && args !== null ? Reflect.get(args, key) : undefined;
		return typeof value === 'string' ? (value.trim().split('\n')[0] ?? '') : '';
	};
	switch (name) {
		case 'bash':
			return { text: 'Running a command', detail: given('cmd') };
		case 'read_file':
			return { text: 'Reading', detail: given('path') };
		case 'list_dir':
			return { text: 'Looking in', detail: given('path') };
		case 'write_file':
		case 'edit_file':
			return { text: 'Editing', detail: given('path') };
		case 'grep':
			return { text: 'Searching', detail: given('pattern') };
		case 'web_search':
			return { text: 'Searching the web', detail: given('query') };
		case 'task':
			return { text: 'Working with a sub-agent', detail: '' };
		default:
			return { text: `Using ${name}`, detail: '' };
	}
}

function startOf(rows: readonly CoderRow[], toolCallId: string): number | null {
	const row = rows.find((candidate) => candidate.kind === 'tool' && candidate.id === toolCallId);
	return row?.kind === 'tool' ? known(row.startedAt) : null;
}

/** A reopened chat may not know when something started. */
function known(at: number): number | null {
	return at > 0 ? at : null;
}

/** `8s`, `2m 05s`, `1h 04m`. */
export function runningTime(since: number, now: number): string {
	const seconds = Math.max(0, Math.floor((now - since) / 1000));
	const pad = (n: number): string => String(n).padStart(2, '0');
	if (seconds < 60) {
		return `${seconds}s`;
	}
	const minutes = Math.floor(seconds / 60);
	return minutes < 60 ? `${minutes}m ${pad(seconds % 60)}s` : `${Math.floor(minutes / 60)}h ${pad(minutes % 60)}m`;
}
