<script lang="ts">
	// What needs the owner, in Canopy's small window (ADR 0207). The window mounts
	// this only while it is shown, so nothing loads while it is hidden.
	import { onMount } from 'svelte';
	import { sessionListing } from '../session-listing.svelte';
	import NeedsYou from './NeedsYou.svelte';

	let { asked, moved, onfocuslost }: { asked: number; moved: number; onfocuslost: () => void } = $props();

	const listing = sessionListing({ isLocalOnly: () => true });

	onMount(() => {
		const stop = listing.watch();
		void listing.reload();
		return stop;
	});
</script>

<NeedsYou machines={listing.machines} oneAtATime {asked} {moved} {onfocuslost} />
