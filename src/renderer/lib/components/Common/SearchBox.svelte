<script lang="ts">
  import { tick } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { searchOverflow } from '../../actions/searchOverflow';
  import { animationStore } from '../../state/animationStore.svelte';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  interface Props {
    value?: string;
    placeholder: string;
    /** Use a persistent field instead of a collapsible toolbar search. */
    expandable?: boolean;
    width?: string;
    onkeydown?: (event: KeyboardEvent) => void;
  }

  let {
    value = $bindable(''),
    placeholder,
    expandable = true,
    width,
    onkeydown,
  }: Props = $props();

  const inputId = $props.id();
  let open = $state(false);
  let container = $state<HTMLDivElement>();
  let input = $state<HTMLInputElement>();
  let trigger = $state<HTMLButtonElement>();
  const expanded = $derived(!expandable || open || value.length > 0);

  async function openSearch() {
    open = true;
    await tick();
    // Focus immediately so typing and tabbing never wait for the reveal.
    input?.focus({ preventScroll: true });
  }

  async function clearSearch() {
    value = '';
    open = false;
    await tick();
    (expandable ? trigger : input)?.focus({ preventScroll: true });
  }

  function handleFocusOut(event: FocusEvent) {
    if (!container?.contains(event.relatedTarget as Node | null) && !value) {
      open = false;
    }
  }
</script>

<div
  class={['search-box', { expanded, 'has-query': value.length > 0, 'no-motion': animationStore.isOff }]}
  data-direction={animationStore.searchExpansionDirection}
  style:--search-beat={`${animationStore.timing}s`}
  style:--search-expanded-width={width}
  style:width={expandable ? undefined : width ?? '100%'}
  bind:this={container}
  onfocusout={handleFocusOut}
>
  <div class="search-surface" aria-hidden="true"></div>

  {#if !expandable}
    <span class="search-trigger fixed-icon" aria-hidden="true">
      <FluentIcon name="Search" size={14} />
    </span>
  {:else}
    <!-- A fractional grid track moves toolbar neighbors without scaling text or icons. -->
    <div class="search-size" aria-hidden="true"></div>
    <button
      type="button"
      class="search-trigger theme-ghost-button"
      bind:this={trigger}
      onclick={openSearch}
      title={placeholder}
      aria-label={placeholder}
      aria-expanded={expanded}
      aria-controls={inputId}
      tabindex={expanded ? -1 : 0}
    >
      <FluentIcon name="Search" size={14} />
    </button>
  {/if}

  <div class="search-field" inert={!expanded}>
    <input
      id={inputId}
      type="text"
      {placeholder}
      aria-label={placeholder}
      autocomplete="off"
      spellcheck="false"
      bind:value
      bind:this={input}
      {@attach fromAction(searchOverflow, () => ({ value, placeholder }))}
      onkeydown={(event) => {
        if (event.isComposing) return;
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          void clearSearch();
        } else onkeydown?.(event);
      }}
    />
    {#if value}
      <button
        type="button"
        class="clear-search theme-ghost-button"
        onclick={clearSearch}
        aria-label={t('common.clearSearch')}
        title={t('common.clearSearch')}
      >
        <FluentIcon name="Dismiss" size={12} />
      </button>
    {/if}
  </div>
</div>

<style>
  .search-box {
    --search-ease: cubic-bezier(0.22, 1, 0.36, 1);
    position: relative;
    display: grid;
    grid-template-columns: minmax(32px, 0fr);
    flex: 0 0 auto;
    height: 32px;
    border-radius: 16px;
    isolation: isolate;
    transition: grid-template-columns calc(var(--search-beat) * 1.25) var(--search-ease);
  }

  .expanded {
    grid-template-columns: minmax(32px, 1fr);
  }

  .search-size {
    width: var(--search-expanded-width, 240px);
    min-width: 0;
    max-width: var(--search-expanded-width, max(32px, calc(100cqi - 224px)));
    overflow: hidden;
  }

  .search-surface,
  .search-field {
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }

  .search-surface {
    /* Paint the fill and continuous border together, without translucent layers. */
    box-sizing: border-box;
    background: color-mix(in srgb, var(--bg-primary) 92%, var(--text-primary));
    border: 1px solid color-mix(in srgb, var(--bg-primary) 65%, var(--text-primary));
    visibility: hidden;
    transition: visibility 0s linear calc(var(--search-beat) * 1.25),
      background-color calc(var(--search-beat) * 1.25) ease,
      border-color calc(var(--search-beat) * 1.25) ease;
    pointer-events: none;
  }

  .expanded .search-surface {
    visibility: visible;
    transition-delay: 0s;
  }

  .expanded:focus-within .search-surface {
    background: var(--control-fill-hover, rgba(255, 255, 255, 0.18));
  }

  .expanded:has(input:focus-visible) .search-surface {
    border-color: var(--accent-color);
  }

  .search-trigger {
    position: absolute;
    inset: 0 auto 0 0;
    display: grid;
    place-items: center;
    width: 32px;
    padding: 0;
    border-radius: 50%;
    z-index: 1;
  }

  .search-trigger:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 3px;
  }

  .fixed-icon {
    pointer-events: none;
    color: var(--text-secondary);
  }

  .search-field {
    overflow: hidden;
    pointer-events: none;
    opacity: 0;
    transition: opacity calc(var(--search-beat) * 1.25) ease;
  }

  .expanded .search-field {
    opacity: 1;
    pointer-events: auto;
  }

  input {
    position: absolute;
    inset: 0;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    min-width: 0;
    padding: 0 28px 0 31px;
    border: none;
    outline: none;
    border-radius: inherit;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
  }

  input::placeholder {
    color: var(--text-tertiary);
    opacity: 1;
  }

  .clear-search {
    position: absolute;
    inset: 6px 5px 6px auto;
    display: grid;
    place-items: center;
    width: 20px;
    padding: 0;
    border-radius: 50%;
  }

  .clear-search:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: -2px;
  }

  /* Typed text must become readable even if the opening sequence is still running. */
  .has-query,
  .has-query *,
  .no-motion,
  .no-motion * {
    transition: none !important;
  }

  @media (prefers-reduced-motion: reduce) {
    .search-box,
    .search-box * {
      transition: none !important;
    }
  }
</style>
