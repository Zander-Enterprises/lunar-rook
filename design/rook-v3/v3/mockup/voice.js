// Simulated local dictation: writes a fixed sentence into the composer draft. No audio, permission or model.
const voice = {
	state: 'idle',
	permission: 'ask',
	simulate: false,
	generation: 0,
	timers: [],
	records: {},
	failNext: false,
};
// [finalized words, revisable tail]. Finalized words only ever grow.
const VOICE_FRAMES = [
	['', 'check'],
	['', 'check the zero'],
	['', 'check the zero reading gates'],
	['Check the zero reading case', ' before'],
	['Check the zero reading case', ' before changing the calculation'],
	['Check the zero reading case before changing the calibration.', ''],
];
const voiceRecord = () => voice.records[S.selectedSession];
const voiceActive = () => ['starting', 'listening', 'stopping'].includes(voice.state);
// oxlint-disable-next-line no-unused-vars -- called from script.js
const composerVisible = () => S.view === 'chat' || (S.view === 'editor' && S.coder && S.coderTab === 'chat');

// Shift ranges across an edit of [from, to) into `length` characters. Text typed inside a range is the user's.
function adjustRanges(ranges, from, to, length) {
	const delta = length - (to - from);
	return ranges.flatMap(([start, end]) => {
		if (end <= from) {
			return [[start, end]];
		}
		if (start >= to) {
			return [[start + delta, end + delta]];
		}
		const kept = [];
		if (start < from) {
			kept.push([start, from]);
		}
		if (end > to) {
			kept.push([from + length, end + delta]);
		}
		return kept;
	});
}
function findEdit(before, after, caret) {
	const limit = Math.min(before.length, after.length);
	let suffix = 0,
		prefix = 0;
	while (suffix < Math.min(limit, after.length - caret) && before.at(-1 - suffix) === after.at(-1 - suffix)) {
		suffix++;
	}
	while (prefix < limit - suffix && before[prefix] === after[prefix]) {
		prefix++;
	}
	return [prefix, before.length - suffix, after.length - suffix - prefix];
}
// Fold the user's own edits into what dictation still owns.
function voiceSync(caret = S.draft.length) {
	const record = voiceRecord();
	if (!record || record.text === S.draft) {
		return;
	}
	const [from, to, length] = findEdit(record.text, S.draft, caret);
	if (record.tail) {
		const [start, end] = record.tail;
		if (from < end && to > start) {
			finalizeDictation();
		} else if (to <= start) {
			record.tail = [start + length - (to - from), end + length - (to - from)];
		}
	}
	record.owned = adjustRanges(record.owned, from, to, length);
	record.text = S.draft;
	if (!record.owned.length && !voiceActive()) {
		delete voice.records[S.selectedSession];
		voice.state = 'idle';
	}
}
function replaceOwned(record, from, to, words, trail = '') {
	const box = $('#composer'),
		text = words + trail,
		delta = text.length - (to - from);
	const map = (at) => (at > to ? at + delta : at === to ? from + words.length : Math.min(at, from + text.length));
	const selection = box && [map(box.selectionStart), map(box.selectionEnd)];
	S.draft = S.draft.slice(0, from) + text + S.draft.slice(to);
	record.owned = [...adjustRanges(record.owned, from, to, text.length), [from, from + text.length]].toSorted(
		(a, b) => a[0] - b[0],
	);
	record.text = S.draft;
	if (!box) {
		return;
	}
	box.value = S.draft;
	box.setSelectionRange(...selection);
}
function voiceFrame([finalWords, partial]) {
	voiceSync($('#composer')?.selectionStart);
	const record = voiceRecord();
	if (!record?.tail) {
		return;
	}
	const [start, end] = record.tail,
		first = !record.started;
	const lead = first && start && !/\s/.test(S.draft[start - 1]) ? ' ' : '';
	const trail = first && S.draft[end] && !/[\s.,;:!?]/.test(S.draft[end]) ? ' ' : '';
	const added = finalWords.slice(record.finalLength);
	replaceOwned(record, start, end, lead + added + partial, trail);
	const tailStart = start + lead.length + added.length;
	Object.assign(record, {
		started: true,
		finalLength: finalWords.length,
		tail: [tailStart, tailStart + partial.length],
	});
	renderVoice();
}
function voiceLater(run, delay) {
	const generation = voice.generation;
	voice.timers.push(
		setTimeout(() => {
			if (generation === voice.generation) {
				run();
			}
		}, delay),
	);
}
function voiceHalt() {
	voice.generation++;
	voice.timers.forEach(clearTimeout);
	voice.timers = [];
}
function startDictation() {
	voiceHalt();
	voiceSync();
	const box = $('#composer'),
		anchor = box ? box.selectionEnd : S.draft.length;
	voice.records[S.selectedSession] = {
		owned: [],
		tail: [anchor, anchor],
		text: S.draft,
		finalLength: 0,
		started: false,
	};
	voice.state = 'starting';
	renderVoice();
	voiceLater(() => {
		voice.state = 'listening';
		renderVoice();
		VOICE_FRAMES.forEach((frame, i) =>
			voiceLater(
				() => {
					if (voice.failNext && i === 3) {
						return failDictation();
					}
					voiceFrame(frame);
				},
				500 + i * 700,
			),
		);
	}, 500);
}
function settleDictation(state) {
	const record = voiceRecord();
	voice.state = state;
	if (record) {
		record.tail = null;
	}
	if (record && !record.owned.length) {
		delete voice.records[S.selectedSession];
		if (state === 'done') {
			voice.state = 'idle';
		}
	}
}
function finalizeDictation() {
	if (!voiceActive()) {
		return;
	}
	voiceHalt();
	settleDictation('done');
	renderVoice();
}
function stopDictation() {
	if (voice.state === 'starting') {
		return finalizeDictation();
	}
	if (voice.state !== 'listening') {
		return;
	}
	voiceHalt();
	voice.state = 'stopping';
	renderVoice();
	voiceLater(() => {
		settleDictation('done');
		renderVoice();
	}, 600);
}
function failDictation() {
	voiceHalt();
	voice.failNext = false;
	settleDictation('error');
	renderVoice();
}
// Cancel and Undo remove only what dictation still owns, newest position first.
function removeDictation() {
	voiceHalt();
	voiceSync($('#composer')?.selectionStart);
	const record = voiceRecord();
	if (record) {
		record.owned.toReversed().forEach(([start, end]) => {
			S.draft = S.draft.slice(0, start) + S.draft.slice(end);
		});
	}
	delete voice.records[S.selectedSession];
	voice.state = 'idle';
	if ($('#composer')) {
		$('#composer').value = S.draft;
		$('#composer').focus();
	}
	renderVoice();
}
function micClick() {
	if (voiceActive()) {
		return stopDictation();
	}
	voice.state = !voice.simulate
		? 'model'
		: voice.permission === 'ask'
			? 'permission'
			: voice.permission === 'denied'
				? 'denied'
				: voice.state;
	if (voice.simulate && voice.permission === 'granted') {
		return startDictation();
	}
	renderVoice();
}
function reviewDictation() {
	const record = voiceRecord(),
		box = $('#composer');
	if (!record || !box) {
		return;
	}
	box.focus();
	box.setSelectionRange(record.owned[0][0], record.owned.at(-1)[1]);
}
function voiceStripMarkup() {
	const settings = btn('Voice settings', 'settings:voice', '', 'outline'),
		cancel = btn('Cancel', 'voice-cancel', '', 'outline');
	const undo = voiceRecord() ? btn('Undo dictation', 'voice-cancel', 'undo', 'outline') : '';
	const states = {
		model: [
			'No local transcription model connected.',
			settings + btn('Preview simulation', 'voice-simulate', 'play', 'outline') + btn('Cancel', 'voice-dismiss'),
		],
		permission: [
			'Microphone access required. The preview asks for nothing.',
			btn('Simulate permission', 'voice-permit', 'mic', 'outline') + btn('Cancel', 'voice-dismiss'),
		],
		denied: [
			'Microphone access denied (simulated). Your text is kept.',
			btn('Retry', 'voice-retry', 'refresh', 'outline') + settings + btn('Cancel', 'voice-dismiss'),
		],
		starting: ['Starting dictation — simulated', cancel],
		listening: [
			'Live · Listening — simulated local dictation',
			btn('Stop dictation', 'voice-stop', 'stop', 'outline') + cancel,
		],
		stopping: ['Finishing transcription — simulated', cancel],
		done: [
			'Dictation stopped — simulated. Edit and send when ready.',
			undo + btn('Review', 'voice-review', 'eye') + ib('Dismiss dictation status', 'voice-dismiss', 'close'),
		],
		error: [
			'Unverified transcription: simulated error. Words so far are kept.',
			btn('Retry', 'voice-retry', 'refresh', 'outline') +
				settings +
				undo +
				ib('Dismiss dictation status', 'voice-dismiss', 'close'),
		],
	};
	if (!states[voice.state]) {
		return '';
	}
	return `<span class="voice-text">${states[voice.state][0]}</span><span class="row wrap">${states[voice.state][1]}</span>`;
}
// Draw the draft behind the textarea so the revisable tail can be styled.
function renderMirror() {
	const box = $('#composer'),
		mirror = $('#composer-mirror'),
		tail = voiceRecord()?.tail;
	if (!box || !mirror) {
		return;
	}
	const show = !!tail && tail[1] > tail[0];
	box.classList.toggle('mirrored', show);
	mirror.hidden = !show;
	if (!show) {
		return;
	}
	mirror.innerHTML =
		escapeHtml(S.draft.slice(0, tail[0])) +
		`<span class="tail">${escapeHtml(S.draft.slice(...tail))}</span>` +
		escapeHtml(S.draft.slice(tail[1])) +
		'\n';
	mirror.scrollTop = box.scrollTop;
}
function renderVoice() {
	const strip = $('#voice-strip');
	if (!strip) {
		return;
	}
	const markup = voiceStripMarkup();
	if (strip.dataset.state !== voice.state + !!voiceRecord()) {
		strip.innerHTML = markup;
		strip.dataset.state = voice.state + !!voiceRecord();
	}
	strip.hidden = !markup;
	const mic = $('[data-action="mic"]');
	mic?.setAttribute('aria-pressed', voiceActive());
	$$('[data-send]').forEach((button) => {
		button.disabled = voiceActive();
		button.title = voiceActive() ? 'Stop dictation before sending' : '';
	});
	const hint = $('.composer-model .hint');
	if (hint) {
		hint.textContent = voiceActive() ? 'Stop dictation before sending' : 'Enter to send';
	}
	renderMirror();
}
// A session keeps its own draft; speech never follows the user to another one.
// oxlint-disable-next-line no-unused-vars -- called from script.js
function switchSession(name) {
	finalizeDictation();
	S.drafts[S.selectedSession] = S.draft;
	S.selectedSession = name;
	S.draft = S.drafts[name] || '';
	voice.state = voiceRecord() ? 'done' : 'idle';
}
Object.assign(handlers, {
	mic: micClick,
	'voice-stop': stopDictation,
	'voice-cancel': removeDictation,
	'voice-review': reviewDictation,
	'voice-dismiss': () => {
		voice.state = 'idle';
		renderVoice();
	},
	'voice-simulate': () => {
		voice.simulate = true;
		micClick();
	},
	'voice-retry': () => {
		if (voice.permission === 'denied') {
			voice.permission = 'ask';
		}
		voice.simulate = true;
		micClick();
	},
	'voice-permit': (from) => {
		voice.permission = 'granted';
		if (from === 'settings') {
			return renderSettings();
		}
		startDictation();
	},
	'voice-preview': () => {
		if (dirtyKeys().length) {
			cfg.message = 'Apply or reset your changes before previewing dictation.';
			return renderSettings();
		}
		closeDialog();
		Object.assign(voice, { simulate: true, permission: 'granted' });
		S.view = 'editor';
		S.coder = true;
		S.coderTab = 'chat';
		renderAll();
		$('#composer').focus();
		$('#composer').setSelectionRange(S.draft.length, S.draft.length);
		startDictation();
	},
});
document.addEventListener(
	'scroll',
	(e) => {
		if (e.target.id === 'composer') {
			renderMirror();
		}
	},
	true,
);
