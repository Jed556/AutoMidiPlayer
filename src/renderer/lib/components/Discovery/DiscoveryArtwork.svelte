<script lang="ts">
  import { tick } from 'svelte';
  import {
    invalidateDiscoveryImage,
    peekDiscoveryImage,
    resolveDiscoveryImage,
    type DiscoveryImagePriority,
  } from '../../utils/discoveryImage';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let {
    sourceId,
    artwork,
    size = 44,
    iconSize = 18,
    radius = 6,
    dataShape,
    priority = 'normal',
  }: {
    sourceId: string;
    artwork?: string;
    size?: number;
    iconSize?: number;
    radius?: number;
    dataShape?: string;
    priority?: DiscoveryImagePriority;
  } = $props();

  let src = $state<string | null>(null);
  let loaded = $state(false);
  let instant = $state(false);
  let imgEl = $state<HTMLImageElement>();
  $effect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const target = artwork;
    const cached = peekDiscoveryImage(sourceId, target);
    loaded = false;
    instant = !!cached;

    async function show(value: string | null) {
      if (signal.aborted) return;
      src = value;
      if (!value) return;
      await tick();
      if (signal.aborted) return;
      if (imgEl?.complete && imgEl.naturalWidth > 0) loaded = true;
      else instant = false;
    }

    void show(cached);
    if (!cached && target) {
      void resolveDiscoveryImage(sourceId, target, { priority, signal }).then(show);
    }
    return () => controller.abort();
  });

  function handleError() {
    invalidateDiscoveryImage(sourceId, artwork);
    src = null;
    loaded = false;
    instant = false;
  }
</script>

<div
  class={['artwork', { instant }]}
  data-shape={dataShape}
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:border-radius={`${radius}px`}
  aria-hidden="true"
>
  <span class={['placeholder', { hidden: loaded }]}>
    <FluentIcon name="MusicNote2" size={iconSize} />
  </span>
  {#if src}
    <img
      bind:this={imgEl}
      {src}
      alt=""
      decoding="async"
      draggable="false"
      class={{ loaded }}
      onload={() => loaded = true}
      onerror={handleError}
    />
  {/if}
</div>

<style>
  .artwork {
    position: relative;
    flex: none;
    background: var(--control-fill);
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  .placeholder {
    display: grid;
    place-items: center;
    opacity: 1;
    transition: opacity var(--transition-normal, 0.25s ease);
  }
  .placeholder.hidden {
    opacity: 0;
  }
  .placeholder :global(svg) {
    opacity: 0.35;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    opacity: 0;
    transition: opacity var(--transition-normal, 0.25s ease);
  }
  img.loaded {
    opacity: 1;
  }
  .instant .placeholder,
  .instant img {
    transition: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .placeholder, img { transition: none; }
  }
  :global(.no-animations) .placeholder,
  :global(.no-animations) img {
    transition: none;
  }
</style>
