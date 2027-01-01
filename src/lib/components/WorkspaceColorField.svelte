<!-- Picks the colour a new workspace is created with. -->
<script lang="ts">
	import { NDER_SWATCHES } from '../workspaceColors';

	type Props = {
		value: string | null;
		disabled?: boolean;
		onpick: (color: string | null) => void;
	};

	let { value, disabled = false, onpick }: Props = $props();

	const preset = $derived(NDER_SWATCHES.find((swatch) => swatch.value === value));
	const isCustom = $derived(value !== null && preset === undefined);
	const chosenName = $derived(value === null ? 'Default' : (preset?.name ?? `Custom ${value}`));
</script>

<fieldset {disabled}>
	<legend>Workspace colour <span class="chosen" aria-live="polite">{chosenName}</span></legend>
	<div class="choices">
		<button type="button" class="default" aria-pressed={value === null} onclick={() => onpick(null)}>Default</button>
		{#each NDER_SWATCHES as swatch (swatch.value)}
			<button
				type="button"
				class="swatch"
				style:--swatch={swatch.value}
				aria-label={swatch.name}
				title={swatch.name}
				aria-pressed={value === swatch.value}
				onclick={() => onpick(swatch.value)}
			>
				<span aria-hidden="true">{value === swatch.value ? '✓' : ''}</span>
			</button>
		{/each}
		<label class="custom" class:picked={isCustom} style:--swatch={isCustom ? value : 'transparent'}>
			<span class="custom-dot" aria-hidden="true">{isCustom ? '✓' : ''}</span>
			Custom colour
			<input
				type="color"
				value={value ?? NDER_SWATCHES[0].value}
				onchange={(event) => onpick(event.currentTarget.value)}
			/>
		</label>
	</div>
</fieldset>

<style>
	fieldset {
		border: 0;
		margin: 0;
		padding: 0;
		min-width: 0;
	}
	legend {
		font-size: 13px;
		margin-bottom: 8px;
		padding: 0;
	}
	.chosen {
		color: var(--m-fg-muted);
		margin-left: 8px;
	}
	.choices {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	button,
	.custom {
		height: 28px;
		font: inherit;
		font-size: 13px;
		color: var(--m-fg);
		background: transparent;
		border: 1px solid var(--m-border-strong);
		border-radius: var(--m-radius-sm);
		cursor: pointer;
	}
	.default {
		padding: 0 8px;
	}
	.default[aria-pressed='true'],
	.custom.picked {
		border-color: var(--m-fg);
	}
	.swatch,
	.custom-dot {
		/* Raw swatch colour; black ink stays readable on the pastels. */
		background: var(--swatch);
	}
	.swatch {
		width: 28px;
		color: #000;
	}
	.swatch[aria-pressed='true'] {
		border: 2px solid var(--m-fg);
	}
	.custom {
		position: relative;
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 0 8px;
	}
	.custom-dot {
		width: 16px;
		height: 16px;
		border: 1px solid var(--m-border-strong);
		border-radius: 4px;
		/* Keeps the tick visible on any picked colour. */
		color: #fff;
		text-shadow: 0 0 2px #000;
		font-size: 13px;
		line-height: 14px;
		text-align: center;
	}
	.custom input {
		position: absolute;
		inset: 0;
		opacity: 0;
		cursor: pointer;
	}
	button:focus-visible,
	.custom:focus-within {
		outline: 2px solid var(--m-focus);
		outline-offset: 2px;
	}
</style>
