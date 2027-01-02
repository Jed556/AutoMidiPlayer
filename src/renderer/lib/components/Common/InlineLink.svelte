<script lang="ts">
  import type { Snippet } from 'svelte';
  import { openExternalLink } from '../../utils/openExternalLink';

  type Props = {
    children: Snippet;
    title?: string;
    class?: string;
  } & (
    | { href: string; onclick?: never; trailing?: Snippet }
    | { href?: never; onclick: (event: MouseEvent) => void; trailing?: never }
  );

  let { children, href, onclick, title, class: className, trailing }: Props = $props();
</script>

{#if href !== undefined}
  <a {href} {title} class={className} target="_blank" rel="noopener noreferrer" onclick={openExternalLink}>
    <span><span class="link-text">{@render children()}</span></span>
    {@render trailing?.()}
  </a>
{:else}
  <button type="button" {title} class={className} {onclick}>
    <span class="link-text">{@render children()}</span>
  </button>
{/if}

<style>
  a, button {
    font: inherit;
    color: var(--accent);
    cursor: pointer;
    text-decoration: none;
    transition: opacity var(--transition-fast);
  }

  button {
    background: none;
    border: 0;
    padding: 0;
  }

  :is(a, button):is(:hover, :focus-visible) {
    opacity: 0.9;
  }

  :is(a, button):focus-visible {
    outline: 2px solid currentColor;
    outline-offset: 0;
    border-radius: 2px;
  }
</style>
