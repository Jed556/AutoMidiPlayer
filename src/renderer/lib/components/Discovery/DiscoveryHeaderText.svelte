<script lang="ts">
  let { text }: { text: string } = $props();
  let viewportWidth = $state(0);
  let textWidth = $state(0);
  const overflow = $derived(viewportWidth > 0 && textWidth > viewportWidth);
  const gap = 40;
  const distance = $derived(textWidth + gap);
</script>

<span class={['viewport', { overflow }]}
  bind:contentRect={null, (rect: DOMRectReadOnly) => viewportWidth = rect.width}
  title={overflow ? text : undefined} data-tooltip-disabled={!overflow ? 'true' : undefined}>
  {#key text}
    <span class="line" bind:contentRect={null, (rect: DOMRectReadOnly) => textWidth = rect.width}
      style:--distance="{distance}px" style:--duration="{distance / 32}s">
      {text}{#if overflow}<span class="copy" aria-hidden="true">{text}</span>{/if}
    </span>
  {/key}
</span>

<style>
  .viewport { display: block; min-width: 0; overflow: hidden; white-space: nowrap; }
  .line { display: block; position: relative; width: max-content; }
  .copy { position: absolute; top: 0; left: var(--distance); }
  .overflow { mask-image: linear-gradient(to right, #000 calc(100% - 24px), transparent); }
  @media (prefers-reduced-motion: no-preference) {
    :global(html:not(.no-animations)) .overflow {
      mask-image: linear-gradient(to right, transparent, #000 16px, #000 calc(100% - 24px), transparent);
    }
    :global(html:not(.no-animations)) .overflow .line {
      animation: scroll var(--duration) linear var(--anim-duration, 0.2s) infinite;
    }
  }
  @keyframes scroll { to { transform: translateX(calc(-1 * var(--distance))); } }
</style>
