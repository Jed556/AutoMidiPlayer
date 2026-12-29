<script module lang="ts">
  import type { IconMetadata } from './iconData';

  // Both disk bodies follow the same outer edge from the tab to the bevel.
  const edge = 'H5.75A2.75 2.75 0 0 0 3 5.75V18.25A2.75 2.75 0 0 0 5.75 21H18.25' +
    'A2.75 2.75 0 0 0 21 18.25V8.29C21 7.42 20.66 6.59 20.05 5.99L18 3.95Q17.06 3 15.75 3';
  const outline = `M7 3${edge}H16V4.51Q16.55 4.6 16.95 5L18.99 7.05Q19.5 7.56 19.5 8.29V18.25` +
    'A1.25 1.25 0 0 1 18.25 19.5H5.75A1.25 1.25 0 0 1 4.5 18.25V5.75A1.25 1.25 0 0 1 5.75 4.5H7Z';
  const solid = `M6.75 3${edge}V7.5A2.25 2.25 0 0 1 13.5 9.75H9A2.25 2.25 0 0 1 6.75 7.5Z`;

  export const metadata: IconMetadata = {
    name: 'Save',
    description: 'The disk tab lifts, fills inward and slides back into its slot.',
    params: []
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import { saveMotion } from './saveMotion';

  let {
    filled = false, size = 16, class: className = '', style = '', title, duration
  }: {
    filled?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
  } = $props();

  const position = new Tween(untrack(() => Number(filled)));
  const frame = $derived(saveMotion(position.current));

  $effect(() => {
    const target = Number(filled);
    const reduced = animationStore.isOff || prefersReducedMotion.current;
    const seconds = duration ?? animationStore.timing * 2;
    if (!reduced && seconds > 0 && position.target === target) return;
    // One interval to lift, one to seat. Retrace only the distance already covered.
    void position.set(target, {
      duration: reduced || seconds <= 0 ? 0 : (from, to) => Math.max(1, Math.abs(to - from) * seconds * 1000)
    });
  });
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width={size} height={size}
  class="fluent-system-icon save-icon {className}" {style} fill="currentColor"
  role="img" aria-hidden={title ? undefined : 'true'}
>
  {#if title}<title>{title}</title>{/if}
  <g transform="translate(12 {12 + .78 * frame.press}) scale({1 + .024 * frame.press} {1 - .05 * frame.press}) translate(-12 -12)">
    <!-- The very same contour is ink in the outline and a cutout in the fill. -->
    <g opacity={1 - frame.body} fill="var(--save-outline, currentColor)">
      <path d={outline}/>
      <path d={frame.labelSlot}/>
    </g>
    <path opacity={frame.body} fill="var(--save-filled, currentColor)" fill-rule="evenodd" d="{solid} {frame.labelSlot}"/>
    <path fill-rule="evenodd" transform="translate({frame.center} {3 - frame.lift})" d={frame.tabPath}
      fill="color-mix(in srgb, var(--save-filled, currentColor) {100 * frame.tabColor}%, var(--save-outline, currentColor))"/>
  </g>
</svg>

<style>
  .save-icon { display: inline-block; vertical-align: middle; flex-shrink: 0; }
</style>
