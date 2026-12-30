<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from 'svelte';
  import type { ColorFormat } from '$shared/types/system';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { themeStore } from '../../state/themeStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import { colorFields, hsvToRgb, parseFields, parseHex, rgbToHex, type Hsv } from '../../utils/accentColor';
  import { getNoteTextColor } from '../../utils/noteAppearance';
  import Button from '../Common/Button.svelte';
  import SlidingTabs from '../Common/SlidingTabs.svelte';

  let { initial, onchange, trigger, dialog }: {
    initial: string;
    onchange: (hex: string) => void;
    trigger: HTMLButtonElement;
    dialog: Snippet<[Snippet, () => void]>;
  } = $props();

  const tabs = [{ id: 'hex', label: 'HEX' }, { id: 'rgb', label: 'RGB' }, { id: 'hsl', label: 'HSL' }];
  const original = untrack(() => parseHex(initial) ?? { h: 0, s: 0, v: 0 });
  let picker: HTMLDivElement;
  let format = $state<ColorFormat>('hex');
  let hsv = $state.raw(original);
  let fields = $state.raw(colorFields(original, 'hex'));
  let invalid = $state(false);
  let sampling = $state<'hiding' | 'picking' | null>(null);
  let fallbackToast: string | undefined;
  let cancelled = false;
  let sampleFailed = $state(false);
  const rgb = $derived(hsvToRgb(hsv));
  const hex = $derived(rgbToHex(rgb));
  const channelNames = $derived({
    hex: ['HEX'],
    rgb: [t('settings.colorRed'), t('settings.colorGreen'), t('settings.colorBlue')],
    hsl: [t('settings.colorHue'), t('settings.colorSaturation'), t('settings.colorLightness')],
  });
  const errors = $derived({
    hex: t('settings.colorHexError'), rgb: t('settings.colorRgbError'), hsl: t('settings.colorHslError'),
  });

  let frame: number | null = null;
  let applied = false;
  let pending: Hsv | null = null;
  let drag: { id: number; rect: DOMRect } | null = null;

  onMount(() => {
    const returnFocus = trigger;
    picker.focus({ preventScroll: true });
    return () => {
      if (fallbackToast) notificationCenter.dismiss(fallbackToast);
      if (frame !== null) cancelAnimationFrame(frame);
      // Svelte teardown can still see the previous store value in the same
      // update that commits a color. Only a dismissed preview needs restoring.
      if (!applied) themeStore.previewAccentColor(themeStore.accentColor);
      void tick().then(() => {
        if (!uiStore.activeDialog) returnFocus.focus({ preventScroll: true });
      });
    };
  });

  $effect(() => themeStore.previewAccentColor(hex));

  function select(next: Hsv) {
    hsv = next;
    fields = colorFields(next, format);
    invalid = sampleFailed = false;
  }

  function flush() {
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
    if (pending) select(pending);
    pending = null;
  }

  // Pointer events can arrive much faster than the display refresh rate.
  // Keep only the latest point, without layout reads or store writes in between.
  function queue(next: Hsv) {
    pending = next;
    frame ??= requestAnimationFrame(flush);
  }

  function beginDrag(e: PointerEvent & { currentTarget: HTMLElement }) {
    if (e.button !== 0 || drag) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, rect: e.currentTarget.getBoundingClientRect() };
    move(e);
  }

  const clamp = (n: number) => Math.max(0, Math.min(1, n));
  function move(e: PointerEvent) {
    if (drag?.id !== e.pointerId) return;
    const { left, top, width, height } = drag.rect;
    queue({ h: hsv.h, s: clamp((e.clientX - left) / width), v: clamp(1 - (e.clientY - top) / height) });
  }

  function planeKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 0.1 : 0.01;
    const next = { ...hsv };
    switch (e.key) {
      case 'ArrowRight': next.s = clamp(next.s + step); break;
      case 'ArrowLeft': next.s = clamp(next.s - step); break;
      case 'ArrowUp': next.v = clamp(next.v + step); break;
      case 'ArrowDown': next.v = clamp(next.v - step); break;
      case 'Home': next.s = 0; break;
      case 'End': next.s = 1; break;
      default: return;
    }
    e.preventDefault();
    select(next);
  }

  function edit(index: number, text: string) {
    flush();
    fields = fields.map((value, i) => i === index ? text : value);
    const next = parseFields(fields, format, hsv.h);
    invalid = !next;
    sampleFailed = false;
    if (next) hsv = next;
  }

  function switchFormat(id: string) {
    flush();
    format = id as ColorFormat;
    select(hsv);
  }

  function sample() {
    if (sampling) return;
    flush();
    tooltipManager.hide(true);
    sampleFailed = false;
    cancelled = false;
    sampling = 'hiding';
  }

  async function restorePicker() {
    sampling = null;
    await tick();
    picker?.querySelector<HTMLButtonElement>('.hue-row button')?.focus({ preventScroll: true });
  }

  export function cancelSampling() {
    if (!sampling) return false;
    if (sampling === 'hiding') void restorePicker();
    else if (!cancelled) {
      cancelled = true;
      void api.system.cancelScreenColorPick().catch(() => {});
    }
    return true;
  }

  const nextPaint = () => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));

  async function pickScreen(snapshot: boolean) {
    const title = t('settings.eyedropperActive');
    const message = t('settings.colorPicking');
    const duration = animationStore.durationMs;
    const result = await api.system.pickScreenColor(format, duration, { title, message, dark: themeStore.isDark }, snapshot);
    if (!result || typeof result === 'string') return result;
    if (cancelled || uiStore.activeDialog !== 'accentColor') return null;
    // A system picker or a display that cannot place the overlay uses one
    // in-app toast. Finish its entrance before handing control to the OS.
    fallbackToast = notificationCenter.show({ type: 'info', title, message, durationMs: 0, dismissible: false });
    await tick();
    const card = document.getElementById(fallbackToast);
    await Promise.allSettled(card?.getAnimations().map(a => a.finished) ?? []);
    await nextPaint();
    if (cancelled || uiStore.activeDialog !== 'accentColor') return null;
    return api.system.pickScreenColor(format, duration, null, snapshot);
  }

  async function afterDialogHidden() {
    if (sampling !== 'hiding') return;
    await nextPaint();
    if (sampling !== 'hiding' || uiStore.activeDialog !== 'accentColor') return;
    sampling = 'picking';
    try {
      const picked = await pickScreen(false).catch(async () => {
        // Escape returns null. Only an actual live-picker failure gets a
        // snapshot, once the old windows and any in-app toast are gone.
        if (fallbackToast) {
          const card = document.getElementById(fallbackToast);
          notificationCenter.dismiss(fallbackToast);
          fallbackToast = undefined;
          while (card?.isConnected && !cancelled) await nextPaint();
        }
        await nextPaint();
        if (cancelled || uiStore.activeDialog !== 'accentColor') return null;
        return pickScreen(true);
      });
      if (!cancelled && typeof picked === 'string' && uiStore.activeDialog === 'accentColor') {
        const next = parseHex(picked, hsv.h);
        if (next) select(next);
      }
    } catch {
      sampleFailed = !cancelled;
    } finally {
      if (fallbackToast) notificationCenter.dismiss(fallbackToast);
      fallbackToast = undefined;
      await restorePicker();
    }
  }

  function close(apply = false) {
    if (sampling) return;
    if (apply) {
      flush();
      if (invalid) return;
      // The saved custom swatch may be unchanged while a preset is active.
      onchange(hex);
      applied = true;
    }
    tooltipManager.hide(true);
    uiStore.closeDialog();
  }
</script>

{#if !sampling}
  {@render dialog(content, afterDialogHidden)}
{/if}

{#snippet content()}
  <div bind:this={picker} tabindex="-1" class="picker">
    <header>
      <h2 id="accent-picker-title">{t('settings.customColor')}</h2>
      <button type="button" class="compare" title={t('settings.colorRestore')}
        aria-label={t('settings.colorRestore')} onclick={() => select(original)}>
        <span style:background={initial}></span><span style:background={hex}></span>
      </button>
    </header>

    <span id="accent-plane-hint" hidden>{t('settings.colorPlaneHint')}</span>
    <div class="plane" role="slider" tabindex="0" aria-label={t('settings.colorPlane')}
      aria-describedby="accent-plane-hint" aria-valuenow={Math.round(hsv.s * 100)}
      aria-valuetext={`${Math.round(hsv.s * 100)}%, ${Math.round(hsv.v * 100)}%`}
      style:background-color={`hsl(${hsv.h} 100% 50%)`}
      onpointerdown={beginDrag} onpointermove={move}
      onpointerup={move} onlostpointercapture={e => { if (e.pointerId === drag?.id) drag = null; }}
      onkeydown={planeKey}>
      <span class="cursor" style:background={hex}
        style:transform={`translate3d(${hsv.s * 100}cqw, ${(1 - hsv.v) * 100}cqh, 0) translate(-50%, -50%)`}></span>
    </div>

    <div class="hue-row">
      <input type="range" class="hue" aria-label={t('settings.colorHue')} min="0" max="360"
        value={hsv.h} style:--hue={`hsl(${hsv.h} 100% 50%)`}
        oninput={e => queue({ ...hsv, h: e.currentTarget.valueAsNumber })} />
      <Button variant="ghost" size="icon" icon="Eyedropper20" iconSize={20}
        title={t('settings.colorEyedropper')} onclick={sample} />
    </div>

    <div class="formats" data-tooltip-disabled="true">
      <SlidingTabs {tabs} value={format} label={t('settings.colorFormat')} onselect={switchFormat} divider={false}
        idPrefix="accent-tab" panelId="accent-fields" />
    </div>
    <div role="tabpanel" id="accent-fields" aria-labelledby={`accent-tab-${format}`} class="fields">
      {#each fields as value, i}
        <label class={{ invalid }}>
          {#if format !== 'hex'}<span>{format[i].toUpperCase()}</span>{/if}
          <input type="text" inputmode={format === 'hex' ? 'text' : 'numeric'} {value} spellcheck="false"
            aria-label={channelNames[format][i]} aria-invalid={invalid} autocomplete="off"
            onfocus={e => e.currentTarget.select()} oninput={e => edit(i, e.currentTarget.value)}
            onkeydown={e => { if (e.key === 'Enter' && !e.isComposing) close(true); }} />
          {#if format === 'hsl'}<span>{i === 0 ? '°' : '%'}</span>{/if}
        </label>
      {/each}
    </div>
    {#if invalid || sampleFailed}
      <p role="alert">{sampleFailed ? t('settings.colorPickError') : errors[format]}</p>
    {/if}
    <footer style:--ink={getNoteTextColor(hex)}>
      <Button variant="secondary" onclick={() => close()}>{t('dialogs.cancel')}</Button>
      <Button variant="accent" disabled={invalid} onclick={() => close(true)}>{t('settings.colorApply')}</Button>
    </footer>
  </div>
{/snippet}

<style>
  .picker { padding: 16px 18px; outline: none; overflow-y: auto; overscroll-behavior: contain; }
  header, .hue-row, footer { display: flex; align-items: center; gap: 12px; }
  header { justify-content: space-between; margin-bottom: 16px; }
  h2 { font-size: 15px; font-weight: 600; }
  button { color: inherit; border: none; cursor: pointer; transition: transform var(--transition-fast); }
  button:active { transform: scale(0.96); }
  .compare {
    display: flex;
    height: 24px;
    border-radius: 12px;
    overflow: hidden;
    background: transparent;
  }
  .compare span { width: 32px; }
  .plane {
    position: relative;
    container-type: size;
    height: clamp(112px, 28dvh, 170px);
    border-radius: var(--radius-md);
    background-image: linear-gradient(transparent, black), linear-gradient(to right, white, transparent);
    cursor: crosshair;
    touch-action: none;
  }
  /* Move only the thumb. A translated plane-sized wrapper expands the dialog's scroll area. */
  .cursor {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2px solid white;
    box-shadow: 0 1px 5px #000a;
  }
  .hue-row { margin: 12px 0 6px; }
  .hue {
    appearance: none;
    flex: 1;
    min-width: 0;
    height: 28px;
    cursor: pointer;
    background: transparent;
    touch-action: none;
  }
  .hue::-webkit-slider-runnable-track {
    height: 12px;
    border-radius: 6px;
    background: linear-gradient(to right, #f00 8px, #ff0, #0f0, #0ff, #00f, #f0f, #f00 calc(100% - 8px));
  }
  .hue::-webkit-slider-thumb {
    appearance: none;
    width: 17px;
    height: 17px;
    margin-top: -2.5px;
    border-radius: 50%;
    background: var(--hue);
    border: 2px solid white;
    box-shadow: 0 1px 5px #000a;
  }
  .formats { --accent: color-mix(in srgb, var(--accent-color) 65%, var(--text-primary)); }
  .formats :global(.tab-btn) { font-size: 12px; font-weight: 600; transition-property: background; }
  .fields { display: flex; gap: 8px; margin: 14px 0 0; }
  label {
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 0;
    gap: 4px;
    height: 34px;
    padding: 0 10px;
    font-size: 12px;
    color: var(--text-secondary);
    background: var(--card-inset-bg);
    border-radius: var(--radius-sm);
  }
  label:focus-within { outline: 2px solid var(--text-secondary); }
  label.invalid { outline: 2px solid var(--danger-color); }
  label input {
    width: 100%;
    min-width: 0;
    outline: none;
    border: none;
    background: transparent;
    color: var(--text-primary);
    user-select: text;
    font: 13px ui-monospace, Consolas, monospace;
    text-align: center;
  }
  p { margin-top: 8px; font-size: 12px; color: var(--text-secondary); }
  footer { justify-content: flex-end; gap: 8px; margin-top: 18px; }
  footer :global(.fluent-btn) { min-width: 76px; }
  footer :global(.variant-accent) {
    background: var(--accent-color);
    color: var(--ink);
    transition-property: transform, opacity;
  }
  .picker :is(button, .plane, .hue):focus-visible {
    outline: 2px solid var(--text-primary);
    outline-offset: 3px;
  }
</style>
