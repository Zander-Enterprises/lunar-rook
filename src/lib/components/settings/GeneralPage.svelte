<!-- The basics, each a link to where it is really set. -->
<script lang="ts">
	import { coder } from '../../coder.svelte';
	import { workspace } from '../../state.svelte';

	type Props = {
		onOpen: (page: 'Appearance & editor' | 'Models') => void;
		/** Opens the workspace switcher, where renaming and colour live. */
		onEditWorkspace: () => void;
	};
	let { onOpen, onEditWorkspace }: Props = $props();

	const THEME_NAMES = { system: 'System', light: 'Light', dark: 'Dark' } as const;
	const defaultModel = $derived(coder.modelSettings?.resolved_standard_model || 'None chosen');
</script>

<div class="page-head">
	<div>
		<h3>General</h3>
		<p class="hint">The basics. Each opens where it is set.</p>
	</div>
</div>
<section aria-label="Basics">
	<div class="row">
		<span class="name">Theme</span>
		<span class="detail">{THEME_NAMES[workspace.theme]}</span>
		<button type="button" onclick={() => onOpen('Appearance & editor')}>Edit appearance</button>
	</div>
	<div class="row">
		<span class="name">Default chat model</span>
		<span class="detail">{defaultModel}</span>
		<button type="button" onclick={() => onOpen('Models')}>Choose model</button>
	</div>
	<div class="row">
		<span class="name">Workspace</span>
		<span class="detail">{workspace.workspaceName ?? 'None'}</span>
		<button type="button" onclick={onEditWorkspace}>Rename or remove…</button>
	</div>
</section>
