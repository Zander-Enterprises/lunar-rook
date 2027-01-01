<script lang="ts">
	// The skills every agent has: those that come with the app (ADR 0161) and
	// those the user added from GitHub (ADR 0151). Each can be turned off.
	import { onMount } from 'svelte';
	import { ipc } from '../../ipc';
	import { formatError, type OfferedSkill, type Skill } from '../../protocol';
	import CloseIcon from '../icons/CloseIcon.svelte';
	import { reportUnsaved } from './unsaved';

	let skills = $state<Skill[] | null>(null);
	let link = $state('');
	let offered = $state<OfferedSkill[] | null>(null);
	let ticked = $state<string[]>([]);
	let busy = $state<'looking' | 'saving' | null>(null);
	let error = $state<string | null>(null);
	reportUnsaved(() => link.trim() !== '');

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

	const onCount = $derived((skills ?? []).filter((skill) => skill.is_on).length);

	function setOn(names: string[], on: boolean): Promise<void> {
		return run('saving', async () => void (skills = await ipc.coder.setSkillsOn(names, on)));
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
		<p class="hint">
			Instructions for one kind of work. Every agent has the ones that are on, in every project.
			{#if skills !== null}{onCount} of {skills.length} are on.{/if}
		</p>
	</div>
	{#if skills !== null && skills.length > 0}
		{@const on = onCount === 0}
		<button
			type="button"
			disabled={busy !== null}
			onclick={() =>
				void setOn(
					(skills ?? []).map((skill) => skill.name),
					on,
				)}>{on ? 'Turn all on' : 'Turn all off'}</button
		>
	{/if}
</div>

<div class="rows">
	{#each skills ?? [] as skill (skill.name)}
		<div class="row" class:off={!skill.is_on} title={skill.description}>
			<label>
				<input
					type="checkbox"
					checked={skill.is_on}
					disabled={busy !== null}
					onchange={(event) => void setOn([skill.name], event.currentTarget.checked)}
				/>
				<span class="name">{skill.name}</span>
			</label>
			<span class="detail">{skill.source?.replace('https://github.com/', '') ?? ''}</span>
			{#if !skill.is_shipped}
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
			{/if}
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

<style>
	.row label {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--m-space-2);
		min-width: 0;
		cursor: pointer;
	}
	.off .name {
		color: var(--m-fg-muted);
	}
</style>
