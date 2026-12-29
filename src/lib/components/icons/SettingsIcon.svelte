<script lang="ts">
	// A gear with eight teeth, for the settings.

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
	stroke-linejoin="round"
	aria-hidden="true"
	focusable="false"
>
	<path
		d="M10.0 4.9L10.3 1.9L13.7 1.9L14.0 4.9L15.6 5.6L17.9 3.7L20.3 6.1L18.4 8.4L19.1 10.0L22.1 10.3L22.1 13.7L19.1 14.0L18.4 15.6L20.3 17.9L17.9 20.3L15.6 18.4L14.0 19.1L13.7 22.1L10.3 22.1L10.0 19.1L8.4 18.4L6.1 20.3L3.7 17.9L5.6 15.6L4.9 14.0L1.9 13.7L1.9 10.3L4.9 10.0L5.6 8.4L3.7 6.1L6.1 3.7L8.4 5.6z"
	/>
	<circle cx="12" cy="12" r="3.2" />
</svg>
