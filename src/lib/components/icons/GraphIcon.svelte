<script lang="ts">
	// Linked dots, for the code graph.

	type Props = { size?: number };
	let { size = 14 }: Props = $props();
</script>

<svg
	xmlns="http://www.w3.org/2000/svg"
	width={size}
	height={size}
	viewBox="0 0 24 24"
	fill="none"
	stroke="currentColor"
	stroke-width="2"
	stroke-linecap="round"
	stroke-linejoin="round"
	aria-hidden="true"
	focusable="false"
>
	<circle cx="6" cy="7" r="3" />
	<circle cx="18" cy="5" r="2" />
	<circle cx="17" cy="18" r="3" />
	<circle cx="6" cy="19" r="2" />
	<path d="M9 6.5 16 5.3M8.2 9.1l6.6 6.7M6 10v7M8 18.8l6-.6" />
</svg>
