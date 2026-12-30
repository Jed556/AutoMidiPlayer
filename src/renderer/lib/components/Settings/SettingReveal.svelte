<script lang="ts">
  import type { Snippet } from 'svelte';

  let { open, children }: { open: boolean; children: Snippet } = $props();
</script>

<div class={['setting-reveal', { open }]} inert={!open}>
  <div class="edge">
    <div class="fields">{@render children()}</div>
  </div>
</div>

<style>
  .setting-reveal {
    display: grid;
    grid-template-rows: 0fr;
    transition: grid-template-rows var(--transition-slow);
  }

  .edge {
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    visibility: hidden;
    /* Move the soft edge above the field once open so text stays sharp. */
    mask-image: linear-gradient(to bottom, transparent, #000 12px);
    mask-size: 100% calc(100% + 12px);
    mask-repeat: no-repeat;
    mask-position: 0 0;
    transition: mask-position var(--transition-slow), visibility var(--transition-slow);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 8px;
    transform: translateY(-100%);
    transition: transform var(--transition-slow);
  }

  .open { grid-template-rows: 1fr; }
  .open .edge { mask-position: 0 100%; visibility: visible; }
  .open .fields { transform: translateY(0); }

  :global(.no-animations) .setting-reveal,
  :global(.no-animations) .edge,
  :global(.no-animations) .fields { transition: none; }
  @media (prefers-reduced-motion: reduce) {
    .setting-reveal, .edge, .fields { transition: none; }
    /* Number steppers also transition the inherited visibility change. */
    .fields :global(*) { transition-duration: 0s !important; }
  }
</style>
