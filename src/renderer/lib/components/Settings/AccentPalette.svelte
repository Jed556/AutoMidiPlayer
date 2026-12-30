<script lang="ts">
  import { accentSettings } from '$shared/defaults/settings';
  import type { AccentSettings, UiPreferences } from '$shared/types/settings';
  import { t } from '../../i18n';
  import { ACCENT_COLORS } from '../../state/themeStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import ColorSwatch from '../Common/ColorSwatch.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { ui, onchange, large = false }: {
    ui?: UiPreferences;
    onchange: (accent: AccentSettings) => void;
    large?: boolean;
  } = $props();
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

<div class={['palette', { large }]}>
  {#each ACCENT_COLORS as color (color.value)}
    <ColorSwatch color={color.value} label={color.name} selected={!custom && selected === color.value}
      onclick={() => select(color.value, false)} />
  {/each}
  <div class="custom">
    <ColorSwatch color="conic-gradient(#ff5555, #ffd34e, #3dda86, #4bdfff, #486afe, #f05eda, #ff5555)"
      label={t('settings.customColor')} title={t('settings.customColor') + ' ' + customColor}
      selected={custom} onclick={() => select(customColor, true)} />
    <button type="button" class="gear" aria-haspopup="dialog" aria-expanded={uiStore.activeDialog === 'accentColor'}
      title={t('settings.editCustomColor')} aria-label={t('settings.editCustomColor')} onclick={edit}>
      <FluentIcon name="Settings" size={large ? 17 : 14} />
    </button>
  </div>
</div>

<style>
  .palette {
    --swatch-size: 24px;
    --gap: 8px;
    display: flex;
    max-width: calc(12 * var(--swatch-size) + 10 * var(--gap) + 4px);
    justify-content: space-between;
    align-items: center;
    gap: 4px;
    padding: 4px 0;
  }

  .large { --swatch-size: 32px; --gap: 12px; }
  .custom {
    display: inline-flex;
    flex: none;
    align-items: center;
    border-radius: var(--swatch-size);
    /* Keep the backing of the gear out of the transparent checkmark. */
    background: radial-gradient(circle at calc(var(--swatch-size) / 2) center,
      transparent calc(var(--swatch-size) / 2 - 1px), var(--pill, var(--control-fill)) calc(var(--swatch-size) / 2));
  }
  .custom:has(.gear:hover) { --pill: var(--control-fill-hover); }
  .gear {
    display: grid;
    place-items: center;
    align-self: stretch;
    width: calc(var(--swatch-size) + 4px);
    padding: 0 3px 0 0;
    border: none;
    border-radius: var(--swatch-size);
    background: transparent;
    cursor: pointer;
    color: var(--text-primary);
    transition: transform var(--transition-fast);
  }
  .gear:focus-visible { outline: 2px solid var(--text-primary); outline-offset: 3px; }
  .gear:active { transform: scale(0.95); }
  @media (prefers-reduced-motion: reduce) {
    .gear { transition: none; }
  }
</style>
