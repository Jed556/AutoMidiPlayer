<script lang="ts">
  let { text = '' }: { text?: string } = $props();
</script>

{#each text.split('→') as part, i}{#if i}<span class="path-arrow">→</span>{/if}{part}{/each}

<style>
  /* Keep the separator in selectable text and in WrappingText's moving lines. */
  .path-arrow, :global([data-run="→"]::before) {
    display: inline-block;
    width: .9em;
    -webkit-text-fill-color: transparent;
    background: currentColor;
    mask: url('../Icons/path-arrow.svg') center / contain no-repeat;
  }
</style>
