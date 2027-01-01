<!-- Theme and editor view. The same settings the status bar and tabs change. -->
<script lang="ts">
	import { workspace } from '../../state.svelte';

	const THEMES = [
		{ id: 'system', label: 'System' },
		{ id: 'light', label: 'Light' },
		{ id: 'dark', label: 'Dark' },
	] as const;
	const LAYOUTS = [
		{ id: 'split', label: 'Side by side' },
		{ id: 'unified', label: 'Unified' },
	] as const;
</script>

<div class="page-head">
	<div>
		<h3>Appearance & editor</h3>
		<p class="hint">Saved for every workspace on this computer.</p>
	</div>
</div>
<section aria-label="Theme">
	<h4>Theme</h4>
	<div class="chips">
		{#each THEMES as theme (theme.id)}
			<button
				type="button"
				class:active={workspace.theme === theme.id}
				aria-pressed={workspace.theme === theme.id}
				onclick={() => workspace.setTheme(theme.id)}>{theme.label}</button
			>
		{/each}
	</div>
</section>
<section aria-label="Diffs">
	<h4>Diffs</h4>
	<div class="chips">
		{#each LAYOUTS as layout (layout.id)}
			<button
				type="button"
				class:active={workspace.diffLayout === layout.id}
				aria-pressed={workspace.diffLayout === layout.id}
				onclick={() => {
					if (workspace.diffLayout !== layout.id) {
						workspace.toggleDiffLayout();
					}
				}}>{layout.label}</button
			>
		{/each}
	</div>
</section>
