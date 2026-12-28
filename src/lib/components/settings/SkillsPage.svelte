<script lang="ts">
	// The skills every agent has, and adding more from GitHub (ADR 0151).
	import { onMount } from 'svelte';
	import { ipc } from '../../ipc';
	import { formatError, type OfferedSkill, type Skill } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';

	let skills = $state<Skill[] | null>(null);
	let link = $state('');
	let offered = $state<OfferedSkill[] | null>(null);
	let ticked = $state<string[]>([]);
	let busy = $state<'looking' | 'saving' | null>(null);
	let error = $state<string | null>(null);

	onMount(() => run('saving', async () => void (skills = await ipc.coder.listSkills())));

	async function run(what: 'looking' | 'saving', work: () => Promise<void>): Promise<void> {
		busy = what;
		error = null;
		try {
			await work();
		} catch (err) {
			error = formatError(err);
		} finally {
			busy = null;
		}
	}

	function look(): Promise<void> {
		offered = null;
		ticked = [];
		return run('looking', async () => {
			offered = await ipc.coder.lookForSkills(link);
			// Only one there: it is the one the link was for.
			ticked = offered.length === 1 ? offered.map((skill) => skill.path) : [];
		});
	}

	function add(): Promise<void> {
		return run('saving', async () => {
			skills = await ipc.coder.addSkills($state.snapshot(ticked));
			offered = null;
			link = '';
		});
	}

	function remove(name: string): Promise<void> {
		return run('saving', async () => void (skills = await ipc.coder.removeSkill(name)));
	}

	function filesNote(skill: OfferedSkill): string {
		const files = skill.other_files === 1 ? '1 more file' : `${skill.other_files} more files`;
		return [skill.is_added ? 'replaces yours' : '', skill.other_files === 0 ? '' : files].filter(Boolean).join(' · ');
	}
</script>

<div class="page-head">
	<div>
		<h3>Skills</h3>
		<p class="hint">Instructions for one kind of work. Every agent has these, in every project.</p>
	</div>
</div>

<div class="rows">
	{#each skills ?? [] as skill (skill.name)}
		<div class="row" title={skill.description}>
			<span class="name">{skill.name}</span>
			<span class="detail">{skill.source?.replace('https://github.com/', '') ?? ''}</span>
			<button
				type="button"
				class="quiet icon"
				title="Remove {skill.name}"
				aria-label="Remove {skill.name}"
				disabled={busy !== null}
				onclick={() => void remove(skill.name)}
			>
				<CloseIcon size={13} />
			</button>
		</div>
	{:else}
		{#if skills !== null}
			<div class="row"><span class="name hint">No skills yet.</span></div>
		{/if}
	{/each}
</div>

<section aria-label="Add from GitHub">
	<h4>Add from GitHub</h4>
	<p class="hint">Agents do what a skill says, so add only from people you trust.</p>
	<form
		class="inline"
		onsubmit={(event) => {
			event.preventDefault();
			void look();
		}}
	>
		<input
			type="text"
			bind:value={link}
			placeholder="https://github.com/owner/repository"
			aria-label="Link to a GitHub repository"
			spellcheck="false"
			autocomplete="off"
		/>
		<button type="submit" disabled={busy !== null || link.trim() === ''}>
			{busy === 'looking' ? 'Looking…' : 'Look'}
		</button>
	</form>
	{#if error !== null}
		<p class="error" role="alert">{error}</p>
	{/if}
	{#if offered !== null}
		<div class="rows">
			{#each offered as skill (skill.path)}
				<label class="row" title={skill.description}>
					<input type="checkbox" value={skill.path} bind:group={ticked} />
					<span class="name">{skill.name}</span>
					<span class="detail">{filesNote(skill)}</span>
				</label>
			{/each}
		</div>
		<button type="button" class="primary" disabled={busy !== null || ticked.length === 0} onclick={() => void add()}>
			{ticked.length === 1 ? 'Add 1 skill' : `Add ${ticked.length} skills`}
		</button>
	{/if}
</section>
