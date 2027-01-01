// Git mockup: file-first sidebar, a proposed commit editor tab, and simulated repository states. No Git runs.
const COMMIT_TAB = 'Commit changes',
	MERGE_TAB = 'Merge conflict';
const DIRS = { 'normalize.ts': 'src', 'normalize.test.ts': 'src', 'reading.ts': 'src', 'README.md': '' };
const SAMPLE_CHANGES = ['normalize.ts', 'normalize.test.ts', 'reading.ts'];
const HISTORY = [
	['c4d18f2', 'Add sensor calibration'],
	['98bd4a1', 'Define garden reading contract'],
];
const CONFLICT_TEXT =
	'<<<<<<< HEAD\n  if (value == null) {\n=======\n  if (value === undefined || value === null) {\n>>>>>>> main\n    return null;\n  }';
const repo = {
	state: 'normal',
	published: true,
	ahead: 1,
	behind: 0,
	behindMain: 2,
	failNext: false,
	error: '',
	success: '',
	undo: null,
	commits: [],
	compare: 'HEAD',
	previousBranch: 'main',
	conflicts: {},
	conflictFile: '',
	conflictText: {},
	markerWarning: false,
	excludedHunks: new Set(),
};
S.changes = [...SAMPLE_CHANGES];

const included = () => S.changes.filter((file) => S.gitIncluded.has(file));
const plural = (count, noun) => `${count} ${noun}${count === 1 ? '' : 's'}`;
const unresolved = () => Object.values(repo.conflicts).filter((done) => !done).length;
const merging = () => repo.state === 'conflict';
const detached = () => repo.state === 'detached';
const upstreamName = () => 'origin/' + S.branch;
const upstreamText = () =>
	detached()
		? 'Detached HEAD · cannot publish'
		: repo.state === 'unknown'
			? 'Tracking unknown'
			: !repo.published
				? 'Unpublished branch'
				: repo.ahead || repo.behind
					? `${upstreamName()} · ${repo.ahead} ahead, ${repo.behind} behind`
					: `${upstreamName()} · up to date`;

function syncControl() {
	if (detached()) {
		return '<span class="hint">Publishing needs a branch.</span>';
	}
	if (repo.state === 'unknown') {
		return btn('Sync changes · tracking unknown', 'sync', 'refresh', 'outline');
	}
	if (!repo.published) {
		return btn('Publish branch', 'publish-branch', 'cloud', 'outline');
	}
	if (!repo.ahead && !repo.behind) {
		return '<span class="hint">✓ Up to date</span>';
	}
	return btn(
		`Sync changes · ${repo.behind ? '↓' + repo.behind + ' ' : ''}${repo.ahead ? '↑' + repo.ahead : ''}`,
		'sync',
		'refresh',
		'outline',
	);
}
function compareSelect(id) {
	return `<select id="${id}" data-compare aria-label="Comparison base">${[
		['HEAD', 'Working tree · HEAD'],
		['main', 'Working tree · main'],
		['previous', 'Working tree · previous commit'],
	]
		.map(([value, label]) => `<option value="${value}" ${repo.compare === value ? 'selected' : ''}>${label}</option>`)
		.join('')}</select>`;
}
function changeRow(file) {
	const conflict = file in repo.conflicts && !repo.conflicts[file];
	const hunks = repo.excludedHunks.has(file);
	return `<div class="git-file ${S.file === file ? 'active' : ''}" data-context="git" data-file="${file}"><label class="hit"><input type="checkbox" data-include="${file}" ${hunks ? 'data-partial' : ''} aria-label="Include ${file} in commit" ${S.gitIncluded.has(file) ? 'checked' : ''}></label>${btn(`<span class="name">${file}</span><span class="detail">${DIRS[file] || 'project root'}${hunks ? ' · partly included' : ''}${conflict ? ' · conflicted' : ''}</span>`, (conflict ? 'resolve:' : 'diff-file:') + file, '', 'file-open', `title="${DIRS[file] ? DIRS[file] + '/' : ''}${file}"`)}<span class="status ${conflict ? 'danger' : 'gold'}" aria-label="${conflict ? 'Conflicted' : 'Modified'}">${conflict ? '!' : 'M'}</span>${ib('Actions for ' + file, 'git-file-menu:' + file, 'more')}</div>`;
}
function changesPane() {
	if (repo.state === 'loading') {
		return '<div class="empty-state" role="status">Reading changes… (simulated)</div>';
	}
	if (repo.state === 'error') {
		return `<div class="empty-state"><span class="danger">Could not read changes (simulated).</span><br>${btn('Retry', 'repo:normal', 'refresh', 'outline')}</div>`;
	}
	const shown = S.changes
		.filter((file) => file.toLowerCase().includes(S.gitFilter.toLowerCase()))
		.toSorted((a, b) => (b in repo.conflicts) - (a in repo.conflicts));
	const empty = S.changes.length ? 'No files match this filter.' : 'No changes. The working tree is clean.';
	return `<div class="git-context">${compareSelect('git-compare')}${btn('Review changes', 'review', 'eye', 'outline')}<input id="git-filter" type="search" placeholder="Filter changes" aria-label="Filter changes" value="${escapeHtml(S.gitFilter)}"></div><div class="git-count"><label class="hit"><input type="checkbox" id="include-all" aria-label="Include all files" ${S.changes.length && included().length === S.changes.length ? 'checked' : ''} ${included().length && included().length < S.changes.length ? 'data-partial' : ''}></label><span>${included().length} of ${S.changes.length} included</span></div><div class="git-list">${shown.map(changeRow).join('') || `<div class="empty-state">${empty}</div>`}</div>`;
}
function historyPane() {
	const commits = [...repo.commits, ...HISTORY].filter(([, title]) =>
		title.toLowerCase().includes((repo.historyFilter || '').toLowerCase()),
	);
	return `<div class="git-context"><input id="history-filter" type="search" placeholder="Filter history" aria-label="Filter history" value="${escapeHtml(repo.historyFilter || '')}"></div><div class="git-list">${repo.undo ? `<div class="notice">${btn('Undo local commit', 'undo-commit', 'undo', 'outline')}<span class="hint">Your files are kept.</span></div>` : ''}${repo.state === 'empty' ? '<div class="empty-state">No commits yet.</div>' : commits.map(([hash, title]) => btn(`<span class="name">${escapeHtml(title)}</span><span class="detail">${hash} · sample commit</span>`, 'history:' + hash, '', 'file-open history-row')).join('')}</div>`;
}
function gitFooter() {
	if (merging()) {
		return `<div class="git-footer"><strong class="gold">${icon('warning')} Merge in progress · ${unresolved()} unresolved</strong>${btn('Resolve conflicts', 'resolve:', 'code', 'outline', unresolved() ? '' : 'disabled')}${btn('Commit merge…', 'commit-tab', 'check', 'primary', unresolved() ? 'disabled title="Resolve every conflict first"' : '')}${btn('Abort merge…', 'abort-merge', '', 'danger')}</div>`;
	}
	return `<div class="git-footer">${btn(`Commit ${plural(included().length, 'file')}…`, 'commit-tab', 'check', 'primary')}<div class="git-remote">${syncControl()}${repo.behindMain ? btn(`Update from main · ${repo.behindMain}`, 'update-main', 'arrow') : ''}</div></div>`;
}
// oxlint-disable-next-line no-unused-vars -- called from script.js
function gitMarkup() {
	if (repo.state === 'none') {
		return `<div class="git-pane"><div class="empty-state">This folder is not a Git repository.<br>${btn('Back to sample repo', 'repo:normal', 'refresh', 'outline')}</div></div>`;
	}
	const branch = detached() ? 'HEAD at c4d18f2' : S.branch;
	return `<div class="git-pane"><div class="git-branch"><div class="row">${btn(`<span class="clip">${escapeHtml(branch)}</span>${icon('down')}`, 'git-menu', 'branch', 'grow', `title="${escapeHtml(branch)}" aria-label="Branch ${escapeHtml(branch)}"`)}${ib('Branch actions', 'git-menu', 'more')}</div>${btn('worktrees / zero-readings', 'detail:Open worktree', 'folder', 'worktree-line')}<div class="upstream" title="${escapeHtml(upstreamText())}">${escapeHtml(upstreamText())}</div>${repo.error ? `<div class="danger" role="alert">${escapeHtml(repo.error)}</div>` : ''}</div><div class="git-tabs">${btn('Changes', 'git-tab:changes', '', S.gitTab === 'changes' ? 'active' : '', `aria-pressed="${S.gitTab === 'changes'}"`)}${btn('History', 'git-tab:history', '', S.gitTab === 'history' ? 'active' : '', `aria-pressed="${S.gitTab === 'history'}"`)}<span class="spacer"></span>${ib('Fetch', 'fetch', 'refresh')}</div>${S.gitTab === 'history' ? historyPane() : changesPane()}${gitFooter()}</div>`;
}

// Why the commit button is unavailable; empty when it is.
function commitBlocker() {
	if (merging()) {
		return unresolved() ? `Resolve ${plural(unresolved(), 'conflict')} first.` : '';
	}
	if (repo.compare !== 'HEAD') {
		return 'This comparison is for review only.';
	}
	if (repo.commitMode === 'amend') {
		return included().length || S.gitMessage.trim() ? '' : 'Include a file or write a new message.';
	}
	if (!included().length) {
		return 'Include at least one file in the sidebar.';
	}
	if (!S.gitMessage.trim()) {
		return 'Write a summary.';
	}
	if (repo.commitMode === 'new' && !(repo.newBranch || '').trim()) {
		return 'Name the new branch.';
	}
	return '';
}
// oxlint-disable-next-line no-unused-vars -- called from script.js
function commitMarkup() {
	const mode = repo.commitMode || 'normal',
		blocker = commitBlocker(),
		count = included().length;
	const modeButton = (value, label) =>
		`<label><input type="radio" name="commit-mode" value="${value}" ${mode === value ? 'checked' : ''}>${label}</label>`;
	return `<div class="commit-page"><h2>Commit changes</h2><p class="hint">Proposed workflow for review: today this form lives in the sidebar.</p>
 ${repo.success ? `<div class="notice success" role="status"><strong>✓ ${escapeHtml(repo.success)}</strong><div class="row wrap">${syncControl()}${repo.undo ? btn('Undo local commit', 'undo-commit', 'undo') : ''}</div><span class="hint">Nothing was pushed. Undo keeps your files.</span></div>` : ''}
 <p class="target">Target: <strong>${escapeHtml(detached() ? 'detached HEAD at c4d18f2' : S.branch)}</strong> · worktrees / zero-readings</p>
 <div class="row wrap"><span>${plural(count, 'file')} selected${count ? ': ' + included().join(', ') : ''}</span>${btn('Review selected', 'review', 'eye', 'outline', count ? '' : 'disabled')}</div>
 <label for="commit-message">Summary</label><textarea id="commit-message" rows="2" placeholder="${mode === 'amend' ? 'Empty keeps the old message' : 'What changed and why'}">${escapeHtml(S.gitMessage)}</textarea>
 <details id="commit-more" ${repo.showDescription || S.gitDescription ? 'open' : ''}><summary>Add description</summary><textarea id="commit-description" rows="4" aria-label="Commit description">${escapeHtml(S.gitDescription)}</textarea></details>
 <div class="row wrap">${btn('Suggest message', 'suggest', 'rook', 'outline')}<span class="hint">A fixed sample, not a model.</span></div>
 ${merging() ? '' : `<fieldset><legend>Commit mode</legend>${modeButton('normal', 'Normal commit')}${modeButton('amend', 'Amend last commit')}${modeButton('new', 'Commit on new branch')}</fieldset>`}
 ${mode === 'amend' && !merging() ? `<div class="notice">Amends <code>${(repo.commits[0] || HISTORY[0]).join('</code> “')}”. A summary replaces its message; empty keeps it.</div>` : ''}
 ${mode === 'new' && !merging() ? `<label for="new-branch-name">New branch name</label><div class="row wrap"><input id="new-branch-name" class="grow" value="${escapeHtml(repo.newBranch || '')}" placeholder="fix/…">${btn('Suggest branch name', 'suggest-branch', 'branch', 'outline')}</div>` : ''}
 ${repo.commitError ? `<div class="field-error" role="alert">${escapeHtml(repo.commitError)} ${btn('Retry', 'commit', 'refresh', 'outline')}</div>` : ''}
 <div class="row wrap commit-actions">${btn(merging() ? 'Commit merge' : mode === 'amend' ? 'Amend commit' : `Commit ${plural(count, 'file')}`, 'commit', 'check', 'primary', blocker ? 'disabled' : '')}${merging() ? '' : ib('Combined commit actions', 'commit-menu', 'down', blocker ? 'disabled' : '')}${btn('Cancel', 'commit-cancel', '', 'outline')}</div>
 <p class="hint" id="commit-blocker">${blocker}</p>${repo.compare !== 'HEAD' && !merging() ? btn('Compare with HEAD to commit', 'compare-head', 'undo', 'outline') : ''}</div>`;
}
// Update the gate while typing, without redrawing the field under the caret.
function updateCommitGate() {
	const blocker = commitBlocker(),
		label = $('#commit-blocker');
	if (!label) {
		return;
	}
	label.textContent = blocker;
	$$('.commit-actions [data-action="commit"], .commit-actions [data-action="commit-menu"]').forEach(
		(button) => (button.disabled = !!blocker),
	);
}
// oxlint-disable-next-line no-unused-vars -- called from script.js
function historyMarkup() {
	const [hash, title] = [...repo.commits, ...HISTORY].find((entry) => entry[0] === repo.historyHash) || HISTORY[0];
	return `<div class="commit-page"><h2>${escapeHtml(title)}</h2><p class="hint">${hash} · fictional commit detail</p><p>Changes to the garden reading pipeline.</p>${repo.undo && repo.commits[0]?.[0] === hash ? btn('Undo local commit', 'undo-commit', 'undo', 'outline') : ''}</div>`;
}
// oxlint-disable-next-line no-unused-vars -- called from script.js
function mergeMarkup() {
	const file = repo.conflictFile;
	return `<div class="commit-page"><h2>Resolve ${escapeHtml(file)}</h2><div class="row wrap">${btn('Accept current', 'accept:current', '', 'outline')}${btn('Accept incoming', 'accept:incoming', '', 'outline')}${btn('Accept both', 'accept:both', '', 'outline')}</div><textarea id="conflict-text" rows="10" class="mono" aria-label="Conflicted text" spellcheck="false">${escapeHtml(repo.conflictText[file] ?? CONFLICT_TEXT)}</textarea>${repo.markerWarning ? `<div class="notice" role="alert">Conflict markers remain in this file.<div class="row">${btn('Stage anyway', 'stage:force', '', 'outline danger')}</div></div>` : ''}<div class="row wrap">${btn('Save and stage', 'stage:', 'check', 'primary')}</div></div>`;
}

function showGit() {
	renderSidebar();
	renderStatus();
	if ([COMMIT_TAB, MERGE_TAB].includes(S.file) || S.review || S.mode === 'diff') {
		renderEditor();
	}
	renderCoder();
}
function openCommitTab() {
	repo.success = '';
	repo.commitError = '';
	S.review = false;
	openFile(COMMIT_TAB);
	$('#commit-message')?.focus();
}
function snapshot() {
	return {
		changes: [...S.changes],
		included: new Set(S.gitIncluded),
		ahead: repo.ahead,
		branch: S.branch,
		published: repo.published,
		commits: [...repo.commits],
		message: S.gitMessage,
		description: S.gitDescription,
	};
}
function commit() {
	if (commitBlocker()) {
		return updateCommitGate();
	}
	if (repo.failNext) {
		repo.failNext = false;
		repo.commitError = 'Commit failed (simulated): a commit hook rejected it. Your draft and selection are kept.';
		return renderEditor();
	}
	const amend = repo.commitMode === 'amend' && !merging(),
		before = snapshot();
	const title = S.gitMessage.trim() || (merging() ? 'Merge main' : (repo.commits[0] || HISTORY[0])[1]);
	if (repo.commitMode === 'new' && !merging()) {
		S.branch = repo.newBranch.trim();
		repo.published = false;
		repo.ahead = 0;
	}
	S.changes = merging() ? [] : S.changes.filter((file) => !S.gitIncluded.has(file) || repo.excludedHunks.has(file));
	repo.commits = [['e7a' + (1000 + repo.commits.length), title], ...repo.commits.slice(amend ? 1 : 0)];
	if (repo.published && !amend) {
		repo.ahead++;
	}
	const wasMerge = merging();
	Object.assign(repo, {
		state: wasMerge ? 'normal' : repo.state,
		conflicts: {},
		undo: wasMerge ? null : before,
		success: 'Committed in preview',
		commitError: '',
		commitMode: 'normal',
	});
	S.gitMessage = '';
	S.gitDescription = '';
	showGit();
}
function undoCommit() {
	const before = repo.undo;
	if (!before) {
		return;
	}
	Object.assign(repo, {
		ahead: before.ahead,
		published: before.published,
		commits: before.commits,
		undo: null,
		success: '',
	});
	Object.assign(S, {
		changes: before.changes,
		gitIncluded: before.included,
		branch: before.branch,
		gitMessage: before.message,
		gitDescription: before.description,
	});
	showGit();
	notify('Preview commit undone. Files are kept.');
}
function confirmRemote(title, action, body) {
	confirmPreview(title, action, body);
}
function syncAction() {
	if (repo.behind && repo.ahead) {
		return confirmRemote(
			'Rebase before pushing?',
			'confirm-rebase',
			`Rebase ${plural(repo.ahead, 'commit')} on ${S.branch} onto ${upstreamName()} (${repo.behind} new). Nothing is pushed until you sync again.`,
		);
	}
	const what = repo.behind
		? `Pull ${plural(repo.behind, 'commit')} from ${upstreamName()} into ${S.branch}.`
		: repo.state === 'unknown'
			? `Fetch, then push or pull ${S.branch} against ${upstreamName()}.`
			: `Push ${plural(repo.ahead, 'commit')} from ${S.branch} to ${upstreamName()}.`;
	confirmRemote('Sync changes?', 'confirm-sync', what);
}
function setRepo(state) {
	const presets = {
		normal: [true, 1, 0, 2],
		unpublished: [false, 0, 0, 2],
		diverged: [true, 1, 2, 2],
		behind: [true, 0, 2, 0],
		conflict: [true, 0, 0, 0],
		empty: [true, 0, 0, 0],
	};
	const [published, ahead, behind, behindMain] = presets[state] || presets.normal;
	Object.assign(repo, {
		state,
		published,
		ahead,
		behind,
		behindMain,
		error: '',
		success: '',
		commitError: '',
		undo: null,
		compare: 'HEAD',
		conflicts: {},
		conflictText: {},
		markerWarning: false,
	});
	S.changes = state === 'empty' ? [] : [...SAMPLE_CHANGES];
	S.gitIncluded = new Set(S.changes);
	repo.excludedHunks.clear();
	if (state !== 'conflict') {
		return;
	}
	repo.conflicts = { 'normalize.ts': false, 'reading.ts': false };
}
function gitMenu(anchor) {
	const items = [
		['Switch to main', 'switch:main', 'branch'],
		[`Switch back to ${repo.previousBranch}`, 'switch-back', 'undo'],
		['New branch…', 'new-branch-dialog', 'plus'],
		['Open worktree', 'detail:Open worktree', 'folder'],
		null,
	];
	if (!merging()) {
		items.push(
			['Fetch', 'fetch', 'refresh'],
			['Publish branch…', 'publish-branch', 'cloud'],
			['Sync changes…', 'sync', 'refresh'],
			['Update from main…', 'update-main', 'arrow'],
		);
	}
	items.push(['Pull request · open or create', 'detail:Pull request', 'external'], null, [
		'Revert all changes…',
		'revert-all',
		'undo',
		'danger',
	]);
	menu(anchor, items, S.branch);
}
function switchBranch(name) {
	if (name !== S.branch) {
		repo.previousBranch = S.branch;
	}
	S.branch = name;
	showGit();
	notify('Preview branch selected. No Git command ran.');
}
Object.assign(handlers, {
	'git-tab': (tab) => {
		S.gitTab = tab;
		renderSidebar();
	},
	'git-menu': (_, el) => gitMenu(el),
	'git-file-menu': (file, el) =>
		menu(
			el,
			[
				['Open diff', 'diff-file:' + file, 'code'],
				['Open source', 'file:' + file, 'file'],
				['Copy path', 'copy-path:' + file, 'copy'],
				null,
				['Revert changes…', 'revert-file:' + file, 'undo', 'danger'],
			],
			file,
		),
	switch: switchBranch,
	'switch-back': () => switchBranch(repo.previousBranch),
	'select-branch': switchBranch,
	'branch-default': () => switchBranch('main'),
	'branch-back': () => switchBranch(repo.previousBranch),
	'save-branch': () => {
		const name = $('#dialog-input').value.trim();
		closeDialog();
		if (name) {
			switchBranch(name);
		}
	},
	'commit-tab': openCommitTab,
	commit,
	'commit-cancel': () => action('close-file:' + COMMIT_TAB),
	'commit-menu': (_, el) =>
		menu(el, [
			repo.published
				? ['Commit and sync…', 'commit-then:sync', 'refresh']
				: ['Commit and publish…', 'commit-then:publish', 'cloud'],
		]),
	'commit-then': (kind) =>
		confirmRemote(
			kind === 'sync' ? 'Commit and sync?' : 'Commit and publish?',
			'confirm-commit-then:' + kind,
			`Commit ${plural(included().length, 'file')} on ${repo.commitMode === 'new' ? repo.newBranch : S.branch}, then ${kind} to origin.`,
		),
	'confirm-commit-then': (kind) => {
		closeDialog();
		commit();
		if (!repo.success) {
			return;
		}
		Object.assign(repo, { published: true, ahead: 0, behind: 0, undo: null });
		repo.success = `Committed and ${kind === 'sync' ? 'synced' : 'published'} in preview`;
		showGit();
	},
	'undo-commit': undoCommit,
	'compare-head': () => {
		repo.compare = 'HEAD';
		renderEditor();
		renderSidebar();
	},
	suggest: () => {
		S.gitMessage = 'fix: preserve zero-value sensor readings';
		S.gitDescription = 'Treat only null and undefined as absent. Add a zero-value regression test.';
		renderEditor();
	},
	'suggest-branch': () => {
		repo.newBranch = 'fix/preserve-zero-values';
		renderEditor();
	},
	history: (hash) => {
		repo.historyHash = hash;
		openFile('History');
	},
	fetch: () => {
		repo.error = '';
		if (repo.failNext) {
			repo.failNext = false;
			repo.error = 'Fetch failed (simulated). Retry from the fetch button.';
			return renderSidebar();
		}
		renderSidebar();
		notify('Fetch preview complete. No remote was contacted.');
	},
	sync: syncAction,
	'publish-branch': () =>
		detached()
			? notify('Detached HEAD: create a branch before publishing.')
			: confirmRemote(
					'Publish branch?',
					'confirm-publish',
					`Push ${S.branch} to a new branch ${upstreamName()} and track it.`,
				),
	'update-main': () =>
		confirmRemote(
			'Update from main?',
			'confirm-update',
			`Merge main into ${S.branch}. You stay on ${S.branch}; nothing is pushed.`,
		),
	'confirm-publish': () => {
		closeDialog();
		Object.assign(repo, { published: true, ahead: 0, undo: null, success: repo.success && 'Published in preview' });
		showGit();
	},
	'confirm-rebase': () => {
		closeDialog();
		Object.assign(repo, { behind: 0, state: 'normal', undo: null });
		showGit();
		notify('Rebased in preview. Not pushed yet: Sync again to push.');
	},
	'confirm-sync': () => {
		closeDialog();
		Object.assign(repo, {
			ahead: 0,
			behind: 0,
			state: 'normal',
			undo: null,
			success: repo.success && 'Synced in preview',
		});
		showGit();
	},
	'confirm-update': () => {
		closeDialog();
		if (repo.behindMain) {
			repo.ahead++;
		}
		repo.behindMain = 0;
		showGit();
		notify('Merged main in preview. Nothing was pushed.');
	},
	'revert-all': () =>
		confirmPreview(
			'Revert all changes?',
			'confirm-revert:*',
			`Discards ${plural(S.changes.length, 'changed file')} on ${S.branch}: ${S.changes.join(', ') || 'none'}.`,
		),
	'revert-file': (file) =>
		confirmPreview(
			'Revert changes?',
			'confirm-revert:' + (file || S.file),
			`Discards the changes in ${file || S.file} on ${S.branch}.`,
		),
	'confirm-revert': (file) => {
		closeDialog();
		S.changes = file === '*' ? [] : S.changes.filter((f) => f !== file);
		showGit();
		notify('Reverted in preview only. No file was modified.');
	},
	'abort-merge': () =>
		confirmPreview(
			'Abort the merge?',
			'confirm-abort',
			`Returns ${S.branch} to its state before merging main. Resolutions are discarded.`,
		),
	'confirm-abort': () => {
		closeDialog();
		setRepo('normal');
		action('close-file:' + MERGE_TAB);
		showGit();
	},
	resolve: (file) => {
		repo.conflictFile = file || Object.keys(repo.conflicts).find((name) => !repo.conflicts[name]);
		repo.markerWarning = false;
		openFile(MERGE_TAB);
		renderSidebar();
	},
	accept: (side) => {
		const lines = { current: '  if (value == null) {', incoming: '  if (value === undefined || value === null) {' };
		repo.conflictText[repo.conflictFile] =
			(side === 'both' ? lines.current + '\n' + lines.incoming : lines[side]) + '\n    return null;\n  }';
		repo.markerWarning = false;
		renderEditor();
	},
	stage: (force) => {
		if (!force && /^(<<<<<<<|=======|>>>>>>>)/m.test(repo.conflictText[repo.conflictFile] ?? CONFLICT_TEXT)) {
			repo.markerWarning = true;
			return renderEditor();
		}
		repo.conflicts[repo.conflictFile] = true;
		repo.markerWarning = false;
		const next = Object.keys(repo.conflicts).find((name) => !repo.conflicts[name]);
		if (next) {
			repo.conflictFile = next;
		}
		showGit();
		if (!next) {
			openCommitTab();
		}
	},
	repo: (state) => {
		closeDialog();
		setRepo(state);
		S.view = 'editor';
		S.side = true;
		S.sideTab = 'git';
		S.gitTab = 'changes';
		if ([COMMIT_TAB, MERGE_TAB].includes(S.file)) {
			S.file = 'normalize.ts';
		}
		renderAll();
	},
});

document.addEventListener('change', (e) => {
	const el = e.target;
	if (el.dataset.include) {
		if (el.checked) {
			S.gitIncluded.add(el.dataset.include);
		} else {
			S.gitIncluded.delete(el.dataset.include);
		}
		repo.excludedHunks.delete(el.dataset.include);
		showGit();
		$(`[data-include="${el.dataset.include}"]`)?.focus();
	}
	if (el.id === 'include-all') {
		S.changes.forEach((file) => (el.checked ? S.gitIncluded.add(file) : S.gitIncluded.delete(file)));
		repo.excludedHunks.clear();
		showGit();
		$('#include-all')?.focus();
	}
	if (el.dataset.hunk) {
		const boxes = $$('[data-hunk]'),
			some = boxes.some((box) => box.checked),
			all = boxes.every((box) => box.checked);
		repo.excludedHunks[some && !all ? 'add' : 'delete'](S.file);
		S.gitIncluded[some ? 'add' : 'delete'](S.file);
		repo.hunks = boxes.map((box) => box.checked);
		renderSidebar();
	}
	if (el.hasAttribute('data-compare')) {
		repo.compare = el.value;
		renderSidebar();
		renderEditor();
		$('#' + el.id)?.focus();
	}
	if (el.name === 'commit-mode') {
		repo.commitMode = el.value;
		renderEditor();
		$(`[name="commit-mode"][value="${el.value}"]`).focus();
	}
});
document.addEventListener('input', (e) => {
	const el = e.target;
	if (el.id === 'commit-message') {
		S.gitMessage = el.value;
		updateCommitGate();
	}
	if (el.id === 'commit-description') {
		S.gitDescription = el.value;
	}
	if (el.id === 'new-branch-name') {
		repo.newBranch = el.value;
		updateCommitGate();
	}
	if (el.id === 'conflict-text') {
		repo.conflictText[repo.conflictFile] = el.value;
	}
	if (el.id === 'history-filter') {
		repo.historyFilter = el.value;
		const at = el.selectionStart;
		renderSidebar();
		$('#history-filter').focus();
		$('#history-filter').setSelectionRange(at, at);
	}
});
document.addEventListener(
	'toggle',
	(e) => {
		if (e.target.id === 'commit-more') {
			repo.showDescription = e.target.open;
		}
	},
	true,
);
