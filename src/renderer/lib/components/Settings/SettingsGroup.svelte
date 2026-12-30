<script lang="ts">
  import type { Snippet } from 'svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import WrappingText from '../Text/WrappingText.svelte';

  interface Props {
    title: string;
    description?: string;
    summary?: Snippet;
    expanded: boolean;
    children: Snippet;
  }

  let { title, description, summary, expanded = $bindable(), children }: Props = $props();
  const panelId = $props.id();
</script>

<div class="sub-group-card">
  <button
    type="button"
    class="sub-group-header"
    aria-controls={panelId}
    aria-expanded={expanded}
    onclick={() => expanded = !expanded}
  >
    <span class="sub-group-title-row">
      <span class="sub-group-title"><WrappingText text={title} /></span>
      {#if description}
        <span class="sub-group-desc"><WrappingText text={description} /></span>
      {/if}
    </span>
    {#if summary}
      <span class="summary" aria-hidden="true">{@render summary()}</span>
    {/if}
    <span class="expand-chevron" aria-hidden="true">
      <FluentIcon name="ChevronDown" size={14} />
    </span>
  </button>

  <div id={panelId} class={['card-accordion', { expanded }]} inert={!expanded}>
    <div class="card-accordion-inner">
      <div class="card-accordion-content">{@render children()}</div>
    </div>
  </div>
</div>

<style>
  .sub-group-card {
    border-radius: 6px;
    background: var(--control-fill, rgba(255, 255, 255, 0.02));
    overflow: hidden;
  }

  .sub-group-header {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    background: transparent;
    border: none;
    border-radius: inherit;
    cursor: pointer;
    text-align: left;
  }

  .sub-group-header:hover {
    background: var(--control-fill-hover, rgba(255, 255, 255, 0.04));
  }

  .sub-group-header:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .sub-group-title-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sub-group-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .sub-group-desc {
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .summary {
    flex: 1 1 0;
    min-width: 0;
    color: var(--text-secondary);
    font-size: 12px;
    transition: opacity var(--transition-normal);
  }

  [aria-expanded="true"] .summary { opacity: 0; }

  .expand-chevron {
    color: var(--text-secondary);
    display: inline-flex;
    flex: none;
    transition: transform var(--transition-fast);
  }

  [aria-expanded="true"] .expand-chevron { transform: rotate(180deg); }

  @media (prefers-reduced-motion: reduce) {
    .summary, .expand-chevron, .card-accordion, .card-accordion-inner, .card-accordion-content {
      transition: none !important;
    }
  }
</style>
