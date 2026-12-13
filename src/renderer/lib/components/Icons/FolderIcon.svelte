<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const metadata: IconMetadata = {
    name: 'Folder',
    description: 'The front cover folds forward to reveal the tab.',
    animationParamId: 'hovered',
    params: [{ type: 'toggle', id: 'hovered', label: 'Open', defaultValue: false }]
  };
</script>

<script lang="ts">
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { animationStore } from '../../state/animationStore.svelte';
  import { iconButton } from './iconButton';
  import { folderBack, folderBackMaskHeight, folderCover } from './folderMotion';

  interface Props {
    linked?: boolean;
    filled?: boolean;
    hovered?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
  }

  let {
    linked = false, filled = false, hovered, size = 16,
    class: className = '', style = '', title, duration
  }: Props = $props();

  const id = $props.id();
  let inside = $state(false);
  const open = new Tween(0, { easing: cubicOut });
  const front = $derived(folderCover(open.current));
  $effect(() => {
    const disabled = animationStore.isOff || prefersReducedMotion.current;
    void open.set((hovered ?? inside) && !disabled ? 1 : 0, {
      duration: disabled ? 0 : (duration ?? animationStore.timing) * 1000
    });
  });
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width={size} height={size}
  class="fluent-system-icon {className}" {style}
  use:iconButton={{ hover: value => inside = value }}
  role="img" aria-hidden={title ? undefined : 'true'}
  stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"
  fill={filled ? 'currentColor' : 'none'}
>
  {#if title}<title>{title}</title>{/if}
  <defs>
    {#if linked}
      <mask id="{id}-badge" maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="16">
        <rect width="18" height="16" fill="white" stroke="none" />
        <rect x="7.43" y="9.43" width="11" height="5.43" rx="2.71" fill="black" stroke="none" />
      </mask>
    {/if}
    <mask id="{id}-seam" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16">
      <rect width="16" height="16" fill="white" stroke="none" />
      <path d={front} stroke="black" fill="black" stroke-width={filled ? 3 : 0} />
      {#if filled}
        <rect width="16" height={folderBackMaskHeight(open.current)} fill="white" stroke="none" />
      {/if}
    </mask>
  </defs>
  <g mask={linked ? `url(#${id}-badge)` : undefined}>
    <path d={folderBack} mask="url(#{id}-seam)" />
    <path d={front} />
  </g>
  {#if linked}
    <!-- Fluent FolderLink28 badge, anchored independently of the moving cover. -->
    <path transform="scale(0.57142857)" stroke-width="1.5" fill="none"
      d="M18.25 18.25h-.5a3 3 0 0 0 0 6h.5 M22.75 18.25h.5a3 3 0 0 1 0 6h-.5 M17.75 21.25h5.5" />
  {/if}
</svg>

<style>
  .fluent-system-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
    overflow: visible;
  }
</style>
