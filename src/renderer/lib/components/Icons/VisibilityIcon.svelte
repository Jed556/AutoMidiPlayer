<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const metadata: IconMetadata = {
    name: 'Visibility',
    description: 'The eye blinks, then a line sweeps down from the upper right.',
    animationParamId: 'visible',
    params: [{ type: 'toggle', id: 'visible', label: 'Visible', defaultValue: true }]
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import { visibilityMotion } from './visibilityMotion';

  let { visible = true, size = 20, duration }: {
    visible?: boolean;
    size?: number;
    duration?: number;
  } = $props();

  const id = $props.id();
  const position = new Tween(untrack(() => Number(!visible)));
  const frame = $derived(visibilityMotion(position.current));

  $effect(() => {
    const target = Number(!visible);
    const reduced = animationStore.isOff || prefersReducedMotion.current;
    const seconds = duration ?? animationStore.timing * 2;
    if (!reduced && seconds > 0 && position.target === target) return;
    void position.set(target, {
      duration: reduced || seconds <= 0 ? 0 : (from, to) => Math.max(1, Math.abs(to - from) * seconds * 1000)
    });
  });
</script>

<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width={size} height={size}
  aria-hidden="true" fill="none" stroke-linecap="round" stroke-linejoin="round">
  <defs>
    <clipPath id="{id}-lid"><path d={frame.lid} /></clipPath>
    <mask id="{id}-gap" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
      <rect width="24" height="24" fill="white" />
      <path d={frame.stroke} stroke="black" stroke-width="4.2" opacity={frame.opacity} />
    </mask>
  </defs>
  <g mask="url(#{id}-gap)">
    <circle cx="12" cy="12" r="3.26" fill="currentColor" clip-path="url(#{id}-lid)" />
    <path d={frame.lid} stroke="currentColor" stroke-width="1.75" />
  </g>
  <path d={frame.stroke} stroke="currentColor" stroke-width="1.84" opacity={frame.opacity} />
</svg>
