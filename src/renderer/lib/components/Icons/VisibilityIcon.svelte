<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const hasFilledVariant = true;
  export const metadata: IconMetadata = {
    name: 'Visibility',
    description: 'The eye blinks, then a line sweeps down from the upper right.',
    animationParamId: 'visible',
    params: [{
      type: 'toggle', id: 'visible', label: 'Visible', defaultValue: true,
      onProps: { iconName: 'Eye' },
      offProps: { iconName: 'EyeOff' }
    }]
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import { visibilityMotion } from './visibilityMotion';

  let {
    visible = true, filled = false, size = 20, class: className = '', style = '', title, duration
  }: {
    visible?: boolean;
    filled?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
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
  class="fluent-system-icon {className}" {style}
  role="img" aria-hidden={title ? undefined : 'true'}
  fill="none" stroke-linecap="round" stroke-linejoin="round">
  {#if title}<title>{title}</title>{/if}
  <defs>
    <clipPath id="{id}-lid"><path d={frame.lid} /></clipPath>
    <mask id="{id}-gap" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
      <rect width="24" height="24" fill="white" />
      <path d={frame.stroke} stroke="black" stroke-width="4.2" opacity={frame.opacity} />
    </mask>
  </defs>
  <g mask="url(#{id}-gap)">
    {#if filled}
      <path fill="currentColor" fill-rule="evenodd" clip-path="url(#{id}-lid)"
        d="{frame.lid} M7.2 12a4.8 4.8 0 1 0 9.6 0 4.8 4.8 0 1 0-9.6 0Z" />
    {/if}
    <circle cx="12" cy="12" r="3.26" fill="currentColor" clip-path="url(#{id}-lid)" />
    <path d={frame.lid} stroke="currentColor" stroke-width="1.75" />
  </g>
  <path d={frame.stroke} stroke="currentColor" stroke-width="1.84" opacity={frame.opacity} />
</svg>

<style>
  .fluent-system-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
  }
</style>
