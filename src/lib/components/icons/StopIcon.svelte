<script lang="ts">
	// Filled square, for stopping the agent.

	type Props = { size?: number };
	let { size = 14 }: Props = $props();
</script>

<svg
	xmlns="http://www.w3.org/2000/svg"
	width={size}
	height={size}
	viewBox="0 0 24 24"
	fill="currentColor"
	aria-hidden="true"
	focusable="false"
>
	<rect x="4" y="4" width="16" height="16" rx="3" />
</svg>
