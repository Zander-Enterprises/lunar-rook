<script lang="ts">
	// One changed file with a checkbox for each hunk and line, for the next
	// commit (ADR 0157).
	import { workspace, type OpenFile } from '../state.svelte';
	import { ipc } from '../ipc';
	import { formatError } from '../protocol';
	import { reviewLines, type Review, type Line } from '../gitSelection.svelte';
	let { file }: { file: OpenFile } = $props();
	let review = $state.raw<Review | null>(null);
	let message = $state('');
	const split = $derived(workspace.diffLayout === 'split');
	const pick = $derived(workspace.gitSelection.get(file.path));
	const stale = $derived(
		pick && review && (pick.review.base !== review.base || pick.review.working !== review.working),
	);
	const additions = $derived(review?.rows.filter((l) => l.kind === '+').length ?? 0);
	const deletions = $derived(review?.rows.filter((l) => l.kind === '-').length ?? 0);
	const included = (l: Line) => pick === undefined || !!pick?.ids.has(l.id);
	$effect(() => {
		const path = file.path;
		const folder = workspace.activeFolderPath;
		// Read again whenever the saved file or the last commit changes.
		void file.text;
		void file.isDeleted;
		const head = workspace.gitBranch.headShortSha;
		let active = true;
		review = null;
		message = 'Loading changes…';
		if (folder === null) {
			return;
		}
		// Both from Git, which may store other line endings than the disk has.
		void ipc.fs
			.gitReviewText(folder, path)
			.then(({ base, working }) => {
				if (!active || head !== workspace.gitBranch.headShortSha) {
					return;
				}
				if ((base?.length ?? 0) + (working?.length ?? 0) < 1_000_000) {
					review = reviewLines(base, working);
				}
				message = review
					? 'No line changes. Use the file checkbox for metadata changes.'
					: 'Use the file checkbox for this large diff.';
			})
			.catch((err: unknown) => {
				if (active) {
					message = formatError(err);
				}
			});
		return () => {
			active = false;
		};
	});
	function change(lines: Line[], on: boolean) {
		if (review && !stale) {
			workspace.gitSelection.change(file.path, review, lines, on);
		}
	}
	function pairs(lines: Line[]) {
		const rows: { left?: Line; right?: Line }[] = [];
		let cursor = 0;
		for (const line of lines) {
			if (line.kind === ' ') {
				rows.push({ left: line, right: line });
				cursor = rows.length;
			} else if (line.kind === '-') {
				rows.push({ left: line });
			} else {
				const row = rows[cursor++];
				if (row) {
					row.right = line;
				} else {
					rows.push({ right: line });
				}
			}
		}
		return rows;
	}
</script>

{#snippet lineCell(line: Line | undefined, left = false)}
	<div class="line" class:add={line?.kind === '+'} class:del={line?.kind === '-'}>
		{#if line}
			<span
				>{#if line.kind !== ' '}<input
						disabled={!!stale}
						type="checkbox"
						aria-label="Include {line.kind === '+' ? 'added' : 'removed'} line {line.next ?? line.old}"
						checked={included(line)}
						onchange={(e) => change([line], e.currentTarget.checked)}
					/>{/if}</span
			>
			<small>{(left ? line.old : line.next) ?? line.old}</small><code
				>{line.kind} {line.text.replace(/\r?\n$/, '')}</code
			>
		{/if}
	</div>
{/snippet}
<div class="review">
	<div class="tools">
		<b>{file.path}</b>
		{#if additions || deletions}<span class="added">+{additions}</span><span class="removed">−{deletions}</span>{/if}
		<button
			aria-pressed={!split}
			onclick={() => {
				if (split) {
					workspace.toggleDiffLayout();
				}
			}}>Unified</button
		><button
			aria-pressed={split}
			onclick={() => {
				if (!split) {
					workspace.toggleDiffLayout();
				}
			}}>Split</button
		>
	</div>
	{#if stale}<p>
			File changed. <button onclick={() => workspace.gitSelection.set([file.path], false)}>Clear selection</button>
		</p>{/if}
	{#if !review?.hunks.length}<p>{message}</p>{/if}
	{#each review?.hunks ?? [] as hunk}
		{@const changed = hunk.filter((l) => l.kind !== ' ')}
		{@const selected = changed.filter(included).length}
		<label
			><input
				type="checkbox"
				disabled={!!stale}
				checked={selected === changed.length}
				indeterminate={selected > 0 && selected < changed.length}
				onchange={(e) => change(changed, e.currentTarget.checked)}
			/>
			Include hunk <small>{selected}/{changed.length}</small></label
		>
		{#if split}
			{#each pairs(hunk) as pair}<div class="pair">
					{@render lineCell(pair.left, true)}{@render lineCell(pair.right)}
				</div>{/each}
		{:else}
			{#each hunk as line}{@render lineCell(line)}{/each}
		{/if}
	{/each}
</div>

<style>
	.review {
		flex: 1;
		min-width: 0;
		height: 100%;
		overflow: auto;
		font-size: var(--m-text-sm);
	}
	.tools,
	label {
		display: flex;
		align-items: center;
		gap: 8px;
		background: var(--m-bg-2);
		padding: 8px 12px;
		border-block: 1px solid var(--m-border);
	}
	.tools {
		position: sticky;
		top: 0;
		background: var(--m-bg);
	}
	b {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button {
		background: none;
		border: 0;
		color: var(--m-fg-muted);
		padding: 5px 8px;
		cursor: pointer;
		border-radius: 6px;
	}
	button[aria-pressed='true'],
	button:hover {
		color: var(--m-fg);
		background: var(--m-bg-3);
	}
	.line,
	.pair {
		display: flex;
	}
	.line {
		flex: 1;
		min-width: 0;
		line-height: 1.75;
		gap: 10px;
		padding: 0 10px;
		border-right: 1px solid var(--m-border);
	}
	.added {
		color: var(--m-git-added);
	}
	.removed {
		color: var(--m-git-deleted);
	}
	.line span {
		width: 22px;
		flex: none;
	}
	small {
		min-width: 3ch;
		color: var(--m-fg-muted);
		text-align: right;
	}
	code {
		font-family: var(--m-font-mono);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		tab-size: 4;
	}
	.add {
		background: var(--m-diff-added-line);
	}
	.del {
		background: var(--m-diff-deleted-line);
	}
	input {
		accent-color: var(--m-accent);
		cursor: pointer;
	}
	p {
		padding: 12px;
	}
</style>
