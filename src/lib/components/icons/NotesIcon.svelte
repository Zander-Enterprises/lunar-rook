<script lang="ts">
	// Lucide's "notebook" glyph, for the Notes screen.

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
	<path d="M2 6h4M2 10h4M2 14h4M2 18h4" />
	<rect width="16" height="20" x="4" y="2" rx="2" />
	<path d="M16 2v20" />
</svg>
