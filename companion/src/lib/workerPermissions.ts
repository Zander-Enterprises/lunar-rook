// Permission cards of a chat's workers, shown and answered in that chat (ADR 0163).

/** Mirror of `WorkerPermission` in `crates/moon-protocol`. */
export type WorkerPermission = {
	folder: string;
	session_id: string;
	title: string;
	call_id: string;
	args: unknown;
	started_at_ms: number;
};

/** A card as shown, with everything an answer to it is sent by. */
export type WorkerCard = {
	workspace: string;
	ide: string;
	folder: string;
	sessionId: string;
	title: string;
	callId: string;
	questionId: string;
	question: string;
	options: { id: string; label: string }[];
};

/** One tapped option, or typed text. */
export type WorkerChoice = { option: string } | { text: string };

function record(value: unknown): Record<string, unknown> {
	// eslint-disable-next-line typescript-eslint/no-unsafe-type-assertion
	return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
}

function text(value: unknown): string {
	return typeof value === 'string' ? value : '';
}

/** A grant stays with the worker that asked, and the label says so. */
function forWorker(label: string): string {
	return label
		.replaceAll('this chat', "this worker's chat")
		.replace(/^Allow for this session:/, "Allow for this worker's session:");
}

/** The card to show, or null for one that isn't a single-question permission card. */
function workerCard(wire: WorkerPermission, workspace: string, ide: string): WorkerCard | null {
	const questions = record(wire.args)['questions'];
	if (!wire.call_id.startsWith('host-command:') || !Array.isArray(questions) || questions.length !== 1) {
		return null;
	}
	const question = record(questions[0]);
	const options = Array.isArray(question['options']) ? question['options'].map(record) : [];
	return {
		workspace,
		ide,
		folder: wire.folder,
		sessionId: wire.session_id,
		title: wire.title,
		callId: wire.call_id,
		questionId: text(question['id']),
		question: text(question['question']),
		options: options.map((option) => ({ id: text(option['id']), label: forWorker(text(option['label'])) })),
	};
}

export function workerCards(list: WorkerPermission[], workspace: string, ide: string): WorkerCard[] {
	return list.map((wire) => workerCard(wire, workspace, ide)).filter((card) => card !== null);
}

/** Whether a live event, from any session, can change which cards wait. */
export function touchesWorkerCards(event: { kind?: string; id?: unknown }): boolean {
	if (event.kind === 'session_list_changed') {
		return true;
	}
	if (event.kind !== 'tool_call' && event.kind !== 'tool_result') {
		return false;
	}
	return text(event.id).startsWith('host-command:');
}

/** `coder_respond_to_prompt` params: the card's own session and id, and only what was chosen. */
export function workerAnswer(card: WorkerCard, choice: WorkerChoice) {
	const answer = {
		question_id: card.questionId,
		selected: 'option' in choice ? [choice.option] : [],
		free_text: 'text' in choice ? choice.text : '',
	};
	return {
		folder: card.folder,
		session_id: card.sessionId,
		call_id: card.callId,
		response: { answers: [answer] },
	};
}
