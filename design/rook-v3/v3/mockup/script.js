'use strict';
// This concept is deliberately self-contained: no requests, storage, tools or model calls.
const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];
const escapeHtml = (s) =>
	String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const paths = {
	code: 'm8 5-6 5 6 5m8-10 6 5-6 5m-3-12-2 14',
	chat: 'M4 3h16v13H9l-5 5V3Z',
	note: 'M5 2h10l4 4v16H5V2Zm9 0v5h5M8 11h8m-8 4h8m-8 4h5',
	inbox: 'M3 4h18v16H3V4Zm0 10h5l2 3h4l2-3h5',
	settings: 'M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1 1-3Zm3 6a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z',
	search: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm5 12 6 6',
	chevron: 'm9 5 7 7-7 7',
	down: 'm5 9 7 7 7-7',
	plus: 'M12 5v14M5 12h14',
	close: 'm6 6 12 12M6 18 18 6',
	branch: 'M6 3v14a3 3 0 1 0 0 .1M6 7h7a5 5 0 0 0 5-5m0 0a2 2 0 1 0 0 .1',
	folder: 'M3 5h7l2 3h9v12H3V5Z',
	file: 'M5 2h9l5 5v15H5V2Zm9 0v6h5',
	more: 'M5 12h.1M12 12h.1M19 12h.1',
	terminal: 'm4 6 5 6-5 6m9 0h7',
	host: 'M3 3h18v13H3V3Zm9 13v5m-5 0h10',
	cube: 'm12 2 10 5v10l-10 5-10-5V7l10-5Zm0 10 10-5M12 12 2 7m10 5v10',
	graph: 'M5 3h5v5H5V3Zm9 13h5v5h-5v-5ZM5 16h5v5H5v-5Zm2-8v8m3-10h6v10',
	sidebar: 'M3 3h18v18H3V3Zm6 0v18',
	panel: 'M3 3h18v18H3V3Zm12 0v18',
	split: 'M3 3h18v18H3V3Zm9 0v18',
	undo: 'M4 10a8 8 0 1 1 2 9M4 4v6h6',
	check: 'm5 12 4 4L19 6',
	clock: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm0 4v6l4 2',
	play: 'm7 4 13 8-13 8V4Z',
	stop: 'M6 6h12v12H6V6Z',
	eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Zm10-3a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z',
	ship: 'm4 13 7-8 9-2-2 9-8 7-1-5-5-1Zm10-5h.1M6 17l-3 4 4-2',
	mic: 'M9 4a3 3 0 0 1 6 0v8a3 3 0 0 1-6 0V4Zm-3 7v1a6 6 0 0 0 12 0v-1m-6 7v4m-4 0h8',
	edit: 'm4 15 12-12 5 5L9 20l-6 1 1-6Zm9-9 5 5',
	external: 'M14 3h7v7m0-7L11 13M10 3H3v18h18v-7',
	cloud: 'M6 18a5 5 0 0 1-1-10 7 7 0 0 1 13-1 5 5 0 0 1 0 11M9 15l3-3 3 3m-3-3v9',
	arrow: 'M12 4v16m-6-6 6 6 6-6',
	up: 'm5 15 7-7 7 7',
	sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm0-7v3m0 16v3M1 12h3m16 0h3M4 4l2 2m12 12 2 2M4 20l2-2M18 6l2-2',
	phone: 'M7 2h10v20H7V2Zm4 17h2',
	warning: 'm12 3 10 18H2L12 3Zm0 6v5m0 3v.1',
	copy: 'M8 8h13v13H8V8ZM4 16H2V2h14v2',
	refresh: 'M20 7A9 9 0 0 0 4 6L2 9m0-6v6h6m-4 8a9 9 0 0 0 16 1l2-3m0 6v-6h-6',
	bookmark: 'M6 3h12v19l-6-4-6 4V3Z',
	help: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM9 8a3 3 0 1 1 4 3v3m0 3v.1',
	link: 'm10 7 3-3a5 5 0 0 1 7 7l-3 3m-3 3-3 3a5 5 0 0 1-7-7l3-3m1 6 8-8',
	rook: 'M5 3h4v4h6V3h4v8l-3 3v5h3v3H5v-3h3v-5l-3-3V3Z',
};
function icon(n) {
	if (n === 'more') {
		return '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/></svg>';
	}
	return `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${paths[n] || paths.file}"/></svg>`;
}
function btn(label, actionId, ico = '', cls = '', extra = '') {
	return `<button type="button" data-action="${escapeHtml(actionId)}" class="${cls}" ${extra}>${ico ? icon(ico) : ''}${label}</button>`;
}
function ib(label, actionId, ico, extra = '') {
	return btn('', actionId, ico, 'icon', `title="${escapeHtml(label)}" aria-label="${escapeHtml(label)}" ${extra}`);
}
const handlers = {};
const S = {
	drafts: {},
	blankSession: false,
	newSessions: [],
	renamedSessions: {},
	renameTarget: null,
	background: false,
	view: 'editor',
	side: true,
	coder: true,
	sideTab: 'files',
	coderTab: 'chat',
	file: 'normalize.ts',
	tabs: ['normalize.ts', 'normalize.test.ts'],
	mode: 'source',
	unified: true,
	graph: false,
	split: false,
	review: false,
	viewed: false,
	comment: '',
	comments: [],
	whitespace: false,
	terminal: false,
	bottomTab: 'terminal',
	bottomTarget: 'container',
	running: true,
	stopped: false,
	completed: false,
	title: 'Preserve zero-value sensor readings',
	draft: '',
	attachments: ['normalize.ts:12–18'],
	model: 'Claude · balanced',
	shell: 'Auto',
	find: false,
	findTerm: '',
	findIndex: 0,
	plan: false,
	later: [],
	toolOpen: new Set(),
	transcriptScroll: null,
	extraMessages: [],
	theme: 'dark',
	note: 'Reading contract',
	noteEditing: false,
	noteDraft: '',
	noteBeside: false,
	sessionFilter: '',
	fileFilter: '',
	gitTab: 'changes',
	gitFilter: '',
	gitMessage: '',
	gitDescription: '',
	branch: 'fix/zero-readings',
	gitIncluded: new Set(['normalize.ts', 'normalize.test.ts', 'reading.ts']),
	gitCommitted: false,
	gitAmend: false,
	gitNewBranch: false,
	archiveOpen: false,
	archived: new Set(),
	deleted: new Set(),
	selectedSession: 'Preserve zero-value sensor readings',
	addedPorts: [],
	logCleared: false,
};
const files = ['normalize.ts', 'normalize.test.ts', 'reading.ts', 'README.md'];
const codeLines = [
	"import type { SensorReading } from './reading';",
	'',
	'/**',
	' * Normalize an incoming garden sensor reading.',
	' * Zero is a valid reading, not a missing value.',
	' */',
	'export function normalizeReading(',
	'  reading: SensorReading,',
	'): number | null {',
	'  const { value, calibration = 1 } = reading;',
	'',
	'  // Preserve zero; only null and undefined are absent.',
	'  if (value == null) {',
	'    return null;',
	'  }',
	'',
	'  const normalized = value * calibration;',
	'  return Number.isFinite(normalized)',
	'    ? normalized',
	'    : null;',
	'}',
	'',
	'export function formatReading(',
	'  value: number | null,',
	"  unit = '%',",
	'): string {',
	"  if (value === null) return 'No reading';",
	'  return `${value.toFixed(1)}${unit}`;',
	'}',
	'',
	'// Sensor packets are validated at the API boundary.',
	'// Keep normalization independent of display formatting.',
];
const testLines = [
	"import { describe, expect, it } from 'vitest';",
	"import { normalizeReading } from './normalize';",
	'',
	"describe('normalizeReading', () => {",
	"  it('preserves a zero reading', () => {",
	'    const reading = { value: 0 };',
	'    expect(normalizeReading(reading)).toBe(0);',
	'  });',
	'',
	"  it('treats null as missing', () => {",
	'    expect(normalizeReading({ value: null }))',
	'      .toBeNull();',
	'  });',
	'',
	"  it('treats undefined as missing', () => {",
	'    expect(normalizeReading({ value: undefined }))',
	'      .toBeNull();',
	'  });',
	'',
	"  it('applies calibration to valid readings', () => {",
	'    const reading = { value: 12, calibration: 2 };',
	'    expect(normalizeReading(reading)).toBe(24);',
	'  });',
	'});',
];
const typeLines = [
	'export interface SensorReading {',
	'  /** Raw sensor value, absent when offline. */',
	'  value: number | null | undefined;',
	'',
	'  /** Optional multiplier; defaults to 1. */',
	'  calibration?: number;',
	'}',
	'',
	'export type SensorKind =',
	"  | 'moisture'",
	"  | 'temperature'",
	"  | 'light';",
];
const mdLines = [
	'# Atlas',
	'',
	'A small home for garden sensor readings.',
	'',
	'## Reading contract',
	'',
	'- Zero is a valid sensor reading.',
	'- null and undefined mean no reading.',
	'- Calibration defaults to 1.',
	'',
	'## Development',
	'',
	'Run `npm test` to check the reading pipeline.',
];
const traceLines = [
	'// Fictional session trace — no real tools executed',
	'{',
	'  "session": "Preserve zero-value sensor readings",',
	'  "project": "Atlas",',
	'  "events": [',
	'    { "tool": "read", "file": "normalize.ts" },',
	'    { "tool": "edit", "change": "null-only guard" },',
	'    { "tool": "test", "status": "simulated" }',
	'  ]',
	'}',
];
function highlight(line) {
	const tokens =
		line.match(
			/(\/\/.*$|'.*?'|".*?"|`.*?`|\b(?:import|from|export|type|interface|function|const|return|if|number|string|null|undefined|describe|it|expect)\b|\b\d+\b|[A-Za-z_$][\w$]*|[^\w])/g,
		) || [];
	return tokens
		.map((t) => {
			let c = '';
			if (t.startsWith('//') || /^\s*\*/.test(line) || line === '/**') {
				c = 'comment';
			} else if (/^['"`]/.test(t)) {
				c = 'str';
			} else if (/^(import|from|export|type|interface|function|const|return|if)$/.test(t)) {
				c = 'kw';
			} else if (/^(number|string|null|undefined|SensorReading|Number)$/.test(t)) {
				c = 'type';
			} else if (/^\d+$/.test(t)) {
				c = 'numlit';
			} else if (/^(normalizeReading|formatReading|isFinite|toFixed|describe|it|expect|toBe|toBeNull)$/.test(t)) {
				c = 'fn';
			}
			return c ? `<span class="${c}">${escapeHtml(t)}</span>` : escapeHtml(t);
		})
		.join('');
}
function linesFor(name = S.file) {
	return name === 'normalize.test.ts'
		? testLines
		: name === 'reading.ts'
			? typeLines
			: name === 'README.md'
				? mdLines
				: name === 'trace.json'
					? traceLines
					: name === 'Untitled'
						? ['// New preview buffer', '']
						: codeLines;
}
function codeBlock(lines, diff = false, start = 1) {
	return `<div class="code">${lines
		.map((text, i) => {
			let kind = '',
				sign = '';
			if (diff && text[0] === '+') {
				kind = 'add';
				sign = '+';
				text = text.slice(1);
			} else if (diff && text[0] === '-') {
				kind = 'del';
				sign = '−';
				text = text.slice(1);
			}
			const num = i + start;
			return `<div class="code-line ${kind} ${!diff && S.file === 'normalize.ts' && num >= 12 && num <= 15 ? 'changed' : ''}" data-line="${num}"><span class="num">${num}</span>${btn(text.endsWith('{') ? '⌄' : '', 'fold:' + num, '', 'fold', `aria-label="Fold line ${num}" ${!text.endsWith('{') ? 'tabindex="-1"' : ''}`)}${diff ? `<span class="sign">${sign}</span>` : ''}<span class="text">${highlight(text)}</span></div>`;
		})
		.join('')}</div>`;
}
function renderNav() {
	$('#nav').innerHTML =
		`<div class="nav-left">${btn('<span class="workspace-mark">' + icon('rook') + '</span> Atlas ' + icon('down'), 'workspace', '', 'workspace-button', 'aria-label="Workspace menu"')}${btn('', 'view:editor', 'code', 'nav-icon ' + (S.view === 'editor' ? 'active' : ''), 'title="Editor" aria-label="Editor"')}${btn('', 'view:chat', 'chat', 'nav-icon ' + (S.view === 'chat' ? 'active' : ''), 'title="Focused chat" aria-label="Chat"')}${btn('', 'view:desk', 'note', 'nav-icon ' + (S.view === 'desk' ? 'active' : ''), 'title="Desk — optional notes" aria-label="Desk"')}${btn('<span class="unread"></span>', 'inbox', 'inbox', 'nav-icon', 'title="Inbox · 1 unread preview" aria-label="Inbox, 1 unread"')}${btn('', 'local', 'host', 'nav-icon', 'title="Local Rook" aria-label="Local Rook"')}${btn('', 'settings', 'settings', 'nav-icon', 'title="Settings" aria-label="Settings"')}</div>${btn('Search commands and chats <kbd>Ctrl K</kbd>', 'commands', 'search', 'search-command', 'aria-label="Search commands and chats"')}<div class="nav-right">${btn('Preview guide', 'guide', 'help', 'guide-button')}</div>`;
}
function projectHeader() {
	return `<div class="project"><div class="row"><span class="project-icon">${icon('folder')}</span><span class="project-name">atlas-garden</span><span class="spacer"></span>${ib('Project actions', 'project-menu', 'more')}</div>${btn(escapeHtml(S.branch) + ' ' + icon('down'), 'branch', 'branch', 'project-branch', 'title="Switch branch"')}<div class="worktree">worktrees / zero-readings</div><div class="project-meta"><span class="dot"></span><span>Dev container</span><span class="spacer"></span><span class="gold">${plural(S.changes.length, 'change')}</span></div></div>`;
}
function renderSidebar() {
	if (S.view === 'chat') {
		$('#sidebar').innerHTML =
			`<div class="panel-tabs"><strong>Sessions</strong><span class="badge">${5 + S.newSessions.length - S.deleted.size}</span><span class="spacer"></span>${ib('New session', 'new-session', 'plus')}</div>${sessionsMarkup()}`;
		return;
	}
	$('#sidebar').innerHTML =
		`<div class="panel-tabs">${btn('Files', 'side-tab:files', '', S.sideTab === 'files' ? 'active' : '')}${btn('Git <span class="badge">' + S.changes.length + '</span>', 'side-tab:git', '', S.sideTab === 'git' ? 'active' : '')}<span class="spacer"></span>${ib('Add folder', 'add-folder', 'plus')}</div>${S.sideTab === 'files' ? projectHeader() : ''}${
			S.sideTab === 'files'
				? `<div class="tree-tools"><input id="file-search" type="search" placeholder="Filter files" value="${escapeHtml(S.fileFilter)}" aria-label="Filter files">${ib('File actions', 'tree-menu', 'more')}</div><div class="tree"><button class="folder" data-action="folder-toggle">${icon('down')}${icon('folder')} src</button><div id="src-files">${files
						.filter((f) => f !== 'README.md' && f.toLowerCase().includes(S.fileFilter.toLowerCase()))
						.map((f) => fileRow(f))
						.join(
							'',
						)}</div>${'README.md'.toLowerCase().includes(S.fileFilter.toLowerCase()) ? fileRow('README.md') : ''}<div class="section-title" style="padding:0 8px">Workspace</div>${btn(icon('folder') + ' .rook', 'local', '', 'folder')}${btn(icon('file') + ' package.json', 'detail:Package manifest', '', 'folder')}</div><div class="tree-footer"><span>4 project files</span><span>Atlas / demo</span></div>`
				: gitMarkup()
		}`;
}
function fileRow(f) {
	return `<button class="file ${S.file === f ? 'active' : ''}" data-action="file:${f}" data-context="tree" data-file="${escapeHtml(f)}" title="src/${f}"><span class="filetype ${f.endsWith('.md') ? 'gold' : ''}">${f.endsWith('.md') ? 'M↓' : 'TS'}</span><span>${f}</span>${S.changes.includes(f) ? '<span class="change">M</span>' : ''}</button>`;
}
function diffMarkup() {
	const sample =
		S.file === 'reading.ts'
			? [
					' export interface SensorReading {',
					'-  value: number | null;',
					'+  /** Raw sensor value, absent when offline. */',
					'+  value: number | null | undefined;',
					'   calibration?: number;',
					' }',
				]
			: S.file === 'normalize.test.ts'
				? [
						"+  it('preserves a zero reading', () => {",
						'+    const reading = { value: 0 };',
						'+    expect(normalizeReading(reading)).toBe(0);',
						'+  });',
					]
				: [
						'   const { value, calibration = 1 } = reading;',
						'',
						'-  if (!value) {',
						'+  // Preserve zero; only null and undefined are absent.',
						'+  if (value == null) {',
						'     return null;',
						'   }',
						'',
						'   const normalized = value * calibration;',
					];
	const narrow = $('#main').clientWidth < 750;
	return `<div class="diff-heading">${S.review && repo.compare === 'HEAD' ? 'main → ' + escapeHtml(S.branch) : { HEAD: 'HEAD', main: 'main', previous: 'previous commit' }[repo.compare] + ' → working tree'} <span style="float:right" class="green">+${S.file === 'normalize.test.ts' ? '4' : '2'} <span class="danger">−1</span></span></div>${S.changes.includes(S.file) ? hunkControls() : ''}${
		S.unified || narrow
			? codeBlock(sample, true, 10)
			: `<div class="diff-columns"><div><div class="diff-heading">Before / HEAD</div>${codeBlock(
					sample.filter((l) => l[0] !== '+').map((l) => (l[0] === '-' ? l : l.slice(1))),
					true,
					10,
				)}</div><div><div class="diff-heading">After / working tree</div>${codeBlock(
					sample.filter((l) => l[0] !== '-').map((l) => (l[0] === '+' ? l : l.slice(1))),
					true,
					10,
				)}</div></div>`
	}${narrow && !S.unified ? '<div class="tiny muted" style="padding:8px 16px">Unified at this width. Widen the editor for side-by-side.</div>' : ''}${S.review ? `<div class="review-comment"><div class="row">${icon('chat')}<strong>Review this change</strong><span class="spacer"></span><span class="tiny muted">Line 13</span></div>${S.comments.map((c) => `<p style="padding:8px 0">${escapeHtml(c)}</p>`).join('')}<textarea id="review-comment" aria-label="Inline review comment" placeholder="Leave an inline comment…">${escapeHtml(S.comment)}</textarea><div class="row">${btn('Add comment', 'add-comment', '', 'outline')}<span class="tiny muted">Local to this preview</span></div></div>` : ''}`;
}
function hunkControls() {
	const some = S.gitIncluded.has(S.file),
		partial = repo.excludedHunks.has(S.file);
	return `<div class="hunks row wrap" role="group" aria-label="Hunks to include">${['Hunk 1 · change', 'Hunk 2 · comment'].map((label, i) => `<label><input type="checkbox" data-hunk="${i}" ${some && (!partial || repo.hunks?.[i]) ? 'checked' : ''}>${label}</label>`).join('')}</div>`;
}
function editorContent() {
	if (S.file === COMMIT_TAB) {
		return commitMarkup();
	}
	if (S.file === MERGE_TAB) {
		return mergeMarkup();
	}
	if (S.file === 'History') {
		return historyMarkup();
	}
	if (S.noteBeside) {
		return `<div class="split-layout"><div><div class="breadcrumbs">src ${icon('chevron')} ${escapeHtml(S.file || 'normalize.ts')}</div>${codeBlock(linesFor(S.file || 'normalize.ts'))}</div><div class="split-divider" role="separator" tabindex="0" aria-label="Resize code and note panes" aria-orientation="vertical" aria-valuemin="25" aria-valuemax="75" aria-valuenow="50"></div><div><div class="breadcrumbs">Desk ${icon('chevron')} Reading contract</div>${noteMarkup(true)}</div></div>`;
	}
	if (S.graph) {
		return `<div class="graph"><h2>Reading pipeline</h2><p class="muted">Atlas · illustrative code graph</p><div class="graph-node">reading.ts<small>SensorReading contract</small></div>${icon('arrow')}<div class="graph-node" style="border-color:var(--blue)">normalize.ts<small>normalizeReading → formatReading</small></div>${icon('arrow')}<div class="graph-node">normalize.test.ts<small>Zero, missing values, calibration</small></div>${btn('Back to source', 'mode:source', 'code', 'outline')}</div>`;
	}
	if (S.file === 'Browser') {
		return `<div class="markdown"><div class="row"><input aria-label="Browser address" value="atlas.local / dashboard" class="grow">${ib('Reload preview browser', 'detail:Browser preview', 'refresh')}</div><h2 style="margin-top:30px">Atlas garden</h2><p>Moisture <strong>0.0%</strong></p><p>Reading available. Zero no longer appears as “No reading”.</p><div class="sim-label">Static browser content. No page was fetched.</div></div>`;
	}
	if (S.mode === 'preview' && S.file === 'README.md') {
		return `<article class="markdown"><h1>Atlas</h1><p>A small home for garden sensor readings.</p><h2>Reading contract</h2><ul><li>Zero is a valid sensor reading.</li><li><code>null</code> and <code>undefined</code> mean no reading.</li><li>Calibration defaults to 1.</li></ul><h2>Development</h2><p>Run <code>npm test</code> to check the reading pipeline.</p></article>`;
	}
	if (S.mode === 'diff') {
		return diffMarkup();
	}
	const main = `<div class="breadcrumbs">src ${icon('chevron')} ${escapeHtml(S.file)} ${icon('chevron')} <span>${S.file === 'normalize.ts' ? 'normalizeReading' : 'module'}</span></div>${codeBlock(linesFor())}`;
	return S.split
		? `<div class="split-layout"><div>${main}</div><div class="split-divider" role="separator" tabindex="0" aria-label="Resize editor panes" aria-orientation="vertical" aria-valuemin="25" aria-valuemax="75" aria-valuenow="50"></div><div><div class="breadcrumbs">normalize.test.ts</div>${codeBlock(testLines)}</div></div>`
		: main;
}
function renderEditor() {
	const isPage = [COMMIT_TAB, MERGE_TAB, 'History'].includes(S.file);
	$('#editor').innerHTML =
		`${S.review ? `<div class="review-banner"><div class="row">${icon('branch')}<strong>Review changes</strong><span class="muted">vs main</span><span class="spacer"></span>${btn('Publish review', 'publish-review', '', 'outline')}${ib('Exit review', 'exit-review', 'close')}</div><p>3 files <span class="quiet">/</span> ${S.viewed ? '1' : '0'} viewed <span class="quiet">/</span> ${S.comments.length} comments</p><div class="row" style="margin-top:7px">${btn('Jump to file', 'review-files', 'file')}<label class="tiny muted"><input id="whitespace" type="checkbox" ${S.whitespace ? 'checked' : ''}>Ignore whitespace</label></div></div>` : ''}<div class="tab-strip"><div class="file-tabs">${S.tabs.map((f) => `<div class="file-tab ${S.file === f ? 'active' : ''}" data-context="tab" data-file="${escapeHtml(f)}">${btn(escapeHtml(f) + (f === 'normalize.ts' ? ' <span class="dirty-dot" title="Unsaved change"></span>' : ''), 'file:' + f)}${ib('Close ' + f, 'close-file:' + f, 'close')}</div>`).join('')}</div><div class="editor-controls">${ib('New file or browser tab', 'new-tab', 'plus')}${ib('Toggle files', 'toggle-side', 'sidebar', `aria-pressed="${S.side}"`)}${ib('Code graph', 'graph', 'graph', `aria-pressed="${S.graph}"`)}${ib('Toggle chat', 'toggle-coder', 'panel', `aria-pressed="${S.coder}"`)}</div></div><div class="editor-toolbar" ${isPage ? 'hidden' : ''}>${btn('Source', 'mode:source', '', S.mode === 'source' && !S.graph ? 'active' : '')}${S.file === 'README.md' ? btn('Preview', 'mode:preview', '', S.mode === 'preview' ? 'active' : '') : ''}${btn('Diff', 'mode:diff', '', S.mode === 'diff' ? 'active' : '')}${S.mode === 'diff' ? btn('Unified', 'unified', '', S.unified ? 'active' : '', 'title="Narrow editors always use unified diff"') : ''}<span class="spacer"></span>${ib('Revert file to HEAD', 'revert-file', 'undo')}${ib('Split editor (Ctrl+\\)', 'split', 'split', `aria-pressed="${S.split}"`)}${ib('Editor tab actions', 'tab-menu', 'more')}</div>${S.review ? `<div class="review-filebar"><span class="grow">${escapeHtml(S.file)}</span>${compareSelect('review-compare')}<label><input id="viewed" type="checkbox" ${S.viewed ? 'checked' : ''}>Viewed</label>${btn('Comment', 'focus-comment', 'chat')}</div>` : ''}<div class="editor-body" id="editor-scroll">${S.tabs.length ? editorContent() : `<div class="empty-state">No file open.<br>Choose a file from the sidebar, or create a preview buffer.<br>${btn('New file', 'new-file', 'plus', 'outline')}</div>`}${S.tabs.length && !isPage && !S.graph && !S.review && !S.noteBeside ? `<div class="code-hint">${btn('Ask Rook', 'ask-selection', 'chat')}<kbd>Ctrl L</kbd></div>` : ''}</div><div class="editor-foot" ${isPage ? 'hidden' : ''}><span>${S.file === 'README.md' ? 'Markdown' : 'TypeScript'}</span><span>UTF-8</span><span>2 spaces</span><span class="spacer"></span><span>${S.mode === 'diff' ? 'Working-tree diff' : 'Ln 13, Col 18'}</span></div>`;
	setupSplitResize();
}
function tool(id, label, output, status = 'check') {
	return `<details class="tool" data-tool="${id}" ${S.toolOpen.has(id) ? 'open' : ''}><summary>${icon(status)}<span>${label}</span><span class="end">${id === 'read' ? '2 files' : id === 'edit' ? '+2 −1' : S.running ? 'preview' : '4 passed'}</span></summary><pre>${escapeHtml(output)}</pre></details>`;
}
function transcriptMarkup() {
	if (S.blankSession) {
		return `<div class="empty-state" style="padding:25px 8px"><h2>${escapeHtml(S.title)}</h2><p style="margin-top:9px">Start a task with Rook.</p><p class="sim-label" style="margin-top:9px">Preview only — messages stay in this page.</p></div>${S.extraMessages.map((m) => `<article class="message ${m.role === 'You' ? 'user' : ''}"><div class="message-header"><strong>${escapeHtml(m.role)}</strong><span class="sim-label">Simulated</span></div><p>${escapeHtml(m.text)}</p></article>`).join('')}`;
	}
	return `<article class="message user"><div class="message-header"><strong>You</strong><span class="tiny quiet">Sample request</span>${ib('Message actions', 'message-menu:user', 'more')}</div><p>A moisture reading of 0 is showing as “No reading”. Keep zero valid, and add a regression test.</p></article><article class="message"><div class="message-header"><span class="green">${icon('rook')}</span><strong>Rook</strong><span class="tiny quiet">Preview agent</span>${ib('Message actions', 'message-menu:agent', 'more')}</div><p>The normalizer treats every falsy value as missing. I’m narrowing that check to <code>null</code> and <code>undefined</code>.</p><div class="tool-group">${tool('read', 'Read normalization and tests', 'read_file · src/normalize.ts\nread_file · src/normalize.test.ts\n\nCurrent guard: if (!value) return null;\nThis also matches a valid zero.\n\nIllustrative tool output, not a real file read.')}${tool('edit', 'Updated null-only guard', '- if (!value) {\n+ if (value == null) {\n    return null;\n  }\n\nAdded a zero-value regression test.\nIllustrative edit, no repository changes.')}${tool('test', S.running ? 'Checking regression tests' : S.stopped ? 'Test preview stopped' : 'Regression tests passed', S.running ? '$ npm test -- normalize\n\nChecking zero, null, undefined and calibration…\nSimulation only. No process is running.' : S.stopped ? 'Stopped by user in preview.\nNo process was running.' : 'PASS  normalize.test.ts\n  ✓ preserves a zero reading\n  ✓ treats null as missing\n  ✓ treats undefined as missing\n  ✓ applies calibration\n\n4 passed — simulated result', S.running ? 'clock' : S.stopped ? 'stop' : 'check')}</div><p>${S.running ? 'Zero now stays a reading. I’m checking the missing-value cases before handing this back.' : S.stopped ? 'Stopped here. The sample edit is still visible; resume with Go when you’re ready.' : 'The sample checks pass. Zero is preserved, and missing readings still return null. Ready for your review.'}</p></article>${S.extraMessages.map((m, i) => `<article class="message ${m.role === 'You' ? 'user' : ''}"><div class="message-header"><strong>${escapeHtml(m.role)}</strong><span class="tiny quiet">Simulated</span>${ib('Message actions', 'message-menu:extra' + i, 'more')}</div><p>${escapeHtml(m.text)}</p></article>`).join('')}`;
}
function renderCoder() {
	const prev = $('.transcript');
	if (prev) {
		S.transcriptScroll = prev.scrollTop;
	}
	const box = $('#composer'),
		focused = !!box && document.activeElement === box,
		kept = box && { value: box.value, at: [box.selectionStart, box.selectionEnd] };
	voiceSync();
	$('#coder').innerHTML =
		`<div class="panel-tabs">${btn('Chat', 'coder-tab:chat', '', S.coderTab === 'chat' ? 'active' : '')}${btn('Sessions <span class="badge">1</span>', 'coder-tab:sessions', '', S.coderTab === 'sessions' ? 'active' : '')}<span class="spacer"></span>${ib('Find in transcript', 'find', 'search')}</div>${S.coderTab === 'sessions' && S.view !== 'chat' ? sessionsMarkup() : `<div class="agent-content"><div class="agent-meta"><span class="green">${icon('rook')}</span><strong>Rook</strong><span class="identity">demo</span>${btn(S.shell, 'shell', 'cube', '', 'title="Shell target (preview)"')}<span class="spacer"></span>${btn('Plan 18%', 'detail:Plan and key usage', '', '', 'title="Plan usage 18%; API key $0.00 in preview"')}${btn('<span class="context-meter"></span> 24%', 'detail:Context window', '', '', 'title="24% context · illustrative"')}${ib('Hugging Face trace sync', 'trace-sync', 'cloud')}</div><div class="session-title"><strong class="grow" title="${escapeHtml(S.title)}">${escapeHtml(S.title)}</strong>${ib('Rename session', 'rename-session', 'edit')}${ib('New session', 'new-session', 'plus')}</div><div class="session-tools">${btn(escapeHtml(S.branch), 'branch', 'branch', 'branch', 'title="Session branch and worktree"')}<span class="spacer"></span>${ib('Open trace in editor', 'trace', 'code')}${ib('Open trace on Hugging Face', 'trace-hf', 'external')}${ib('Move session into a worktree', 'move-worktree', 'branch')}${ib('Find in transcript', 'find', 'search')}</div>${S.find ? `<div class="agent-find"><input id="transcript-search" placeholder="Find in transcript" aria-label="Find in transcript" value="${escapeHtml(S.findTerm)}"><span id="find-count">0 / 0</span>${ib('Previous match', 'find-prev', 'up')}${ib('Next match', 'find-next', 'down')}${ib('Close find', 'find-close', 'close')}</div>` : ''}<div class="transcript" id="transcript">${transcriptMarkup()}</div><div class="jump-wrap"><button id="jump-latest" data-action="jump-latest" hidden>${icon('arrow')}Jump to latest</button></div><div class="agent-bottom"><div class="activity"><span class="dot ${S.stopped ? 'amber' : ''}"></span><strong>${S.running ? 'Working on code' : 'Task'}</strong><span>${S.blankSession ? (S.running ? 'Simulating a turn' : 'Ready for a task') : S.running ? 'Checking regression tests' : S.stopped ? 'Stopped · ready to continue' : 'Ready for review'}</span><span class="sim-label">Simulated</span></div><details class="plan" ${S.blankSession ? 'hidden' : ''} ${S.plan ? 'open' : ''}><summary>${icon('down')}<strong>Task plan</strong><span class="end">${S.completed ? '3' : '2'} / 3</span></summary><ul class="plan-list"><li>${icon('check')}Trace the zero-value path</li><li>${icon('check')}Narrow the guard and add coverage</li><li class="${S.running ? 'blue' : 'green'}">${icon(S.completed ? 'check' : S.stopped ? 'stop' : 'clock')}Check regressions and review the diff</li></ul></details>${S.later.length ? `<div class="later-note">${icon('bookmark')}<span class="grow">${S.later.length} note${S.later.length > 1 ? 's' : ''} for later</span>${btn('Open', 'later-list')}</div>` : ''}${S.background ? `<div class="later-note"><span class="dot"></span><span class="grow">Background: check sensor types</span>${btn('Stop', 'stop-background', 'stop')}</div>` : ''}<div class="attachments">${S.attachments.map((a, i) => `<span class="attachment">${btn(escapeHtml(a), 'open-attachment:' + i, 'file')}${ib('Remove ' + a, 'remove-attachment:' + i, 'close')}</span>`).join('')}</div><div id="suggestions" class="composer-suggestions" hidden></div><div class="composer-box"><div class="composer-field"><div id="composer-mirror" aria-hidden="true" hidden></div><textarea id="composer" aria-label="Message Rook" placeholder="${S.running ? 'Steer this task…' : 'Ask Rook…'} (@ files, / commands)">${escapeHtml(S.draft)}</textarea></div><div id="voice-strip" role="status" hidden></div><div class="composer-tools">${btn('Go', 'go', 'play', 'primary', 'data-send')}${btn('Ship it', 'ship', 'ship', '', 'data-send')}${btn('Show me', 'show-me', 'eye', '', 'data-send')}${btn('Later', 'later', 'bookmark', '', 'data-send')}${ib('Dictate into draft', 'mic', 'mic')}${ib('Attach file or use command', 'attach-menu', 'plus')}</div><div class="composer-model">${btn(escapeHtml(S.model) + ' ' + icon('down'), 'model', '', 'model', 'aria-label="Choose model"')}<span class="spacer"></span>${S.running ? btn('Stop', 'stop', 'stop', 'stop', 'title="Stop simulated task"') : '<span class="hint">Enter to send</span>'}</div></div></div></div>`}`;
	const transcript = $('.transcript');
	if (transcript) {
		transcript.scrollTop = S.transcriptScroll === null ? transcript.scrollHeight : S.transcriptScroll;
		transcript.addEventListener('scroll', () => {
			S.transcriptScroll = transcript.scrollTop;
			$('#jump-latest').hidden = transcript.scrollHeight - transcript.clientHeight - transcript.scrollTop < 45;
		});
	}
	$$('[data-tool]').forEach((el) =>
		el.addEventListener('toggle', () => {
			if (el.open) {
				S.toolOpen.add(el.dataset.tool);
			} else {
				S.toolOpen.delete(el.dataset.tool);
			}
		}),
	);
	$('.plan')?.addEventListener('toggle', (e) => {
		S.plan = e.target.open;
	});
	if (S.findTerm) {
		updateFind(false);
	}
	const next = $('#composer');
	if (next) {
		if (focused) {
			next.focus();
		}
		next.setSelectionRange(...(kept?.value === next.value ? kept.at : [next.value.length, next.value.length]));
	}
	renderVoice();
	if (voiceActive() && !composerVisible()) {
		finalizeDictation();
	}
}
const sampleSessions = [
	['Needs you', 'Reading thresholds', 'Question about calibration', 'amber'],
	['Running', 'Preserve zero-value sensor readings', 'fix/zero-readings · current', 'green'],
	['Earlier', 'Add sensor calibration', 'Yesterday · Atlas', ''],
	['Earlier', 'Garden dashboard labels', 'Yesterday · Atlas', ''],
	['Archived', 'Initial sensor contract', 'Last week · Atlas', ''],
];
function sessionsMarkup() {
	const groups = ['Needs you', 'Running', 'Earlier', 'Archived'];
	return `<div class="session-list"><div class="row wrap">${btn('New session', 'new-session', 'plus', 'outline')}${btn('Isolated', 'new-isolated', 'branch', '', 'title="New isolated session"')}</div><input type="search" class="session-search" value="${escapeHtml(S.sessionFilter)}" placeholder="Search chats and transcripts" aria-label="Search sessions and transcripts">${groups
		.map((group) => {
			const entries = [...S.newSessions, ...sampleSessions].filter(
				(s) =>
					(S.archived.has(s[1]) ? 'Archived' : s[0]) === group &&
					!S.deleted.has(s[1]) &&
					s[1].toLowerCase().includes(S.sessionFilter.toLowerCase()),
			);
			return `<div class="section-title">${group}<span>${entries.length}</span></div>${entries.map((s) => `<div class="session-entry ${s[1] === S.selectedSession ? 'active' : ''}"><div class="row">${s[3] ? `<span class="dot ${s[3] === 'amber' ? 'amber' : ''}"></span>` : ''}${btn(escapeHtml(S.renamedSessions[s[1]] || s[1]), 'session:' + s[1])}${ib('Actions for ' + s[1], 'session-menu:' + s[1], 'more')}</div><div class="sub">${escapeHtml(s[2])}</div></div>`).join('')}`;
		})
		.join(
			'',
		)}<p class="tiny quiet" style="margin-top:22px;line-height:1.6">Fictional sessions. Search filters this sample list.</p></div>`;
}
function renderBottom() {
	$('#bottom').innerHTML =
		`<div class="bottom-tabs">${['terminal', 'logs', 'diagnostics', 'ports'].map((t) => btn(t[0].toUpperCase() + t.slice(1) + (t === 'diagnostics' ? ' <span class="badge">1</span>' : ''), 'bottom:' + t, '', S.bottomTab === t ? 'active' : '')).join('')}<span class="spacer"></span>${ib('Bottom panel actions', 'bottom-menu', 'more')}${ib('Hide bottom panel', 'toggle-terminal', 'close')}</div>${S.bottomTab === 'terminal' ? `<div class="terminal-targets">${['host', 'container', 'agent'].map((t) => btn(t, 'terminal-target:' + t, t === 'host' ? 'host' : t === 'container' ? 'cube' : 'rook', S.bottomTarget === t ? 'active' : '')).join('')}<span class="spacer"></span>${btn('Logs', 'bottom:logs')}${btn('Terminal', 'new-terminal', 'plus')}</div><pre class="terminal-output" tabindex="0" aria-label="Sample terminal output"><span class="quiet"># ${S.bottomTarget} · illustrative output only</span>\n<span class="green">atlas</span> <span class="blue">~/atlas-garden</span> $ npm test -- normalize\n\n<span class="green"> PASS </span> src/normalize.test.ts\n  ✓ zero is preserved\n  ✓ null and undefined are missing\n  ✓ calibration is applied\n\n<span class="muted">4 tests passed · 0.42s (simulated)</span>\n<span class="green">atlas</span> $ <span class="quiet">▏</span></pre>` : S.bottomTab === 'logs' ? `<div class="log-controls"><select aria-label="Log level"><option>All levels</option><option>Info</option><option>Warning</option></select><input id="log-filter" placeholder="Filter logs" aria-label="Filter logs">${btn('Clear', 'clear-logs')}${ib('Close logs', 'toggle-terminal', 'close')}</div><pre class="terminal-output" id="log-output">${S.logCleared ? 'Logs cleared in preview.' : '[demo] Language server ready\n[demo] TypeScript · 4 files indexed\n[demo] No real service is connected'}</pre>` : S.bottomTab === 'ports' ? `<div class="port-form"><input id="port-number" type="number" min="1" max="65535" placeholder="Port, e.g. 3000" aria-label="Port number">${btn('Add port', 'add-port', 'plus')}</div><div style="overflow:auto"><table class="ports-table"><thead><tr><th>Port</th><th>Service</th><th>Status</th></tr></thead><tbody><tr><td>5173</td><td>Atlas preview</td><td class="muted">Sample · not connected</td></tr>${S.addedPorts.map((p) => `<tr><td>${String(p)}</td><td>Custom preview port</td><td>Sample only</td></tr>`).join('')}</tbody></table></div>` : `<div class="diagnostic-row">${icon('warning')}<div><strong>reading.ts:3</strong><p style="margin-top:6px">Optional value should be documented at the API boundary.</p><div class="tiny muted" style="margin-top:8px">Sample warning · no language server running</div>${btn('Open file', 'file:reading.ts')}</div></div>`}`;
}
function renderStatus() {
	$('#status').innerHTML =
		`<div class="status-left"><span class="row">${icon('host')} local</span><span class="quiet">~/projects/atlas-garden</span><span class="concept">Concept</span></div><div class="status-right"><span class="muted">${escapeHtml(S.file)}${S.file === 'normalize.ts' ? ' •' : ''}</span>${btn('0 / 1', 'bottom:diagnostics', 'warning', '', 'title="0 errors, 1 warning (sample)"')}${btn('TS ready', 'bottom:logs', '', '', 'title="Language server log (preview)"')}${btn('<span class="dot"></span> container', 'container', '', '', 'title="Container controls"')}${btn('ports (1)', 'bottom:ports', '', '', 'title="Ports"')}${btn('', 'companion', 'phone', '', 'title="Companion" aria-label="Companion"')}${btn('terminal', 'toggle-terminal', 'terminal', S.terminal ? 'active' : '', 'title="Toggle terminal (Ctrl J)"')}${btn('coder', 'toggle-coder', '', S.coder ? 'active' : '', 'title="Toggle coder"')}${btn('sidebar', 'toggle-side', '', S.side ? 'active' : '', 'title="Toggle sidebar (Ctrl 0)"')}${btn(S.theme[0].toUpperCase() + S.theme.slice(1), 'theme', 'sun', '', 'title="Theme selector"')}</div>`;
}
function noteMarkup(compact = false) {
	return `<article class="${compact ? 'markdown' : 'note-paper'}"><h1>${escapeHtml(S.note)}</h1><div class="note-meta">Atlas notebook <span class="quiet">/</span> Reference note · demo</div>${S.noteEditing ? `<textarea id="note-editor" class="note-editor" aria-label="Edit sample note">${escapeHtml(S.noteDraft || 'Zero is a valid reading.\n\nUse null or undefined for absent sensor values.\nCalibration defaults to 1.')}</textarea>` : S.noteDraft ? `<div style="white-space:pre-wrap">${escapeHtml(S.noteDraft)}</div>` : `<p>Sensor readings need to distinguish an empty response from a real measurement.</p><blockquote>Zero is a valid reading. Use <code>null</code> or <code>undefined</code> when the sensor has no value to report.</blockquote><h2>At the boundary</h2><table><thead><tr><th>Value</th><th>Meaning</th><th>Display</th></tr></thead><tbody><tr><td><code>0</code></td><td>A valid measurement</td><td>0.0%</td></tr><tr><td><code>null</code></td><td>Missing reading</td><td>No reading</td></tr><tr><td><code>12</code></td><td>A valid measurement</td><td>12.0%</td></tr></tbody></table><h2>Calibration</h2><p>Apply the multiplier after validating the raw value. A missing calibration factor defaults to 1.</p>`}<div class="attachment-action"><p>Notes stay separate from the agent’s context.</p>${btn('Attach this excerpt to Rook', 'attach-note', 'plus', 'outline')}</div></article>`;
}
function renderDesk() {
	$('#desk').innerHTML =
		`<aside class="desk-sidebar"><div class="panel-tabs"><strong>Desk</strong><span class="spacer"></span>${ib('Desk settings and connections', 'connections', 'settings')}${ib('New note', 'new-note', 'plus')}</div><div class="notes-list"><input id="note-search" type="search" placeholder="Search notes" aria-label="Search notes"><div class="section-title">Notebooks</div>${btn('Atlas garden', 'detail:Atlas notebook', 'folder', 'note-row')}<div style="padding-left:13px">${['Reading contract', 'Garden layout', 'Field notes'].map((n) => btn(escapeHtml(n), 'note:' + n, 'note', 'note-row ' + (S.note === n ? 'active' : ''))).join('')}</div><div class="section-title">Personal</div>${btn('Inbox', 'note:Inbox', 'inbox', 'note-row')}</div><div class="desk-bottom"><div class="row"><span class="dot"></span>Local copy available offline</div><div style="margin:6px 0">Independent notes service · demo</div>${btn('Connections', 'connections', 'link')}</div></aside><section class="desk-content"><div class="desk-toolbar"><span class="path">Atlas garden / ${escapeHtml(S.note)}</span><span class="spacer"></span>${btn(S.noteEditing ? 'Done' : 'Edit', 'edit-note', 'edit')}${btn('Beside code', 'desk-beside', 'split')}${ib('Desk settings', 'connections', 'settings')}</div>${noteMarkup()}</section>`;
}
function layout() {
	$('#workspace').classList.toggle('chat-screen', S.view === 'chat');
	$('#sidebar').hidden = S.view === 'desk' || !S.side;
	$('#side-resize').hidden = S.view === 'desk' || !S.side;
	$('#main').hidden = S.view !== 'editor';
	$('#coder').hidden = S.view === 'desk' || (!S.coder && S.view !== 'chat');
	$('#coder-resize').hidden = S.view !== 'editor' || !S.coder;
	$('#desk').hidden = S.view !== 'desk';
	$('#bottom').hidden = !S.terminal;
	$('#terminal-resize').hidden = !S.terminal;
	if (voiceActive() && !composerVisible()) {
		finalizeDictation();
	}
}
function renderAll() {
	renderNav();
	renderSidebar();
	renderEditor();
	renderCoder();
	renderBottom();
	renderStatus();
	renderDesk();
	layout();
}
// Indeterminate is a property, not markup.
new MutationObserver(() => $$('[data-partial]').forEach((box) => (box.indeterminate = true))).observe(document.body, {
	childList: true,
	subtree: true,
});
function notify(text) {
	$('#toast').textContent = text;
	$('#toast').hidden = false;
	clearTimeout(notify.timer);
	notify.timer = setTimeout(() => ($('#toast').hidden = true), 4000);
}
function modal(title, body) {
	closeMenu();
	finalizeDictation();
	$('#dialog').className = '';
	$('#dialog-content').innerHTML =
		`<header class="dialog-head"><h2>${escapeHtml(title)}</h2>${ib('Close dialog', 'close-dialog', 'close')}</header><div class="dialog-body">${body}</div>`;
	if (!$('#dialog').open) {
		$('#dialog').showModal();
	}
}
function closeDialog() {
	$('#dialog').close();
}
function detail(
	title,
	text = 'This control stays in its existing Rook context. The deeper workflow is not simulated in this visual concept. No tools, network, accounts or repository operations are connected.',
) {
	modal(
		title,
		`<p>${escapeHtml(text)}</p><div class="notice">Visual prototype only. Everything here is fictional and in memory.</div>${btn('Done', 'close-dialog', '', 'outline')}`,
	);
}
function menu(anchor, items, title = '') {
	const el = $('#menu');
	el.innerHTML =
		(title ? `<div class="menu-title">${escapeHtml(title)}</div>` : '') +
		items
			.map((item) =>
				item === null
					? '<div class="menu-divider"></div>'
					: btn(escapeHtml(item[0]), item[1], item[2] || '', item[3] || '', 'role="menuitem"'),
			)
			.join('');
	el.hidden = false;
	const r = anchor?.getBoundingClientRect?.() || { left: 40, bottom: 60 };
	el.style.left = Math.min(Math.max(8, r.left), window.innerWidth - el.offsetWidth - 8) + 'px';
	el.style.top = Math.max(8, Math.min(r.bottom + 5, window.innerHeight - el.offsetHeight - 8)) + 'px';
	$('button', el)?.focus();
}
function closeMenu() {
	$('#menu').hidden = true;
}
function guide() {
	modal(
		'Rook, refined — preview guide',
		`<p>The same workspace structure: files and Git on the left, code in the middle, the working agent on the right. Desk is optional supporting context.</p><div class="scenario-grid">${btn('Working with agent', 'scenario:working', 'code')}${btn('Review changes', 'scenario:review', 'eye')}${btn('Focused chat', 'scenario:chat', 'chat')}${btn('Sessions', 'scenario:sessions', 'clock')}${btn('Git & commit', 'scenario:git', 'branch')}${btn('Desk (optional)', 'scenario:desk', 'note')}${btn('Desk connections', 'scenario:connections', 'link')}${btn('Switch dark / light', 'theme-toggle', 'sun')}${btn('Background activity', 'show-background', 'clock')}${btn('Permission example', 'permission', 'host')}</div><h3>What changed in v3</h3><ul><li>Settings: one vertical section list, General first. Unapplied edits survive page changes.</li><li>Git: files first. Commit opens an editor tab. This is a proposed workflow to evaluate, not an approved app change.</li><li>Voice: simulated words go straight into the draft. Stop keeps them unsent; Cancel or Undo removes only them. Nothing records or listens.</li><li>Desk: desktop PCs keep offline copies. Phone web access needs the hosted main PC running and reachable.</li></ul><h3>Git states</h3><div class="scenario-grid">${[
			['Sample changes', 'normal'],
			['Empty tree', 'empty'],
			['Unpublished', 'unpublished'],
			['Diverged', 'diverged'],
			['Behind', 'behind'],
			['Merge conflict', 'conflict'],
			['Unknown tracking', 'unknown'],
			['Detached HEAD', 'detached'],
			['Loading', 'loading'],
			['Read error', 'error'],
			['Not a repository', 'none'],
		]
			.map(([label, state]) => btn(label, 'repo:' + state, 'branch'))
			.join(
				'',
			)}${btn('Fail next commit or fetch', 'demo:git-fail', 'warning')}</div><h3>Voice and settings states</h3><div class="scenario-grid">${btn('Missing model', 'demo:voice-missing', 'mic')}${btn('Permission denied', 'demo:voice-denied', 'mic')}${btn('Error mid-dictation', 'demo:voice-error', 'warning')}${btn('Fail next Apply', 'demo:apply-fail', 'warning')}</div><h3>Preserved controls</h3><ul><li>Workspace, screen navigation, inbox, Local Rook and settings.</li><li>File and tab menus, new file/browser, source/diff/preview, graph and split editor.</li><li>Git branch, review, staging, history and commit controls.</li><li>Agent identity, usage, shell target, trace and worktree controls.</li><li>Go, Ship it, Show me, Later, microphone, model and conditional Stop.</li><li>Sessions, transcript search, plan, attachments and message actions.</li><li>Terminal, logs, diagnostics, ports, status controls and themes.</li></ul><h3>Interaction fidelity</h3><div class="legend"><strong>Interactive</strong><span>Panel resizing, navigation, source/diff, review comments, search, draft/attachment state, model choice and simulated task state.</span><strong>Illustrative</strong><span>Code content, sessions, test output, notes and connection topology are fictional. The editor is a read-only visual surface.</span><strong>Context retained</strong><span>Browser tabs, inbox, images, trace sync, permissions, repositories and remote services are represented by their controls or detail dialogs, not real integrations.</span></div><div class="notice">No backend, models, tools, network or persistence. Refresh resets the demo. No actual files are edited.</div><p class="tiny">Resize column dividers by dragging or with arrow keys; double-click to reset. Ctrl K commands · Ctrl J terminal · Ctrl 0 files · Ctrl L selection to agent · Ctrl \\ split editor · Escape closes overlays.</p>`,
	);
}
// Arm a simulated failure or state from the preview guide.
function runDemo(which) {
	closeDialog();
	if (which === 'git-fail') {
		repo.failNext = true;
		notify('The next commit or fetch will fail.');
		return;
	}
	if (which === 'apply-fail') {
		cfg.failNext = true;
		openSettings('instructions');
		return;
	}
	finalizeDictation();
	voice.simulate = which !== 'voice-missing';
	voice.permission = which === 'voice-denied' ? 'denied' : 'granted';
	voice.failNext = which === 'voice-error';
	S.view = 'editor';
	S.coder = true;
	S.coderTab = 'chat';
	renderAll();
	micClick();
}
function commands() {
	modal(
		'Search commands and chats',
		`<input class="full" id="command-search" type="search" placeholder="Type a command or session name…" aria-label="Command search"><div class="command-list">${[
			['Working with agent', 'scenario:working', 'Ctrl 1'],
			['Review changes', 'scenario:review', ''],
			['Focused chat', 'scenario:chat', ''],
			['Sessions', 'scenario:sessions', ''],
			['Git changes', 'scenario:git', ''],
			['Desk notes', 'scenario:desk', ''],
			['Toggle terminal', 'command-terminal', 'Ctrl J'],
			['Toggle sidebar', 'command-sidebar', 'Ctrl 0'],
			['Toggle coder', 'command-coder', ''],
			['Split editor', 'command-split', 'Ctrl \\'],
			['Settings', 'settings', ''],
			['Change theme', 'theme-toggle', ''],
			['Preserve zero-value sensor readings', 'scenario:working', ''],
		]
			.map(([l, a, k]) => btn(escapeHtml(l) + `<kbd>${k}</kbd>`, a))
			.join('')}</div>`,
	);
	$('#command-search').focus();
}
function connections() {
	modal(
		'Desk connections',
		`<p>Notes are built in, but their host is independent of the main development PC. This is the proposed connection model, not an active connection.</p><div class="connection"><div class="row">${icon('host')}<strong>Standalone notes host</strong><span class="end badge">Example</span></div><div class="device-description">The Trilium-based service is hosted on the main PC and runs while Rook is closed. That machine still has to be on.</div></div><div class="connection"><div class="row">${icon('host')}<strong>Desktop & laptop</strong></div><div class="device-description">Each PC has its own local database and offline copy. Changes sync with the notes host when online; databases are not shared directly.</div></div><div class="connection"><div class="row">${icon('phone')}<strong>Phone web access</strong></div><div class="device-description">Use the hosted web interface. No native offline phone capability is implied.</div></div><h3>Appearance</h3><label><input id="desk-theme-sync" type="checkbox" checked>Use Rook’s current theme</label><h3>Agent context</h3><p>Desk does not automatically give the agent access to notes. Attach a selected excerpt explicitly from a note.</p><div class="row wrap">${btn('Edit host settings', 'desk-host', '', 'outline')}${btn('View sync preview', 'desk-sync', '', 'outline')}${btn('Close', 'close-dialog')}</div>`,
	);
}
function updateFind(scroll = true) {
	const root = $('#transcript');
	if (!root) {
		return;
	}
	$$('mark', root).forEach((m) => m.replaceWith(document.createTextNode(m.textContent)));
	root.normalize();
	let count = 0;
	const term = S.findTerm.toLowerCase();
	if (term) {
		const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
		const nodes = [];
		while (walk.nextNode()) {
			if (!walk.currentNode.parentElement.closest('button,summary,pre')) {
				nodes.push(walk.currentNode);
			}
		}
		nodes.forEach((n) => {
			const text = n.textContent;
			let from = 0,
				at;
			const frag = document.createDocumentFragment();
			while ((at = text.toLowerCase().indexOf(term, from)) !== -1) {
				frag.append(text.slice(from, at));
				const mark = document.createElement('mark');
				mark.className = 'find-match';
				mark.textContent = text.slice(at, at + term.length);
				frag.append(mark);
				count++;
				from = at + term.length;
			}
			if (from) {
				frag.append(text.slice(from));
				n.replaceWith(frag);
			}
		});
	}
	const marks = $$('mark', root);
	S.findIndex = count ? ((S.findIndex % count) + count) % count : 0;
	if (count) {
		marks[S.findIndex].classList.add('current');
		if (scroll) {
			marks[S.findIndex].scrollIntoView({ block: 'center' });
		}
	}
	if ($('#find-count')) {
		$('#find-count').textContent = `${count ? S.findIndex + 1 : 0} / ${count}`;
	}
}
function openFile(name, diff = false) {
	if (!S.tabs.includes(name)) {
		S.tabs.push(name);
	}
	S.file = name;
	S.view = 'editor';
	S.graph = false;
	S.noteBeside = false;
	S.mode = diff ? 'diff' : 'source';
	renderNav();
	renderEditor();
	renderSidebar();
	renderStatus();
	layout();
}
function saveDraft() {
	if ($('#composer')) {
		S.draft = $('#composer').value;
	}
}
function finishPreview() {
	if (S.blankSession) {
		S.extraMessages.push({
			role: 'Rook',
			text: 'The simulated turn is complete. No code was changed and no tools or models were called.',
		});
	}
	S.running = false;
	S.stopped = false;
	S.completed = true;
	S.transcriptScroll = null;
	renderCoder();
	renderStatus();
	setTimeout(() => {
		const t = $('#transcript');
		if (t) {
			t.scrollTop = t.scrollHeight;
		}
	}, 0);
}
function confirmPreview(title, actionId, body) {
	modal(
		title,
		`<p>${escapeHtml(body)}</p><div class="notice">Preview confirmation only. This will not change any files, run Git, publish anything or contact a service.</div><div class="row">${btn('Confirm in preview', actionId, '', 'outline')}${btn('Cancel', 'close-dialog')}</div>`,
	);
}
function inputDialog(title, value, actionId, label = 'Name') {
	modal(
		title,
		`<label for="dialog-input">${escapeHtml(label)}</label><input id="dialog-input" class="full" value="${escapeHtml(value)}"><div class="row">${btn('Save in preview', actionId, '', 'outline')}${btn('Cancel', 'close-dialog')}</div>`,
	);
	$('#dialog-input').focus();
}
function takeScenario(which) {
	closeDialog();
	S.noteBeside = false;
	if (which === 'connections') {
		connections();
		return;
	}
	S.view = which === 'desk' ? 'desk' : which === 'chat' ? 'chat' : 'editor';
	S.side = true;
	S.coder = true;
	S.coderTab = which === 'sessions' ? 'sessions' : 'chat';
	S.sideTab = which === 'git' ? 'git' : 'files';
	S.review = which === 'review';
	S.mode = S.review ? 'diff' : 'source';
	S.graph = false;
	if (which === 'working') {
		S.terminal = false;
		S.running = true;
		S.stopped = false;
		S.completed = false;
		S.title = 'Preserve zero-value sensor readings';
		S.selectedSession = S.title;
		S.blankSession = false;
	}
	if (S.review) {
		S.file = 'normalize.ts';
		if (!S.tabs.includes(S.file)) {
			S.tabs.push(S.file);
		}
	}
	renderAll();
}
function action(a, el) {
	const [key, ...parts] = a.split(':');
	const val = parts.join(':');
	closeMenu();
	if (handlers[key]) {
		return handlers[key](val, el);
	}
	if (voiceActive() && ['go', 'later', 'ship', 'show-me', 'message-replay', 'confirm-ship'].includes(key)) {
		return notify('Stop dictation before sending.');
	}
	if (['restore-later', 'message-edit', 'slash', 'ask-selection', 'confirm-message-revert'].includes(key)) {
		finalizeDictation();
	}
	switch (key) {
		case 'view':
			saveDraft();
			S.view = val;
			renderNav();
			renderSidebar();
			renderCoder();
			renderStatus();
			layout();
			break;
		case 'scenario':
			takeScenario(val);
			break;
		case 'guide':
			guide();
			break;
		case 'commands':
			commands();
			break;
		case 'close-dialog':
			closeDialog();
			break;
		case 'detail':
			detail(val);
			break;
		case 'workspace':
			menu(
				el,
				[
					['Atlas garden · current', 'detail:Atlas workspace', 'folder'],
					['New workspace…', 'detail:New workspace', 'plus'],
					['Switch workspace…', 'detail:Workspace switcher', 'folder'],
					['Connect remote…', 'detail:Remote connection', 'host'],
				],
				'Workspaces',
			);
			break;
		case 'local':
			detail(
				'Local Rook',
				'Project-scoped agent configuration, local tools and instructions remain here. This fictional Atlas workspace has no executable tools.',
			);
			break;
		case 'inbox':
			modal(
				'Inbox',
				`<div class="row"><span class="dot amber"></span><strong>1 needs your attention</strong></div><h3>Reading thresholds</h3><p>Preview agent asks: Should temperature and moisture use separate alert thresholds?</p>${btn('Open sample session', 'session:Reading thresholds', 'chat', 'outline')}`,
			);
			break;
		case 'toggle-side':
			S.side = !S.side;
			if (S.view === 'desk') {
				S.view = 'editor';
				renderNav();
				renderSidebar();
			}
			layout();
			renderStatus();
			break;
		case 'toggle-coder':
			S.coder = !S.coder;
			if (S.noteBeside && S.coder) {
				S.noteBeside = false;
				renderEditor();
			}
			if (S.view !== 'editor') {
				S.view = 'editor';
				renderNav();
				renderSidebar();
			}
			layout();
			renderStatus();
			break;
		case 'toggle-terminal':
			S.terminal = S.view !== 'editor' ? true : !S.terminal;
			S.view = 'editor';
			renderNav();
			renderSidebar();
			renderBottom();
			renderStatus();
			layout();
			break;
		case 'command-terminal':
			closeDialog();
			action('toggle-terminal');
			break;
		case 'command-sidebar':
			closeDialog();
			action('toggle-side');
			break;
		case 'command-coder':
			closeDialog();
			action('toggle-coder');
			break;
		case 'command-split':
			closeDialog();
			action('split');
			break;
		case 'side-tab':
			S.sideTab = val;
			renderSidebar();
			break;
		case 'coder-tab':
			saveDraft();
			S.coderTab = val;
			renderCoder();
			break;
		case 'add-folder':
			detail(
				'Add folder',
				'The existing folder picker would add a local, remote or container folder to this workspace. No filesystem access is requested by this concept.',
			);
			break;
		case 'project-menu':
			menu(el, [
				['Switch branch', 'branch', 'branch'],
				['Default branch', 'branch-default'],
				['Open worktree', 'detail:Open worktree', 'folder'],
				['Service status', 'container', 'cube'],
				['Add folder…', 'add-folder', 'plus'],
				['Remove folder…', 'detail:Remove folder'],
			]);
			break;
		case 'branch':
			menu(
				el,
				[
					['fix/zero-readings · current', 'select-branch:fix/zero-readings', 'branch'],
					['main · default', 'select-branch:main', 'branch'],
					['New branch…', 'new-branch-dialog', 'plus'],
				],
				'Switch branch (preview)',
			);
			break;
		case 'new-branch-dialog':
			inputDialog('New preview branch', 'fix/', 'save-branch');
			break;
		case 'tree-menu':
		case 'tab-menu': {
			const f = el?.dataset.file || S.file;
			menu(
				el,
				key === 'tree-menu'
					? [
							['New file…', 'new-file', 'plus'],
							['New folder…', 'detail:New folder', 'folder'],
							['Upload…', 'detail:Upload file', 'arrow'],
							['Download', 'detail:Download file', 'arrow'],
							null,
							['Rename…', 'rename-file:' + f, 'edit'],
							['View diff', 'diff-file:' + f, 'code'],
							['Copy path', 'copy-path:' + f, 'copy'],
							['Reveal in file tree', 'reveal:' + f, 'folder'],
							['Delete…', 'delete-file:' + f, 'close', 'danger'],
						]
					: [
							['Close', 'close-file:' + f, 'close'],
							['Close others', 'close-others:' + f],
							['Close all', 'close-all'],
							null,
							['Rename…', 'rename-file:' + f, 'edit'],
							['Reveal in file tree', 'reveal:' + f, 'folder'],
							['Copy path', 'copy-path:' + f, 'copy'],
							['Open remote', 'detail:Open remote file', 'external'],
						],
			);
			break;
		}
		case 'folder-toggle':
			$('#src-files').hidden = !$('#src-files').hidden;
			break;
		case 'file':
			openFile(val);
			break;
		case 'diff-file':
			openFile(val, true);
			break;
		case 'close-file':
			S.tabs = S.tabs.filter((f) => f !== val);
			if (S.file === val) {
				S.file = S.tabs.at(-1) || '';
			}
			renderEditor();
			renderSidebar();
			renderStatus();
			break;
		case 'close-others':
			S.tabs = [val];
			S.file = val;
			renderEditor();
			break;
		case 'close-all':
			S.tabs = [];
			S.file = '';
			renderEditor();
			renderStatus();
			break;
		case 'rename-file':
			inputDialog('Rename preview tab', val, 'save-file-rename');
			break;
		case 'save-file-rename': {
			const name = $('#dialog-input').value.trim();
			if (!name) {
				return;
			}
			S.tabs = S.tabs.map((f) => (f === S.file ? name : f));
			S.file = name;
			closeDialog();
			renderEditor();
			renderStatus();
			notify('Tab renamed in memory; sample file tree is unchanged.');
			break;
		}
		case 'copy-path':
			modal(
				'Copy sample path',
				`<p>This is a fictional path. Select and copy it below.</p><input class="full" value="/projects/atlas-garden/src/${escapeHtml(val)}" readonly aria-label="Sample file path">${btn('Done', 'close-dialog')}`,
			);
			break;
		case 'reveal':
			S.side = true;
			S.sideTab = 'files';
			S.file = val;
			renderSidebar();
			layout();
			break;
		case 'delete-file':
			confirmPreview(
				'Delete ' + val + '?',
				'confirm-delete:' + val,
				'This sample file would be removed. In this concept, confirming only closes its tab.',
			);
			break;
		case 'confirm-delete':
			closeDialog();
			action('close-file:' + val);
			break;
		case 'new-tab':
			menu(el, [
				['New file', 'new-file', 'file'],
				['Browser tab', 'new-browser', 'external'],
			]);
			break;
		case 'new-file':
			openFile('Untitled');
			break;
		case 'new-browser':
			openFile('Browser');
			break;
		case 'mode':
			S.mode = val;
			S.graph = false;
			S.noteBeside = false;
			renderEditor();
			break;
		case 'unified':
			S.unified = !S.unified;
			renderEditor();
			break;
		case 'graph':
			S.graph = !S.graph;
			S.noteBeside = false;
			renderEditor();
			break;
		case 'split':
			S.split = !S.split;
			renderEditor();
			break;
		case 'fold': {
			const line = el.closest('.code-line');
			let next = line.nextElementSibling;
			if (!next) {
				return;
			}
			const folded = line.dataset.folded === 'true';
			line.dataset.folded = String(!folded);
			el.textContent = folded ? '⌄' : '›';
			let n = 0;
			while (next && n++ < 3) {
				next.hidden = !folded;
				next = next.nextElementSibling;
			}
			break;
		}
		case 'ask-selection':
			S.view = 'editor';
			S.coder = true;
			S.coderTab = 'chat';
			if (!S.attachments.includes('normalize.ts:12–18')) {
				S.attachments.push('normalize.ts:12–18');
			}
			if (!S.draft.trim()) {
				S.draft = 'Check this null guard and its zero-value case.';
			}
			renderCoder();
			renderStatus();
			layout();
			$('#composer')?.focus();
			$$('[data-line]')
				.filter((e) => +e.dataset.line >= 12 && +e.dataset.line <= 18)
				.forEach((e) => e.classList.add('selected'));
			break;
		case 'review':
			S.review = true;
			S.mode = 'diff';
			S.view = 'editor';
			renderNav();
			renderEditor();
			layout();
			break;
		case 'exit-review':
			S.review = false;
			renderEditor();
			break;
		case 'review-files':
			menu(
				el,
				files.slice(0, 3).map((f) => [f, 'diff-file:' + f, 'file']),
				'Changed files',
			);
			break;
		case 'focus-comment':
			if (S.mode !== 'diff') {
				S.mode = 'diff';
				renderEditor();
			}
			$('#review-comment')?.focus();
			break;
		case 'add-comment':
			if (S.comment.trim()) {
				S.comments.push(S.comment.trim());
				S.comment = '';
				renderEditor();
			} else {
				$('#review-comment')?.focus();
			}
			break;
		case 'publish-review':
			confirmPreview(
				'Publish review?',
				'confirm-review',
				`${S.comments.length} preview comments and ${S.viewed ? '1' : '0'} viewed file. Nothing will be sent.`,
			);
			break;
		case 'confirm-review':
			closeDialog();
			notify('Review marked published in this preview only.');
			break;
		case 'shell':
			menu(
				el,
				[
					['Auto · container when available', 'set-shell:Auto', 'cube'],
					['Force host · ask first', 'set-shell:Force host', 'host'],
				],
				'Shell target (no tools connected)',
			);
			break;
		case 'set-shell':
			S.shell = val;
			renderCoder();
			break;
		case 'demo':
			runDemo(val);
			break;
		case 'noop':
			break;
		case 'trace-sync':
			detail(
				'Hugging Face trace sync',
				'Trace sync stays independent of the model provider. A real account would be configured here; this concept makes no uploads.',
			);
			break;
		case 'trace':
			openFile('trace.json');
			break;
		case 'trace-hf':
			detail(
				'Open trace on Hugging Face',
				'The current session’s hosted trace would open here. No trace has been uploaded and no external page is contacted by this preview.',
			);
			break;
		case 'move-worktree':
			inputDialog('Move session to worktree', 'atlas-zero-readings', 'save-worktree', 'Worktree directory');
			break;
		case 'save-worktree':
			closeDialog();
			notify('Session worktree updated in the preview only.');
			break;
		case 'rename-session':
			S.renameTarget = S.selectedSession;
			inputDialog('Rename session', S.title, 'save-session-rename');
			break;
		case 'rename-listed-session':
			S.renameTarget = val;
			inputDialog('Rename session', S.renamedSessions[val] || val, 'save-session-rename');
			break;
		case 'save-session-rename': {
			const name = $('#dialog-input').value.trim();
			if (name) {
				S.renamedSessions[S.renameTarget] = name;
				if (S.selectedSession === S.renameTarget) {
					S.title = name;
				}
			}
			closeDialog();
			renderSidebar();
			renderCoder();
			break;
		}
		case 'new-session':
		case 'new-isolated':
			closeDialog();
			S.coderTab = 'chat';
			S.coder = true;
			S.title = (key === 'new-isolated' ? 'New isolated session' : 'New session') + ' ' + (S.newSessions.length + 1);
			switchSession(S.title);
			S.newSessions.unshift(['Earlier', S.title, 'Just now · preview', '']);
			S.blankSession = true;
			S.attachments = [];
			S.running = false;
			S.completed = false;
			S.stopped = false;
			S.extraMessages = [];
			renderSidebar();
			renderCoder();
			layout();
			$('#composer')?.focus();
			break;
		case 'session':
			closeDialog();
			switchSession(val);
			S.title = S.renamedSessions[val] || val;
			S.blankSession = val !== 'Preserve zero-value sensor readings';
			S.extraMessages = S.blankSession
				? [
						{
							role: 'Rook',
							text:
								val === 'Reading thresholds'
									? 'Should temperature and moisture use separate alert thresholds? This is a sample question.'
									: 'This is a fictional saved session. Its full history is not simulated.',
						},
					]
				: [];
			S.coderTab = 'chat';
			S.coder = true;
			renderSidebar();
			renderCoder();
			layout();
			break;
		case 'session-menu':
			menu(el, [
				['Rename', 'rename-listed-session:' + val, 'edit'],
				['Archive', 'archive-session:' + val, 'bookmark'],
				['Delete…', 'delete-session:' + val, 'close', 'danger'],
				['Open trace', 'trace', 'code'],
				['Move to worktree', 'move-worktree', 'branch'],
			]);
			break;
		case 'archive-session':
			S.archived.add(val);
			renderSidebar();
			renderCoder();
			break;
		case 'delete-session':
			confirmPreview(
				'Delete session?',
				'confirm-session-delete:' + val,
				'The fictional session will disappear from this preview list.',
			);
			break;
		case 'confirm-session-delete':
			S.deleted.add(val);
			closeDialog();
			renderSidebar();
			renderCoder();
			break;
		case 'find':
			S.find = true;
			S.coderTab = 'chat';
			renderCoder();
			$('#transcript-search')?.focus();
			break;
		case 'find-close':
			S.find = false;
			S.findTerm = '';
			renderCoder();
			break;
		case 'find-next':
			S.findIndex++;
			updateFind();
			break;
		case 'find-prev':
			S.findIndex--;
			updateFind();
			break;
		case 'jump-latest':
			$('#transcript').scrollTop = $('#transcript').scrollHeight;
			break;
		case 'message-menu':
			menu(el, [
				['Copy message', 'copy-message:' + val, 'copy'],
				['Replay from here', 'message-replay:' + val, 'play'],
				['Edit and resend', 'message-edit:' + val, 'edit'],
				['Revert to here…', 'message-revert:' + val, 'undo'],
			]);
			break;
		case 'copy-message':
			modal(
				'Copy message',
				`<p>Select and copy the sample message below.</p><textarea class="full" rows="4" readonly>${escapeHtml(val === 'user' ? 'A moisture reading of 0 is showing as “No reading”. Keep zero valid, and add a regression test.' : 'The normalizer treats every falsy value as missing. I’m narrowing that check to null and undefined.')}</textarea>`,
			);
			break;
		case 'message-edit':
			S.draft = 'A moisture reading of 0 is showing as “No reading”. Keep zero valid, and add a regression test.';
			renderCoder();
			$('#composer')?.focus();
			break;
		case 'message-replay':
			action('go');
			break;
		case 'message-revert':
			confirmPreview(
				'Revert conversation to this point?',
				'confirm-message-revert',
				'Only the additional in-memory preview messages will be cleared.',
			);
			break;
		case 'confirm-message-revert':
			S.extraMessages = [];
			closeDialog();
			renderCoder();
			break;
		case 'go':
			saveDraft();
			if (S.draft.trim()) {
				S.extraMessages.push({ role: 'You', text: S.draft.trim() });
			}
			S.draft = '';
			S.running = true;
			S.stopped = false;
			S.completed = false;
			S.transcriptScroll = null;
			renderCoder();
			notify('Simulated run started. No model or tool was called.');
			clearTimeout(action.runTimer);
			action.runTimer = setTimeout(finishPreview, 6500);
			break;
		case 'stop':
			clearTimeout(action.runTimer);
			S.running = false;
			S.stopped = true;
			S.completed = false;
			renderCoder();
			break;
		case 'ship':
			confirmPreview(
				'Ship this change?',
				'confirm-ship',
				'In Rook this asks the agent to commit, push or publish what it held back. Here it only updates the sample task state.',
			);
			break;
		case 'confirm-ship':
			closeDialog();
			finishPreview();
			notify('Marked ready to ship in preview. Nothing committed or published.');
			break;
		case 'show-me':
			S.review = true;
			S.mode = 'diff';
			S.view = 'editor';
			renderNav();
			renderEditor();
			renderSidebar();
			layout();
			break;
		case 'later':
			saveDraft();
			if (!S.draft.trim()) {
				notify('Write a note in the composer, then choose Later.');
				$('#composer')?.focus();
				break;
			}
			S.later.push(S.draft.trim());
			S.draft = '';
			renderCoder();
			break;
		case 'later-list':
			modal(
				'Later notes',
				S.later
					.map(
						(n, i) =>
							`<div class="connection"><p>${escapeHtml(n)}</p>${btn('Move to composer', 'restore-later:' + i, 'arrow')}</div>`,
					)
					.join(''),
			);
			break;
		case 'restore-later':
			S.draft = S.later.splice(+val, 1)[0];
			closeDialog();
			renderCoder();
			break;
		case 'model':
			menu(
				el,
				[
					['Claude · balanced', 'set-model:Claude · balanced'],
					['GPT · reasoning', 'set-model:GPT · reasoning'],
					['Local · compact', 'set-model:Local · compact'],
					null,
					['Manage models…', 'settings:models', 'settings'],
				],
				'Illustrative model choices',
			);
			break;
		case 'set-model':
			S.model = val;
			renderCoder();
			break;
		case 'attach-menu':
			menu(el, [
				['Attach normalize.ts', 'attach-file:normalize.ts', 'file'],
				['Attach README.md', 'attach-file:README.md', 'file'],
				['Attach image…', 'detail:Image attachment', 'plus'],
				['/plan', 'slash:plan'],
				['/review', 'slash:review'],
			]);
			break;
		case 'attach-file':
			if (!S.attachments.includes(val)) {
				S.attachments.push(val);
			}
			S.draft = S.draft.replace(/@[^\s]*$/, '');
			renderCoder();
			$('#composer')?.focus();
			break;
		case 'slash':
			S.draft = val === 'review' ? 'Review the current changes.' : 'Show the task plan.';
			if (val === 'plan') {
				S.plan = true;
			}
			renderCoder();
			$('#composer')?.focus();
			break;
		case 'remove-attachment':
			S.attachments.splice(+val, 1);
			renderCoder();
			break;
		case 'open-attachment':
			if (S.attachments[+val].startsWith('Terminal')) {
				detail(
					'Terminal attachment',
					'PASS normalize.test.ts. Four tests passed in the fictional output. No process ran.',
				);
			} else if (S.attachments[+val].startsWith('Desk')) {
				detail(
					'Attached note excerpt',
					'Zero is a valid reading. Use null or undefined when the sensor has no value to report. Only this explicitly attached excerpt is in the preview context.',
				);
			} else {
				openFile(S.attachments[+val].split(':')[0]);
			}
			break;
		case 'bottom':
			closeDialog();
			S.bottomTab = val;
			S.terminal = true;
			S.view = 'editor';
			renderBottom();
			renderNav();
			renderSidebar();
			renderStatus();
			layout();
			break;
		case 'terminal-target':
			S.bottomTarget = val;
			renderBottom();
			break;
		case 'new-terminal':
			menu(
				el,
				[
					['Host terminal', 'terminal-target:host', 'host'],
					['Container terminal', 'terminal-target:container', 'cube'],
					['Agent terminal', 'terminal-target:agent', 'rook'],
				],
				'New terminal (sample only)',
			);
			break;
		case 'bottom-menu':
			menu(el, [
				['New terminal', 'new-terminal', 'plus'],
				['Quick host', 'terminal-target:host', 'host'],
				['Quick container', 'terminal-target:container', 'cube'],
				['Send sample selection to Rook', 'attach-terminal', 'chat'],
				['Hide', 'toggle-terminal', 'close'],
			]);
			break;
		case 'attach-terminal':
			S.attachments.push('Terminal output:4 lines');
			S.coder = true;
			S.coderTab = 'chat';
			renderCoder();
			layout();
			break;
		case 'clear-logs':
			S.logCleared = true;
			renderBottom();
			break;
		case 'add-port': {
			const p = Number($('#port-number').value);
			if (p < 1 || p > 65535 || !Number.isInteger(p)) {
				notify('Enter a port from 1 to 65535.');
				break;
			}
			S.addedPorts.push(p);
			renderBottom();
			break;
		}
		case 'container':
			modal(
				'Dev container',
				`<div class="row"><span class="dot"></span><strong>Atlas container · illustrative</strong></div><p style="margin-top:12px">Runtime and lifecycle controls stay in the status bar. No container is connected to this preview.</p><div class="row">${btn('Start', 'detail:Start container', 'play')}${btn('Restart', 'detail:Restart container', 'refresh')}${btn('Stop', 'detail:Stop container', 'stop')}${btn('Logs', 'bottom:logs', 'terminal')}</div>`,
			);
			break;
		case 'companion':
			detail(
				'Companion',
				'Pairing, devices and relay settings remain here. This visual concept does not pair a phone or expose any local service. Desk’s hosted phone web access is configured separately in Desk connections.',
			);
			break;
		case 'theme':
			menu(
				el,
				[
					['Dark', 'set-theme:dark', 'sun'],
					['Light', 'set-theme:light', 'sun'],
					['System', 'set-theme:system', 'host'],
				],
				'Appearance',
			);
			break;
		case 'theme-toggle':
			setTheme(S.theme === 'dark' ? 'light' : 'dark');
			break;
		case 'set-theme':
			setTheme(val);
			break;
		case 'connections':
			connections();
			break;
		case 'desk-host':
			inputDialog(
				'Standalone notes host',
				'https://notes.example.invalid',
				'save-desk-host',
				'Host address (illustrative only)',
			);
			break;
		case 'save-desk-host':
			closeDialog();
			notify('Host setting noted in preview only. No request sent.');
			break;
		case 'desk-sync':
			detail(
				'Desk sync preview',
				'Desktop local DB ↔ standalone notes host ↔ laptop local DB. Each computer retains an independent offline database. The phone uses the host’s web UI. No sync is running in this concept.',
			);
			break;
		case 'note':
			S.note = val;
			S.noteEditing = false;
			renderDesk();
			break;
		case 'new-note':
			inputDialog('New sample note', 'Untitled note', 'save-note-name');
			break;
		case 'save-note-name':
			S.note = $('#dialog-input').value.trim() || 'Untitled note';
			closeDialog();
			S.noteEditing = true;
			renderDesk();
			break;
		case 'edit-note':
			S.noteEditing = !S.noteEditing;
			renderDesk();
			break;
		case 'desk-beside':
			modal(
				'Open Desk beside code',
				`<p>Keep notes optional without adding a fourth permanent column.</p><p>This preview splits the editor into code and a reference note, and explicitly hides the coder to make room. Return to the task with the Coder status control or open any file.</p><div class="row">${btn('Open note, hide coder', 'confirm-desk-beside', '', 'outline')}${btn('Keep full notes', 'close-dialog')}</div>`,
			);
			break;
		case 'confirm-desk-beside':
			S.view = 'editor';
			S.coder = false;
			S.noteBeside = true;
			closeDialog();
			renderNav();
			renderSidebar();
			renderEditor();
			renderStatus();
			layout();
			break;
		case 'attach-note':
			S.attachments.push('Desk · Reading contract excerpt');
			S.view = 'editor';
			S.coder = true;
			S.coderTab = 'chat';
			S.noteBeside = false;
			renderAll();
			notify('Only the selected reference excerpt was attached. No automatic notes access.');
			break;
		case 'show-background':
			closeDialog();
			S.background = true;
			S.view = 'editor';
			S.coder = true;
			S.coderTab = 'chat';
			renderNav();
			renderSidebar();
			renderCoder();
			layout();
			break;
		case 'stop-background':
			S.background = false;
			renderCoder();
			notify('Simulated background item stopped. No process was running.');
			break;
		case 'permission':
			modal(
				'Permission sample',
				`<p>An agent requests a host command. Rook’s permission surface remains contextual, not a permanent banner.</p><pre style="font-size:13px;padding:12px;background:var(--side)">docker inspect atlas-dev</pre><p class="tiny">Illustrative request only. Nothing can execute.</p><div class="row">${btn('Allow once (preview)', 'close-dialog', '', 'outline')}${btn('Deny', 'close-dialog')}</div>`,
			);
			break;
		default:
			detail('Preview control', 'This interaction is represented visually but not connected to a real backend.');
	}
}
function setTheme(theme) {
	S.theme = theme;
	document.documentElement.dataset.theme =
		theme === 'system' ? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark') : theme;
	renderStatus();
	if (settingsOpen()) {
		renderSettings();
	}
}
function setupResize(id, variable, initial, min, invert = false, horizontal = false) {
	const el = $(id);
	let start, base;
	const max = () =>
		horizontal
			? Math.max(120, $('#main').clientHeight - 160)
			: id === '#side-resize'
				? Math.max(min, window.innerWidth - 320 - ($('#coder').hidden ? 0 : $('#coder').clientWidth) - 10)
				: Math.max(min, window.innerWidth - 320 - ($('#sidebar').hidden ? 0 : $('#sidebar').clientWidth) - 10);
	const set = (v) => {
		v = Math.round(Math.min(max(), Math.max(min, v)));
		document.documentElement.style.setProperty(variable, v + 'px');
		el.setAttribute('aria-valuenow', v);
		el.setAttribute('aria-valuemax', Math.round(max()));
	};
	el.addEventListener('pointerdown', (e) => {
		if (e.button !== 0) {
			return;
		}
		start = horizontal ? e.clientY : e.clientX;
		base = horizontal
			? $('#bottom').clientHeight
			: id === '#side-resize'
				? $('#sidebar').clientWidth
				: $('#coder').clientWidth;
		el.setPointerCapture(e.pointerId);
		el.classList.add('dragging');
		document.body.classList.add('resizing');
		e.preventDefault();
	});
	el.addEventListener('pointermove', (e) => {
		if (start === undefined) {
			return;
		}
		set(base + ((horizontal ? e.clientY : e.clientX) - start) * (invert ? -1 : 1));
	});
	const done = () => {
		if (start === undefined) {
			return;
		}
		start = undefined;
		el.classList.remove('dragging');
		document.body.classList.remove('resizing');
		if (S.mode === 'diff') {
			renderEditor();
		}
	};
	el.addEventListener('pointerup', done);
	el.addEventListener('pointercancel', done);
	el.addEventListener('lostpointercapture', done);
	el.addEventListener('dblclick', () => {
		set(initial);
		if (S.mode === 'diff') {
			renderEditor();
		}
	});
	el.addEventListener('keydown', (e) => {
		let delta = 0;
		if (horizontal) {
			if (e.key === 'ArrowUp') {
				delta = 20;
			}
			if (e.key === 'ArrowDown') {
				delta = -20;
			}
		} else {
			if (e.key === 'ArrowRight') {
				delta = invert ? -20 : 20;
			}
			if (e.key === 'ArrowLeft') {
				delta = invert ? 20 : -20;
			}
		}
		if (delta) {
			e.preventDefault();
			set(Number(el.getAttribute('aria-valuenow')) + delta);
			if (S.mode === 'diff') {
				renderEditor();
			}
		}
	});
}
function setupSplitResize() {
	const d = $('.split-divider');
	if (!d) {
		return;
	}
	let dragging = false;
	const set = (x) => {
		const p = d.parentElement;
		const percent = Math.max(25, Math.min(75, ((x - p.getBoundingClientRect().left) / p.clientWidth) * 100));
		p.children[0].style.width = percent + '%';
		p.children[2].style.width = 100 - percent + '%';
		d.setAttribute('aria-valuenow', Math.round(percent));
	};
	d.addEventListener('pointerdown', (e) => {
		dragging = true;
		d.setPointerCapture(e.pointerId);
	});
	d.addEventListener('pointermove', (e) => {
		if (dragging) {
			set(e.clientX);
		}
	});
	d.addEventListener('pointerup', () => (dragging = false));
	d.addEventListener('dblclick', () => {
		d.parentElement.children[0].style.width = '50%';
		d.parentElement.children[2].style.width = '50%';
	});
	d.addEventListener('keydown', (e) => {
		if (['ArrowLeft', 'ArrowRight'].includes(e.key)) {
			e.preventDefault();
			const p = d.parentElement;
			set(p.getBoundingClientRect().left + p.children[0].clientWidth + (e.key === 'ArrowLeft' ? -20 : 20));
		}
	});
}
document.addEventListener('click', (e) => {
	const el = e.target.closest('[data-action]');
	if (el) {
		action(el.dataset.action, el);
		return;
	}
	if (!e.target.closest('#menu')) {
		closeMenu();
	}
	if (e.target === $('#dialog')) {
		closeDialog();
	}
});
document.addEventListener('contextmenu', (e) => {
	const el = e.target.closest('[data-context]');
	if (!el) {
		return;
	}
	e.preventDefault();
	if (el.dataset.context !== 'git') {
		S.file = el.dataset.file;
	}
	const dummy = {
		dataset: { file: el.dataset.file },
		getBoundingClientRect: () => ({ left: e.clientX, bottom: e.clientY }),
	};
	if (el.dataset.context === 'git') {
		action('git-file-menu:' + el.dataset.file, dummy);
		return;
	}
	action(el.dataset.context === 'tree' ? 'tree-menu' : 'tab-menu', dummy);
});
document.addEventListener('input', (e) => {
	const el = e.target;
	if (el.id === 'composer') {
		S.draft = el.value;
		voiceSync(el.selectionStart);
		renderVoice();
		const box = $('#suggestions');
		const at = S.draft.match(/@([^\s]*)$/),
			slash = S.draft.match(/^\/(\w*)$/);
		if (at) {
			box.innerHTML = files
				.filter((f) => f.includes(at[1]))
				.map((f) => btn(f, 'attach-file:' + f, 'file'))
				.join('');
			box.hidden = !box.innerHTML;
		} else if (slash) {
			box.innerHTML = ['plan', 'review']
				.filter((s) => s.startsWith(slash[1]))
				.map((s) => btn('/' + s, 'slash:' + s))
				.join('');
			box.hidden = !box.innerHTML;
		} else {
			box.hidden = true;
		}
	}
	if (el.id === 'file-search') {
		S.fileFilter = el.value;
		const start = el.selectionStart;
		renderSidebar();
		$('#file-search').focus();
		if (start !== null) {
			$('#file-search').setSelectionRange(start, start);
		}
	}
	if (el.id === 'git-filter') {
		S.gitFilter = el.value;
		const start = el.selectionStart;
		renderSidebar();
		$('#git-filter').focus();
		if (start !== null) {
			$('#git-filter').setSelectionRange(start, start);
		}
	}
	if (el.id === 'review-comment') {
		S.comment = el.value;
	}
	if (el.id === 'transcript-search') {
		S.findTerm = el.value;
		S.findIndex = 0;
		updateFind();
	}
	if (el.classList.contains('session-search')) {
		S.sessionFilter = el.value;
		const value = el.value;
		if (S.view === 'chat') {
			renderSidebar();
		} else {
			renderCoder();
		}
		const target = $('.session-search', S.view === 'chat' ? $('#sidebar') : $('#coder'));
		target?.focus();
		if (target && target.type !== 'search') {
			target.setSelectionRange(value.length, value.length);
		}
	}
	if (el.id === 'command-search') {
		$$('.command-list button').forEach(
			(b) => (b.hidden = !b.textContent.toLowerCase().includes(el.value.toLowerCase())),
		);
	}
	if (el.id === 'note-search') {
		$$('.note-row').forEach((b) => (b.hidden = !b.textContent.toLowerCase().includes(el.value.toLowerCase())));
	}
	if (el.id === 'note-editor') {
		S.noteDraft = el.value;
	}
	if (el.id === 'log-filter') {
		$('#log-output').textContent = [
			'[demo] Language server ready',
			'[demo] TypeScript · 4 files indexed',
			'[demo] No real service is connected',
		]
			.filter((t) => t.toLowerCase().includes(el.value.toLowerCase()))
			.join('\n');
	}
});
document.addEventListener('change', (e) => {
	const el = e.target;
	if (el.id === 'viewed') {
		S.viewed = el.checked;
		renderEditor();
	}
	if (el.id === 'whitespace') {
		S.whitespace = el.checked;
		notify(
			el.checked
				? 'Whitespace-only changes ignored. This sample has no whitespace-only changes.'
				: 'Showing all sample changes.',
		);
	}
});
document.addEventListener('keydown', (e) => {
	if (e.key === 'Escape') {
		if (!$('#menu').hidden) {
			e.preventDefault();
			closeMenu();
			return;
		}
		if ($('#dialog').open) {
			if (settingsOpen()) {
				e.preventDefault();
				closeSettings();
			}
			return;
		}
		if (voiceActive()) {
			e.preventDefault();
			removeDictation();
		}
		$('#suggestions')?.setAttribute('hidden', '');
		return;
	}
	if ((e.ctrlKey || e.metaKey) && ['k', 'j', '0', 'l', '\\'].includes(e.key.toLowerCase())) {
		e.preventDefault();
		if (e.key === '0' && S.view !== 'editor') {
			S.view = 'editor';
			S.side = true;
			renderAll();
			return;
		}
		const map = { k: 'commands', j: 'toggle-terminal', 0: 'toggle-side', l: 'ask-selection', '\\': 'split' };
		action(map[e.key.toLowerCase()]);
	}
	if (e.target.id === 'composer' && e.key === 'Enter' && !e.shiftKey) {
		e.preventDefault();
		action(e.altKey ? 'later' : 'go');
	}
	if (e.target.id === 'transcript-search' && e.key === 'Enter') {
		e.preventDefault();
		action(e.shiftKey ? 'find-prev' : 'find-next');
	}
	if (!$('#menu').hidden && ['ArrowDown', 'ArrowUp'].includes(e.key)) {
		e.preventDefault();
		const all = $$('button', $('#menu'));
		const i = all.indexOf(document.activeElement);
		all[(i + (e.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
	}
});
// oxlint-disable-next-line no-unused-vars -- called from boot.js
function boot() {
	$('#dialog').addEventListener('close', () => closeMenu());
	setupResize('#side-resize', '--side-width', 260, 200);
	setupResize('#coder-resize', '--coder-width', 440, 300, true);
	setupResize('#terminal-resize', '--terminal-height', 240, 120, true, true);
	renderAll();
	// Narrow diffs adapt without removing controls or shrinking typography.
	let resizeTimer;
	window.addEventListener('resize', () => {
		clearTimeout(resizeTimer);
		resizeTimer = setTimeout(() => {
			if (S.mode === 'diff') {
				renderEditor();
			}
		}, 100);
	});
}
