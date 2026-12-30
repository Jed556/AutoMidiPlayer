<script lang="ts">
  import { untrack, type Snippet } from 'svelte';

  let { tabs, value, children }: {
    tabs: readonly { id: string }[];
    value: string;
    children: Snippet<[id: string]>;
  } = $props();

  const index = $derived(Math.max(0, tabs.findIndex(tab => tab.id === value)));
  let viewport: HTMLDivElement;
  let strip: HTMLDivElement;
  let edgeColor = '#000';
  let first = $state(untrack(() => index));
  let last = $state(untrack(() => index));

  // Keep the entire path mounted through jumps and rapid reversals. Once the
  // CSS slide settles, release offscreen lists, controls and their listeners.
  $effect.pre(() => {
    const target = index;
    first = Math.min(untrack(() => first), target);
    last = Math.max(untrack(() => last), target);
  });
  $effect(() => {
    const target = index;
    const [slide] = strip.getAnimations();
    if (!slide?.effect) {
      edgeColor = '#000';
      first = last = target;
      return;
    }

    // Use the actual CSS duration, including shortened reversals.
    const fade = viewport.animate([
      { '--gradient-sweep-mask': edgeColor, easing: 'ease-out' },
      { '--gradient-sweep-mask': 'transparent', offset: 0.25 },
      { '--gradient-sweep-mask': 'transparent', offset: 0.45, easing: 'ease-in-out' },
      { '--gradient-sweep-mask': '#000' },
    ], { duration: Number(slide.effect.getComputedTiming().endTime) });
    if (slide.startTime !== null) fade.startTime = slide.startTime;

    let current = true;
    void Promise.allSettled([slide.finished]).then(() => {
      if (current) first = last = target;
    });
    return () => {
      current = false;
      // A new tab may interrupt either half of the fade.
      edgeColor = fade.playState === 'running' && viewport?.isConnected
        ? getComputedStyle(viewport).getPropertyValue('--gradient-sweep-mask')
        : '#000';
      fade.cancel();
    };
  });
</script>

<div class={['panel-viewport', { sliding: first !== last }]} bind:this={viewport}>
  <div class="panel-strip" bind:this={strip} style:--tab-index={index}>
    {#each tabs as tab, i (tab.id)}
      <div class="panel" inert={i !== index}>
        {#if first <= i && i <= last}
          {@render children(tab.id)}
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .panel-viewport {
    flex: 1;
    min-height: 0;
    overflow: clip;
  }

  /* Anchor both fades to the sidebar edges while the panels pass underneath. */
  .panel-viewport.sliding {
    mask-image: linear-gradient(to right,
      var(--gradient-sweep-mask), #000 28px, #000 calc(100% - 28px), var(--gradient-sweep-mask));
  }

  .panel-strip {
    --gradient-sweep-mask: #000;
    display: flex;
    height: 100%;
    transform: translateX(calc(var(--tab-index) * -100%));
    transition: transform var(--transition-slow);
  }

  .panel {
    display: flex;
    flex-direction: column;
    flex: 0 0 100%;
    min-width: 0;
    min-height: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .panel-viewport.sliding { mask-image: none; }
    .panel-strip { transition: none; }
  }
</style>
