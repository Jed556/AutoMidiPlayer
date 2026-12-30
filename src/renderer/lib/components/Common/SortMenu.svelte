<script lang="ts" generics="T extends string">
  import { tick } from 'svelte';
  import { cubicInOut } from 'svelte/easing';
  import { scaleFade } from '../../utils/transitions';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { options, value, title, open = $bindable(false), exiting = $bindable(false), direction, onselect, ondirection }: {
    options: readonly { value: T; label: string }[];
    value: T;
    title: string;
    open?: boolean;
    exiting?: boolean;
    direction?: 'asc' | 'desc';
    onselect: (value: T) => void;
    ondirection?: (value: 'asc' | 'desc') => void;
  } = $props();
  let trigger: HTMLButtonElement;
  let menu = $state<HTMLDivElement>();
  const label = $derived(options.find(option => option.value === value)?.label ?? title);

  async function toggle(event: MouseEvent) {
    event.stopPropagation();
    open = !open;
    if (open) {
      await tick();
      menu?.querySelector<HTMLButtonElement>('.selected')?.focus({ preventScroll: true });
    }
  }
  function close() {
    open = false;
    trigger.focus({ preventScroll: true });
  }
  function navigate(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.stopPropagation();
      close();
    } else if (menu && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault();
      const buttons = Array.from(menu.querySelectorAll('button'));
      const next = buttons.indexOf(document.activeElement as HTMLButtonElement) + (event.key === 'ArrowDown' ? 1 : -1);
      buttons[(next + buttons.length) % buttons.length]?.focus();
    }
  }
</script>

<svelte:window onclick={() => open = false} />
<div class="filter-wrap" onfocusout={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) open = false; }}>
  <button type="button" class={['ghost-filter-btn theme-ghost-button', { 'is-active': open }]} bind:this={trigger}
    onclick={toggle} {title} aria-label={title + ' · ' + label} aria-haspopup="menu" aria-expanded={open}>
    <span class="filter-label">{label}</span><FluentIcon name="List" size={12} />
  </button>
  {#if open}
    <div class="sort-menu" role="menu" aria-label={title} tabindex="-1" bind:this={menu} onkeydown={navigate}
      transition:scaleFade={{ start: 0.94, easing: cubicInOut }}
      onintrostart={() => exiting = false} onoutrostart={() => exiting = true} onoutroend={() => exiting = false}>
      <div class="sort-menu-header">{title}</div>
      {#each options as opt (opt.value)}
        <button type="button" role="menuitemradio" aria-checked={value === opt.value} class={['sort-menu-option', { selected: value === opt.value }]}
          onclick={() => { onselect(opt.value); close(); }}>
          <span>{opt.label}</span>
          {#if value === opt.value}<FluentIcon name="Checkmark" size={14} class="check-icon" />{/if}
        </button>
      {/each}
      {#if direction && ondirection}
        <div class="sort-menu-divider" role="separator"></div>
        {#each ['asc', 'desc'] as order}
          <button type="button" role="menuitemradio" aria-checked={direction === order} class={['sort-menu-option', { selected: direction === order }]}
            onclick={() => { ondirection?.(order === 'asc' ? 'asc' : 'desc'); close(); }}>
            <span>{t(order === 'asc' ? 'songs.sortAscending' : 'songs.sortDescending')}</span>
            {#if direction === order}<FluentIcon name="Checkmark" size={14} class="check-icon" />{/if}
          </button>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  /* Ghost Filter / Sort button */
  .filter-wrap {
    position: relative;
  }

  .ghost-filter-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 8px;
    border-radius: 4px;
    font-size: 12.5px;
    font-weight: 500;
    font-family: inherit;
    user-select: none;
  }

  .filter-label {
    white-space: nowrap;
  }

  /* Sort dropdown flyout menu */
  .sort-menu {
    position: absolute;
    transform-origin: top right;
    top: calc(100% + 4px);
    right: 0;
    background: var(--bg-dialog, var(--card-bg, #27272A));
    border: none;
    border-radius: var(--radius-md, 8px);
    box-shadow: var(--popup-shadow);
    z-index: 2147483646;
    min-width: 170px;
    max-height: 60vh;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sort-menu-header {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    color: var(--text-tertiary);
    padding: 6px 10px 4px 10px;
    letter-spacing: 0.05em;
  }

  .sort-menu-divider {
    height: 1px;
    margin: 4px 10px;
    background: var(--divider-color);
  }

  .sort-menu-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border-radius: 4px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
    width: 100%;
    font-family: inherit;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .sort-menu-option:hover {
    background: var(--card-highlight, #3F3F3F);
    color: var(--text-primary);
  }

  .sort-menu-option.selected {
    color: var(--accent-color, #1db954);
    font-weight: 600;
  }

  .sort-menu-option :global(.check-icon) {
    color: var(--accent-color, #1db954);
  }
</style>
