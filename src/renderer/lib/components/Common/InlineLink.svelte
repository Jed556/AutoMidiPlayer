<script lang="ts">
  import type { Snippet } from 'svelte';
  import { openExternalLink } from '../../utils/openExternalLink';

  type Props = {
    children: Snippet;
    title?: string;
    class?: string;
  } & (
    | { href: string; onclick?: never }
    | { href?: never; onclick: (event: MouseEvent) => void }
  );

  let { children, href, onclick, title, class: className }: Props = $props();
</script>

{#if href !== undefined}
  <a {href} {title} class={className} target="_blank" rel="noopener noreferrer" onclick={openExternalLink}>
    {@render children()}
  </a>
{:else}
  <button type="button" {title} class={className} {onclick}>{@render children()}</button>
{/if}

<style>
  a, button {
    font: inherit;
    color: var(--accent);
    cursor: pointer;
    text-decoration: none;
    text-underline-offset: 2px;
    transition: opacity var(--transition-fast);
  }

  button {
    background: none;
    border: 0;
    padding: 0;
  }

  :is(a, button):is(:hover, :focus-visible) {
    text-decoration: underline;
    opacity: 0.9;
  }

  :is(a, button):focus-visible {
    outline: 2px solid currentColor;
    outline-offset: 0;
    border-radius: 2px;
  }
</style>
