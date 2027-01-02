import { afterEach, describe, expect, it, vi } from 'vitest';

import { CoderPanelState, renderPromptWithAttachments, type TerminalAttachment } from './coder.svelte';
import { ipc } from './ipc';
import type {
	CoderEvent,
	CoderEventEnvelope,
	CoderModelSettings,
	CoderProviderConfig,
	CoderSessionSummary,
	CoderStatus,
} from './protocol';
import { extractReplyQuotes, stripBackendContext } from './replyQuotes';
import * as transport from './transport';

const PARENT = '/repo';
const WORKTREE = '/repo/.worktrees/agent-abc';

function summary(id: string, worktreeRoot: string | null): CoderSessionSummary {
	return {
		id,
		title: id,
		created_at_ms: 0,
		updated_at_ms: 0,
		worktree_root: worktreeRoot,
	};
}

describe('worker permission cards in the coordinator (ADR 0163)', () => {
	/** A chat on screen with one worker of its own, in another folder. */
	async function chatWithWorker() {
		let deliver = (_: CoderEventEnvelope): void => {};
		vi.spyOn(transport, 'subscribe').mockImplementation((channel, handler) => {
			if (channel === 'coder:event') {
				deliver = (envelope) => void Reflect.apply(handler, undefined, [envelope]);
			}
			return Promise.resolve(() => {});
		});
		const coder = new CoderPanelState();
		await coder.wireRuntime();
		coder.setActiveFolder(PARENT, PARENT);
		coder.current.visibleSessionId = 'manager';
		const send = (folder: string, session_id: string, event: CoderEvent) => deliver({ folder, session_id, event });
		send(PARENT, 'manager', {
			kind: 'subagent_spawned',
			tool_call_id: 'spawn',
			subagent_id: 'worker',
			target_folder: '/other',
			mode: 'agent',
			worker: true,
		});
		const worker = coder.sessionStateFor('/other', 'worker');
		worker.busy = true;
		const ask = (id: string) =>
			send('/other', 'worker', { kind: 'tool_call', id, name: 'ask_user', args: { questions: [] } });
		const settle = (id: string) =>
			send('/other', 'worker', {
				kind: 'tool_result',
				id,
				result: { status: 'answered', answers: [] },
				is_error: false,
			});
		const cancel = (id: string) =>
			send('/other', 'worker', { kind: 'tool_result', id, result: { status: 'skipped' }, is_error: false });
		const stop = () => send('/other', 'worker', { kind: 'aborted' });
		const finish = () => send('/other', 'worker', { kind: 'turn_complete' });
		const fail = () => send('/other', 'worker', { kind: 'error', message: 'limit' });
		/** A sub-agent in the background, and a tool of the turn's own still running. */
		const runSubagentBeside = () => {
			send('/other', 'worker', {
				kind: 'subagent_spawned',
				tool_call_id: 'task',
				subagent_id: 'sub',
				target_folder: '/other',
				mode: 'agent',
				worker: false,
			});
			send('/other', 'worker', { kind: 'tool_call', id: 'run', name: 'bash', args: {} });
			return () => worker.rows.find((row) => row.id === 'run');
		};
		return { coder, worker, ask, settle, cancel, stop, finish, fail, runSubagentBeside };
	}

	const cardIds = (coder: CoderPanelState) => coder.workerPermissions.map((request) => request.card.id);

	it('shows them until each is answered', async () => {
		const { coder, worker, ask, settle } = await chatWithWorker();
		ask('host-command:1');
		ask('host-command:2');
		expect(cardIds(coder)).toEqual(['host-command:1', 'host-command:2']);
		expect(coder.workerPermissions[0]?.worker.id).toBe('worker');

		settle('host-command:1');
		expect(cardIds(coder)).toEqual(['host-command:2']);
		expect(worker.awaitingInput).toBe(true);

		settle('host-command:2');
		expect(cardIds(coder)).toEqual([]);
		expect(worker.awaitingInput).toBe(false);
	});

	it("leaves out a worker's plain questions, which the coordinator may answer", async () => {
		const { coder, ask } = await chatWithWorker();
		ask('call-1');
		expect(cardIds(coder)).toEqual([]);
	});

	it('shows nothing in a chat that did not start the worker', async () => {
		const { coder, ask } = await chatWithWorker();
		ask('host-command:1');
		coder.current.visibleSessionId = 'another-chat';
		expect(cardIds(coder)).toEqual([]);
	});

	it('includes a worker that was attached rather than spawned', async () => {
		const { coder, ask } = await chatWithWorker();
		coder.bucketFor('/other').sessions = [{ ...summary('worker', WORKTREE), orchestrator_session_id: 'adopter' }];
		coder.current.visibleSessionId = 'adopter';
		ask('host-command:1');
		expect(coder.workerPermissions[0]?.worker).toEqual({ id: 'worker', folder: WORKTREE });
	});

	it("keeps a background sub-agent's card when the worker's turn ends", async () => {
		const { coder, worker, ask, settle, finish, fail } = await chatWithWorker();
		ask('host-command:1');
		finish();
		expect(cardIds(coder)).toEqual(['host-command:1']);
		fail();
		expect(cardIds(coder)).toEqual(['host-command:1']);
		settle('host-command:1');
		expect(worker.awaitingInput).toBe(false);
	});

	it("does not keep a plain question past the worker's turn", async () => {
		const { worker, ask, finish } = await chatWithWorker();
		ask('call-1');
		finish();
		expect(worker.awaitingInput).toBe(false);
	});

	it("keeps a background sub-agent's card when only the worker's turn is stopped", async () => {
		const { coder, worker, ask, settle, stop, runSubagentBeside } = await chatWithWorker();
		const tool = runSubagentBeside();
		ask('host-command:sub');
		stop();

		expect(tool()).toMatchObject({ hasResult: true, isError: true });
		expect(cardIds(coder)).toEqual(['host-command:sub']);
		expect(worker.rows.find((row) => row.id === 'host-command:sub')).toMatchObject({ hasResult: false });
		expect(worker.awaitingInput).toBe(true);
		expect(coder.isSessionAwaitingInputAnywhere('worker')).toBe(true);

		settle('host-command:sub');
		expect(cardIds(coder)).toEqual([]);
		expect(worker.awaitingInput).toBe(false);
	});

	it('answers one card once, and leaves the other open', async () => {
		const { coder, worker, ask, settle, stop } = await chatWithWorker();
		ask('host-command:1');
		ask('host-command:2');
		stop();
		settle('host-command:1');

		expect(cardIds(coder)).toEqual(['host-command:2']);
		expect(worker.rows.find((row) => row.id === 'host-command:1')).toMatchObject({
			hasResult: true,
			result: { status: 'answered' },
		});
		expect(worker.rows.filter((row) => row.id === 'host-command:1')).toHaveLength(1);
		expect(worker.awaitingInput).toBe(true);
	});

	it('drops a card whose own turn was stopped', async () => {
		const { coder, worker, ask, cancel, stop } = await chatWithWorker();
		ask('host-command:1');
		// The backend settles a cancelled card before it reports the stop.
		cancel('host-command:1');
		stop();

		expect(cardIds(coder)).toEqual([]);
		expect(worker.awaitingInput).toBe(false);
		expect(worker.rows.find((row) => row.id === 'host-command:1')).toMatchObject({
			hasResult: true,
			result: { status: 'skipped' },
		});
	});

	it('does not keep a plain question past a stopped turn', async () => {
		const { worker, ask, stop } = await chatWithWorker();
		ask('call-1');
		stop();
		expect(worker.awaitingInput).toBe(false);
		expect(worker.rows.find((row) => row.id === 'call-1')).toMatchObject({ result: { aborted: true } });
	});
});

describe('folder-bar agent-status rollups (ADR 0028)', () => {
	it('keeps a worktree session off the parent row and on the worktree row', () => {
		const coder = new CoderPanelState();
		const bucket = coder.bucketFor(PARENT);
		bucket.sessions = [summary('wt-session', WORKTREE)];

		const session = coder.sessionStateFor(PARENT, 'wt-session');
		session.busy = true;
		session.awaitingInput = true;
		session.attentionPending = true;

		expect(coder.busyForFolder(PARENT)).toBe(false);
		expect(coder.awaitingInputForFolder(PARENT)).toBe(false);
		expect(coder.attentionPendingForFolder(PARENT)).toBe(false);

		expect(coder.busyForWorktree(PARENT, WORKTREE)).toBe(true);
		expect(coder.awaitingInputForWorktree(PARENT, WORKTREE)).toBe(true);
		expect(coder.attentionPendingForWorktree(PARENT, WORKTREE)).toBe(true);
	});

	it('shows a session whose worktree was removed on the parent row', () => {
		const coder = new CoderPanelState();
		const bucket = coder.bucketFor(PARENT);
		bucket.sessions = [summary('wt-session', WORKTREE)];
		coder.sessionStateFor(PARENT, 'wt-session').busy = true;

		expect(coder.busyForFolder(PARENT, new Set([WORKTREE]))).toBe(false);
		expect(coder.busyForFolder(PARENT, new Set())).toBe(true);
	});

	it('shows parent-rooted sessions on the parent row only', () => {
		const coder = new CoderPanelState();
		const bucket = coder.bucketFor(PARENT);
		bucket.sessions = [summary('main-session', null)];

		const session = coder.sessionStateFor(PARENT, 'main-session');
		session.busy = true;
		session.awaitingInput = true;
		session.attentionPending = true;

		expect(coder.busyForFolder(PARENT)).toBe(true);
		expect(coder.awaitingInputForFolder(PARENT)).toBe(true);
		expect(coder.attentionPendingForFolder(PARENT)).toBe(true);

		expect(coder.busyForWorktree(PARENT, WORKTREE)).toBe(false);
		expect(coder.awaitingInputForWorktree(PARENT, WORKTREE)).toBe(false);
		expect(coder.attentionPendingForWorktree(PARENT, WORKTREE)).toBe(false);
	});

	it('shows both glyphs when both contexts have sessions in the same state', () => {
		const coder = new CoderPanelState();
		const bucket = coder.bucketFor(PARENT);
		bucket.sessions = [summary('main-session', null), summary('wt-session', WORKTREE)];

		coder.sessionStateFor(PARENT, 'main-session').busy = true;
		coder.sessionStateFor(PARENT, 'wt-session').busy = true;

		expect(coder.busyForFolder(PARENT)).toBe(true);
		expect(coder.busyForWorktree(PARENT, WORKTREE)).toBe(true);
	});

	it('falls back to activeSession when the sessions list has not loaded', () => {
		const coder = new CoderPanelState();
		const session = coder.sessionStateFor(PARENT, 'wt-session');
		session.activeSession = summary('wt-session', WORKTREE);
		session.busy = true;

		expect(coder.busyForFolder(PARENT)).toBe(false);
		expect(coder.busyForWorktree(PARENT, WORKTREE)).toBe(true);
	});

	it("switching to the parent doesn't clear a worktree session's finished marker", () => {
		const coder = new CoderPanelState();
		const bucket = coder.bucketFor(PARENT);
		bucket.sessions = [summary('main-session', null), summary('wt-session', WORKTREE)];
		bucket.visibleSessionId = 'wt-session';
		bucket.view = 'session';
		coder.sessionStateFor(PARENT, 'wt-session').attentionPending = true;

		coder.setActiveFolder(PARENT, PARENT);
		expect(coder.attentionPendingForWorktree(PARENT, WORKTREE)).toBe(true);

		coder.setActiveFolder(PARENT, WORKTREE);
		expect(coder.attentionPendingForWorktree(PARENT, WORKTREE)).toBe(false);
	});

	it('stays lit while a background sub-agent runs after the turn ended (ADR 0091)', () => {
		const coder = new CoderPanelState();
		coder.bucketFor(PARENT).sessions = [summary('main-session', null)];
		const session = coder.sessionStateFor(PARENT, 'main-session');
		const sub = {
			id: 'sub-1',
			toolCallId: 'call-1',
			targetFolder: PARENT,
			mode: 'research' as const,
			status: 'running' as const,
			resultPreview: null,
			tokensUsedEstimate: 0,
			subSessionId: null,
			worktreeRoot: null,
			worker: false,
			detached: true,
		};
		session.subagentSummaries = new Map([['call-1', sub]]);

		expect(coder.busyForFolder(PARENT)).toBe(true);
		expect(coder.bucketFor(PARENT).isSessionRunning('main-session')).toBe(true);

		session.subagentSummaries = new Map([['call-1', { ...sub, status: 'done' as const }]]);
		expect(coder.busyForFolder(PARENT)).toBe(false);

		session.subagentSummaries = new Map([['call-1', { ...sub, worker: true }]]);
		expect(coder.busyForFolder(PARENT)).toBe(false);
	});
});

function terminalAttachment(overrides: Partial<TerminalAttachment> = {}): TerminalAttachment {
	return {
		kind: 'terminal',
		id: 'att-1',
		token: '@terminal:moon-ide',
		text: 'error: address already in use',
		label: 'moon-ide',
		lineCount: 1,
		terminalId: 'stream-abc',
		...overrides,
	};
}

describe('terminal attachments carry their source terminal (ADR 0048)', () => {
	it('names the terminal so the model can re-read it with read_terminal', () => {
		const out = renderPromptWithAttachments('why?', [], [terminalAttachment()]);
		expect(out).toContain('terminal_id="stream-abc"');
		expect(out).toContain('<terminal_output token="@terminal:moon-ide" label="moon-ide"');
	});

	it('omits the attribute rather than emitting an empty one when the terminal is unknown', () => {
		const out = renderPromptWithAttachments('why?', [], [terminalAttachment({ terminalId: null })]);
		expect(out).not.toContain('terminal_id');
		expect(out).toContain('<terminal_output token="@terminal:moon-ide" label="moon-ide">');
	});
});

describe('coordinatorBehind', () => {
	it('names the coordinator when only its workers run in a folder', () => {
		const coder = new CoderPanelState();
		coder.bucketFor('/coord').sessions = [{ ...summary('coord', null), title: 'Fleet' }];
		const coordinator = coder.sessionStateFor('/coord', 'coord');
		coordinator.subagentSummaries = new Map([
			[
				'call-1',
				{
					id: 'worker-1',
					toolCallId: 'call-1',
					targetFolder: PARENT,
					mode: 'agent',
					status: 'running',
					resultPreview: null,
					tokensUsedEstimate: 0,
					subSessionId: null,
					worktreeRoot: null,
					worker: true,
					detached: false,
				},
			],
		]);
		coder.sessionStateFor(PARENT, 'worker-1').busy = true;
		expect(coder.coordinatorBehind(PARENT, null, 'working')).toBe('Fleet');

		coder.sessionStateFor(PARENT, 'mine').busy = true;
		expect(coder.coordinatorBehind(PARENT, null, 'working')).toBeNull();
	});
});

describe('stripBackendContext', () => {
	const terminals = '<open_terminals>\n- `t1` — host shell in `/proj` (running)\n</open_terminals>';

	it('removes a context block that only held the terminal list', () => {
		expect(stripBackendContext(`fix it\n\n<context>\n${terminals}\n</context>`)).toBe('fix it');
		expect(stripBackendContext(`<context>\n${terminals}\n</context>`)).toBe('');
	});

	it('keeps the attachments the user added', () => {
		const selection = '<code_selection path="a.rs" lines="1">\nfn a() {}\n</code_selection>';
		expect(stripBackendContext(`why?\n\n<context>\n${selection}\n${terminals}\n</context>`)).toBe(
			`why?\n\n<context>\n${selection}\n</context>`,
		);
	});

	it('removes the time element too', () => {
		const time = '<time>2026-05-21 09:14 +02:00 (Thu), 2 days since the previous message</time>';
		expect(stripBackendContext(`back\n\n<context>\n${time}\n${terminals}\n</context>`)).toBe('back');
	});

	it('leaves other prompts alone', () => {
		expect(stripBackendContext('plain')).toBe('plain');
	});
});

describe('signedIn after a provider change (ADR 0134)', () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it('unlocks the panel once a non-Hugging-Face provider is saved', async () => {
		const settings: CoderModelSettings = {
			standard_model: '',
			cheap_model: '',
			bill_to: '',
			active_provider: 'local',
			providers: [],
			context_window_overrides: {},
			rotation: [],
			resolved_standard_model: '',
		};
		const status: CoderStatus = {
			signed_in: true,
			identity: null,
			busy: false,
			bash_target: null,
			force_host_override: false,
		};
		vi.spyOn(ipc.coder, 'setModelSettings').mockResolvedValue(undefined);
		vi.spyOn(ipc.coder, 'getModelSettings').mockResolvedValue(settings);
		vi.spyOn(ipc.coder, 'status').mockResolvedValue(status);
		const coder = new CoderPanelState();
		expect(coder.signedIn).toBe(false);

		await coder.saveModelSettings(settings);

		expect(coder.signedIn).toBe(true);
		expect(coder.identity).toBeNull();
	});
});

describe('turning a plan provider on', () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	/** A backend that keeps whatever is saved. */
	function backend(providers: CoderProviderConfig[]): () => CoderModelSettings {
		let settings: CoderModelSettings = {
			standard_model: '',
			cheap_model: '',
			bill_to: '',
			active_provider: null,
			providers,
			context_window_overrides: {},
			rotation: [],
			resolved_standard_model: '',
		};
		vi.spyOn(ipc.coder, 'getModelSettings').mockImplementation(() => Promise.resolve(settings));
		vi.spyOn(ipc.coder, 'setModelSettings').mockImplementation((next) => {
			settings = next;
			return Promise.resolve();
		});
		vi.spyOn(ipc.coder, 'saveProvider').mockImplementation((config) => {
			settings = { ...settings, providers: [...settings.providers, config] };
			return Promise.resolve();
		});
		vi.spyOn(ipc.coder, 'newProviderId').mockResolvedValue('new');
		vi.spyOn(ipc.coder, 'status').mockResolvedValue({
			signed_in: true,
			identity: null,
			busy: false,
			bash_target: null,
			force_host_override: false,
		});
		return () => settings;
	}

	it('adds Claude once and switches to it', async () => {
		const saved = backend([]);
		vi.spyOn(ipc.coder, 'probeProvider').mockResolvedValue({ model_count: 0, sample_model_ids: [] });
		const coder = new CoderPanelState();
		await coder.connectClaudePlan();
		await coder.connectClaudePlan();
		expect(saved().active_provider).toBe('new');
		expect(saved().providers.map((p) => p.kind)).toEqual(['claude_code']);
	});

	it('changes nothing when Claude Code is signed out', async () => {
		const saved = backend([]);
		vi.spyOn(ipc.coder, 'probeProvider').mockRejectedValue(new Error('sign in first'));
		await expect(new CoderPanelState().connectClaudePlan()).rejects.toThrow('sign in first');
		expect(saved().providers).toEqual([]);
	});

	it('gives a signed-in ChatGPT without a model its first one', async () => {
		const gpt: CoderProviderConfig = {
			id: 'gpt',
			label: 'ChatGPT',
			kind: 'chat_gpt',
			base_url: 'x',
			standard_model: '',
			cheap_model: '',
			has_api_key: true,
		};
		const saved = backend([gpt]);
		vi.spyOn(ipc.coder, 'listProviderModels').mockResolvedValue([
			{ id: 'gpt-a', owned_by: null },
			{ id: 'gpt-b', owned_by: null },
		]);
		await new CoderPanelState().activateProvider('gpt');
		expect(saved().active_provider).toBe('gpt');
		expect(saved().providers[0]?.standard_model).toBe('gpt-a');
	});
});

describe('comments on a reply', () => {
	const quote = { text: 'use </context> & retry', comment: 'why?' };
	const userRow = (text: string, queued = false) => ({
		kind: 'user' as const,
		id: 'u1',
		text,
		images: [],
		createdAt: 0,
		queued,
		fromCoordinator: false,
	});
	const sent = renderPromptWithAttachments('and then?', [], [], [quote]);

	afterEach(() => vi.restoreAllMocks());

	it('stays through draft edits and leaves the draft alone when removed', () => {
		const coder = new CoderPanelState();
		coder.draft = 'half typed';
		coder.addReplyQuote(quote);
		coder.addReplyQuote({ text: 'second', comment: '' });
		coder.syncAttachmentsToDraft('');
		expect(coder.attachments).toHaveLength(2);
		coder.removeAttachment(coder.attachments[0]?.id ?? '');
		expect(coder.attachments).toMatchObject([{ kind: 'reply', text: 'second' }]);
		expect(coder.draft).toBe('half typed');
	});

	it('sends every quote with the next message', async () => {
		const send = vi.spyOn(ipc.coder, 'send').mockResolvedValue();
		const coder = new CoderPanelState();
		coder.addReplyQuote(quote);
		coder.addReplyQuote({ text: 'second', comment: '' });
		await coder.send();
		expect(send).toHaveBeenCalledOnce();
		expect(extractReplyQuotes(send.mock.calls[0]?.[0] ?? '')).toEqual({
			prompt: '',
			quotes: [quote, { text: 'second', comment: '' }],
		});
		expect(coder.attachments).toEqual([]);
	});

	it('comes back as a chip on edit and resend', async () => {
		const coder = new CoderPanelState();
		coder.rows = [userRow(sent)];
		await coder.revertToMessage('u1', { resend: true });
		expect(coder.draft).toBe('and then?');
		expect(coder.attachments).toMatchObject([{ kind: 'reply', ...quote }]);
	});

	it('comes back as a chip when a queued message is edited', async () => {
		vi.spyOn(ipc.coder, 'unqueueSteer').mockResolvedValue({
			text: renderPromptWithAttachments('', [], [], [quote]),
		});
		const coder = new CoderPanelState();
		coder.rows = [userRow(sent, true)];
		coder.draft = 'new words';
		await coder.editQueuedSteer('u1');
		expect(coder.draft).toBe('new words');
		expect(coder.attachments).toMatchObject([{ kind: 'reply', ...quote }]);
	});

	it('joins the context block a restored draft already has', () => {
		const draft = 'see\n\n<context>\n<code_selection path="a" lines="1">\nx\n</code_selection>\n</context>';
		const payload = renderPromptWithAttachments(draft, [], [], [quote]);
		expect(payload.match(/<context>\n/g)).toHaveLength(1);
		expect(extractReplyQuotes(payload)).toEqual({ prompt: draft, quotes: [quote] });
	});
});

describe('setting sessions aside (ADR 0210)', () => {
	afterEach(() => vi.restoreAllMocks());

	function listed() {
		const coder = new CoderPanelState();
		coder.current.sessions = [summary('a', null), summary('b', null)];
		const marks = () => coder.current.sessions?.map((session) => Boolean(session.set_aside));
		return { coder, marks };
	}

	it('marks them at once and lets their finished marker go', async () => {
		const { coder, marks } = listed();
		const call = vi.spyOn(ipc.coder, 'setAside').mockResolvedValue(undefined);
		const cleared = vi.spyOn(coder.current, 'clearSessionAttention');
		const done = coder.setSessionsAside(['a']);
		expect(marks()).toEqual([true, false]);
		await done;
		expect(call).toHaveBeenCalledExactlyOnceWith(['a']);
		expect(cleared).toHaveBeenCalledExactlyOnceWith('a');
	});

	it('brings them back when that fails', async () => {
		const { coder, marks } = listed();
		vi.spyOn(ipc.coder, 'setAside').mockRejectedValue(new Error('closed'));
		vi.spyOn(ipc.coder, 'listSessions').mockRejectedValue(new Error('closed'));
		vi.spyOn(ipc.coder, 'runningSessions').mockResolvedValue([]);
		const cleared = vi.spyOn(coder.current, 'clearSessionAttention');
		await expect(coder.setSessionsAside(['a', 'b'])).rejects.toThrow('closed');
		expect(marks()).toEqual([false, false]);
		expect(cleared).not.toHaveBeenCalled();
	});
});
