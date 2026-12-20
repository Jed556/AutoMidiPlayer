<script lang="ts">
  import { accentSettings } from '$shared/defaults/settings';
  import type { AccentSettings, UiPreferences } from '$shared/types/settings';
  import { t } from '../../i18n';
  import { ACCENT_COLORS } from '../../state/themeStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { ui, onchange, large = false }: {
    ui?: UiPreferences;
    onchange: (accent: AccentSettings) => void;
    large?: boolean;
  } = $props();
  const id = $props.id();
  const settings = $derived(accentSettings(ui));
  const selected = $derived(settings.accentColor.toUpperCase());
  const custom = $derived(settings.useCustomAccentColor || !ACCENT_COLORS.some(color => color.value === selected));
  const saved = $derived(settings.customAccentColor ?? (custom ? selected : null));
  const customColor = $derived(saved ?? selected);

  function select(hex: string, useCustom: boolean) {
    if (selected === hex && custom === useCustom && (!useCustom || settings.customAccentColor === hex)) return;
    onchange({
      accentColor: hex,
      customAccentColor: useCustom ? hex : saved,
      useCustomAccentColor: useCustom,
    });
  }

  function edit(event: MouseEvent & { currentTarget: HTMLButtonElement }) {
    tooltipManager.hide(true);
    uiStore.openDialog('accentColor', {
      initial: customColor,
      onchange: (hex: string) => select(hex, true),
      trigger: event.currentTarget,
    });
  }
</script>

{#snippet swatch(key: number | string)}
  <!-- Each swatch keeps its own path so outgoing and incoming strokes can overlap. -->
  <svg class="mask-defs" width="0" height="0" aria-hidden="true">
    <defs>
      <mask id="{id}-check-{key}" maskContentUnits="objectBoundingBox" x="0" y="0" width="1" height="1">
        <rect width="1" height="1" fill="white" />
        <path d="M.305 .5 Q.35 .525 .405 .6 Q.435 .642 .466 .59 Q.565 .43 .695 .365"
          fill="none" stroke="black" stroke-width=".105" stroke-linecap="round"
          stroke-linejoin="round" pathLength="1" stroke-dasharray="1 1.1" />
      </mask>
    </defs>
  </svg>
  <span class="fill" style:mask="url(#{id}-check-{key})"></span>
{/snippet}

<div class="palette" class:large>
  {#each ACCENT_COLORS as color, index (color.value)}
    <button type="button" class="dot" style:--swatch={color.value}
      title={color.name} aria-label={color.name} aria-pressed={!custom && selected === color.value}
      onclick={() => select(color.value, false)}>
      {@render swatch(index)}
    </button>
  {/each}
  <div class="custom">
    <button type="button" class="swatch" aria-pressed={custom} onclick={() => select(customColor, true)}
      title={t('settings.customColor') + ' ' + customColor} aria-label={t('settings.customColor')}>
      {@render swatch('custom')}
    </button>
    <button type="button" class="gear" aria-haspopup="dialog" aria-expanded={uiStore.activeDialog === 'accentColor'}
      title={t('settings.editCustomColor')} aria-label={t('settings.editCustomColor')} onclick={edit}>
      <FluentIcon name="Settings" size={large ? 17 : 14} />
    </button>
  </div>
</div>

<style>
  .palette {
    --dot: 24px;
    --gap: 8px;
    display: flex;
    max-width: calc(12 * var(--dot) + 10 * var(--gap) + 4px);
    justify-content: space-between;
    align-items: center;
    gap: 4px;
    padding: 4px 0;
  }

  .large { --dot: 32px; --gap: 12px; }
  .mask-defs { position: absolute; pointer-events: none; }
  .mask-defs path {
    stroke-dashoffset: 1;
    opacity: 0;
    transform-box: fill-box;
    transform-origin: center;
    transform: scale(0.64) rotate(-12deg);
    transition: stroke-dashoffset var(--anim-fast) ease-in,
                transform var(--anim-fast) ease-in,
                opacity calc(var(--anim-fast) * 0.5) ease-in calc(var(--anim-fast) * 0.5);
  }
  button[aria-pressed="true"] path {
    opacity: 1;
    stroke-dashoffset: 0;
    transform: scale(1) rotate(0);
    transition: stroke-dashoffset var(--transition-normal),
                transform var(--anim-slow) cubic-bezier(0.22, 1.8, 0.42, 1),
                opacity calc(var(--anim-fast) * 0.4);
  }
  button { padding: 0; border: none; background: transparent; cursor: pointer; color: var(--text-primary); }
  button:focus-visible { outline: 2px solid var(--text-primary); outline-offset: 3px; }
  .dot, .swatch {
    position: relative;
    width: var(--dot);
    min-width: 0;
    aspect-ratio: 1;
    border-radius: 50%;
    box-shadow: var(--shadow-sm);
    transition: transform var(--transition-fast);
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--swatch);
    border-radius: inherit;
    box-shadow: inset 0 0 0 2px transparent;
    transition: box-shadow var(--transition-fast);
    pointer-events: none;
  }
  .dot:hover, .swatch:hover { transform: scale(1.1); }
  .dot:active, .swatch:active, .gear:active { transform: scale(0.95); }
  button[aria-pressed="true"] .fill {
    box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--text-primary) 60%, transparent);
  }
  .custom {
    display: inline-flex;
    flex: none;
    align-items: center;
    border-radius: var(--dot);
    /* Keep the backing of the gear out of the transparent checkmark. */
    background: radial-gradient(circle at calc(var(--dot) / 2) center,
      transparent calc(var(--dot) / 2 - 1px), var(--pill, var(--control-fill)) calc(var(--dot) / 2));
  }
  .custom:has(.gear:hover) { --pill: var(--control-fill-hover); }
  .swatch { --swatch: conic-gradient(#ff5555, #ffd34e, #3dda86, #4bdfff, #486afe, #f05eda, #ff5555); }
  .gear {
    display: grid;
    place-items: center;
    align-self: stretch;
    width: calc(var(--dot) + 4px);
    padding-right: 3px;
    border-radius: var(--dot);
    transition: transform var(--transition-fast);
  }
  @media (prefers-reduced-motion: reduce) {
    .mask-defs path, button[aria-pressed="true"] path, .fill, .dot, .swatch, .gear { transition: none; }
  }
</style>
