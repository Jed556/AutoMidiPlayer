<script lang="ts">
  import type { Snippet } from 'svelte';
  import { tooltip } from '../../../actions/tooltip';
  import FluentIcon from '../../Icons/FluentIcon.svelte';
  import { revealFromLeft } from './sourceTransitions';

  let {
    label, icon, size = 13, title, tone, status = false, children, onopen, actionLabel,
  }: {
    label: string;
    icon?: string;
    size?: number;
    title?: string;
    tone?: 'warning' | 'verification' | 'error' | 'active';
    status?: boolean;
    children?: Snippet;
    onopen?: () => void;
    actionLabel?: string;
  } = $props();
</script>

{#snippet content()}
  {#if icon}<FluentIcon name={icon} {size} />{/if}
  {@render children?.()}
  <span role={status ? 'status' : undefined}>{label}</span>
{/snippet}

{#if onopen}
  <button type="button" class="tag" data-tone={tone} transition:revealFromLeft|global
    aria-haspopup="dialog" aria-label={actionLabel} {@attach tooltip(() => title)} onclick={onopen}>
    {@render content()}
  </button>
{:else}
  <small class="tag" data-tone={tone} transition:revealFromLeft|global {@attach tooltip(() => title)}>
    {@render content()}
  </small>
{/if}

<style>
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    width: fit-content;
    max-width: 100%;
    font: inherit;
    font-size: 12px;
    line-height: 1;
    color: inherit;
  }
  /* Keep the label intact while the outer gradient mask opens. */
  .tag > span { flex: none; white-space: nowrap; }
  button.tag {
    background: transparent;
    border: 0;
    border-radius: 2px;
    padding: 2px 0;
    margin: -2px 0;
    cursor: pointer;
  }
  button:is(:hover, :focus-visible) > span { text-decoration: underline; text-underline-offset: 2px; }
  button:focus-visible { outline: 2px solid currentColor; outline-offset: 1px; }
  [data-tone="active"] { color: var(--accent-color); }
  [data-tone="warning"] { color: var(--warning-color, #e6a23b); }
  [data-tone="error"] { color: color-mix(in srgb, var(--danger-color) 78%, var(--text-primary)); }
  [data-tone="verification"] { color: #f6821f; }
  :global(:root[data-theme="light"]) [data-tone="verification"] { color: #984400; }
</style>
