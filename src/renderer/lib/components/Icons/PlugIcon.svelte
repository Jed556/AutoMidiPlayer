<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const metadata: IconMetadata = {
    name: 'Plug',
    description: 'The plugs slide together and the pins disappear into the socket.',
    animationParamId: 'connection',
    params: [{
      type: 'option', id: 'connection', label: 'Connection', defaultValue: 'connected',
      options: [
        { label: 'Connected', value: 'connected', props: { iconName: 'PlugConnected24' } },
        { label: 'Disconnected', value: 'disconnected', props: { iconName: 'PlugDisconnected24' } }
      ]
    }]
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { backOut, cubicInOut } from 'svelte/easing';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';

  interface Props {
    connected: boolean;
    filled?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
  }

  let {
    connected, filled = false, size = 16, class: className = '', style = '', title, duration
  }: Props = $props();

  const id = $props.id();
  const seated = 0.8;
  const target = $derived(connected ? seated : 3.9);
  const travel = new Tween(untrack(() => target), { easing: t => backOut(cubicInOut(t)) });
  const offset = $derived(travel.current);
  // Both plugs use this same shell. Only the separation and exposed wire change.
  const shell = 'M-.8-3.5V3.5a1 1 0 0 1-1 1H-2a4.5 4.5 0 0 1 0-9h.2a1 1 0 0 1 1 1Z';

  $effect(() => {
    const reduced = animationStore.isOff || prefersReducedMotion.current;
    if (!reduced && travel.target === target) return;
    void travel.set(target, { duration: reduced ? 0 : (duration ?? animationStore.timing * 2) * 1000 });
  });
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width={size} height={size}
  class="fluent-system-icon {className}" {style}
  role="img" aria-hidden={title ? undefined : 'true'}
>
  {#if title}<title>{title}</title>{/if}
  <defs>
    <clipPath id="{id}-pins">
      <!-- Overlap the shell slightly so the pins do not show a hairline at their base. -->
      <rect x="-0.6" y="-4" width={Math.max(0, 2 * (offset - seated))} height="8" />
    </clipPath>
  </defs>
  <g transform="translate(12 12) rotate(-45)" stroke="currentColor" stroke-width="1.6"
    stroke-linecap="round" fill={filled ? 'currentColor' : 'none'}>
    <path d={`M-13 0H${-offset - 6.5}M13 0H${offset + 6.5}`} />
    <g transform="translate({-offset} 0)">
      <path d={shell} />
      <path clip-path="url(#{id}-pins)" d="M0 -2H2.5M0 2H2.5" />
    </g>
    <path d={shell} transform="translate({offset} 0) rotate(180)" />
  </g>
</svg>

<style>
  .fluent-system-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
  }
</style>
