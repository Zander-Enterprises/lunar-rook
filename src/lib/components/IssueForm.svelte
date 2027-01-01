<script lang="ts" module>
	import type { IssueDraft } from '../protocol';

	// Kept until it is made, also when the form is closed in between.
	const empty = (): IssueDraft => ({ repo: '', words: { title: '', body: '' }, labels: [], milestone: null });
	let draft = $state(empty());
	// Here too, so that a form that is opened again can't make it twice.
	let saving = $state(false);
</script>

<script lang="ts">
	// A new issue, beside the board. It lands in Backlog.
	import { ipc } from '../ipc';
	import { formatError, type IssueMade, type IssueOptions, type IssueRepo } from '../protocol';
	import CloseIcon from './icons/CloseIcon.svelte';

	type Props = {
		repos: IssueRepo[];
		/** The repository to begin with. */
		repo: string;
		onMade: (issue: IssueMade) => void;
		onClose: () => void;
	};
	let { repos, repo, onMade, onClose }: Props = $props();

	let options = $state.raw<IssueOptions>({ labels: [], milestones: [] });
	let problem = $state('');

	const chosen = $derived(repos.some((known) => known.id === draft.repo) ? draft.repo : repo);

	// What the repository offers. A late answer for another one is passed over.
	$effect(() => {
		const wanted = chosen;
		options = { labels: [], milestones: [] };
		ipc.issues.options(wanted).then(
			(found) => {
				if (wanted === chosen) {
					options = found;
				}
			},
			(err: unknown) => (problem = formatError(err)),
		);
	});

	function chooseRepo(id: string) {
		draft.repo = id;
		// Another repository has other ones.
		draft.labels = [];
		draft.milestone = null;
		problem = '';
	}

	function toggle(label: string) {
		draft.labels = draft.labels.includes(label)
			? draft.labels.filter((known) => known !== label)
			: [...draft.labels, label];
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (saving || draft.words.title.trim() === '') {
			return;
		}
		saving = true;
		problem = '';
		try {
			const issue = await ipc.issues.create({ ...$state.snapshot(draft), repo: chosen });
			draft = empty();
			onMade(issue);
		} catch (err) {
			problem = formatError(err);
		}
		saving = false;
	}

	const focus = (node: HTMLElement) => node.focus();
</script>

<form class="panel" aria-label="New issue" onsubmit={(event) => void save(event)}>
	<header>
		<h2>New issue</h2>
		<button type="button" class="icon" title="Close. What you wrote stays." aria-label="Close" onclick={onClose}>
			<CloseIcon size={15} />
		</button>
	</header>
	<div class="fields" inert={saving}>
		{#if repos.length > 1}
			<label>
				Repository
				<select value={chosen} onchange={(event) => chooseRepo(event.currentTarget.value)}>
					{#each repos as known (known.id)}
						<option value={known.id}>{known.name}</option>
					{/each}
				</select>
			</label>
		{/if}
		<label>
			Title
			<input bind:value={draft.words.title} placeholder="What is true when it is done?" use:focus required />
		</label>
		<label class="grow">
			Description
			<textarea bind:value={draft.words.body} placeholder="Why, what, and done when"></textarea>
		</label>
		{#if options.labels.length > 0}
			<fieldset>
				<legend>Labels</legend>
				{#each options.labels as label (label.name)}
					<label class="label">
						<input type="checkbox" checked={draft.labels.includes(label.name)} onchange={() => toggle(label.name)} />
						{label.name}
					</label>
				{/each}
			</fieldset>
		{/if}
		{#if options.milestones.length > 0}
			<label>
				Milestone
				<select
					value={draft.milestone ?? ''}
					onchange={(event) => (draft.milestone = event.currentTarget.value === '' ? null : event.currentTarget.value)}
				>
					<option value="">None</option>
					{#each options.milestones as milestone (milestone)}
						<option>{milestone}</option>
					{/each}
				</select>
			</label>
		{/if}
		{#if problem !== ''}
			<p class="problem" role="alert">{problem}</p>
		{/if}
	</div>
	<footer>
		<button type="submit" class="main" disabled={saving || draft.words.title.trim() === ''}>
			{saving ? 'Saving…' : 'Create issue'}
		</button>
	</footer>
</form>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		border-left: 1px solid var(--m-border);
		background: var(--m-bg);
	}
	header,
	footer {
		display: flex;
		align-items: center;
		gap: var(--m-space-2);
		padding: var(--m-space-3) var(--m-space-4);
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: var(--m-text-lg);
		font-weight: 600;
	}
	.fields {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--m-space-3);
		min-height: 0;
		padding: 0 var(--m-space-4);
		overflow: auto;
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--m-space-1);
		color: var(--m-fg-muted);
	}
	.grow {
		flex: 1 0 200px;
	}
	input:not([type]),
	select,
	textarea {
		box-sizing: border-box;
		width: 100%;
		min-height: 32px;
		padding: var(--m-space-1) var(--m-space-2);
		border: 1px solid var(--m-border);
		border-radius: var(--m-radius-sm);
		background: var(--m-bg-1);
		color: var(--m-fg);
		font: inherit;
	}
	textarea {
		flex: 1;
		line-height: 1.5;
		resize: none;
	}
	fieldset {
		display: flex;
		flex-wrap: wrap;
		gap: var(--m-space-1) var(--m-space-3);
		max-height: 120px;
		margin: 0;
		padding: 0;
		border: 0;
		overflow: auto;
	}
	legend {
		padding: 0 0 var(--m-space-1);
		color: var(--m-fg-muted);
	}
	.label {
		flex-direction: row;
		align-items: center;
		color: var(--m-fg);
	}
	.problem {
		margin: 0;
		color: var(--m-danger);
		overflow-wrap: anywhere;
	}
	.icon,
	.main {
		display: inline-flex;
		align-items: center;
		height: 32px;
		padding: 0 var(--m-space-3);
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-sm);
		background: none;
		color: var(--m-fg);
		font: inherit;
		cursor: pointer;
	}
	.icon {
		padding: 0 var(--m-space-2);
		border-color: transparent;
		color: var(--m-fg-muted);
	}
	.main:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.icon:hover,
	.main:not(:disabled):hover {
		background: var(--m-wash-hover);
	}
</style>
