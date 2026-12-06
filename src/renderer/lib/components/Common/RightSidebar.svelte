<script lang="ts">
  import type { Snippet } from 'svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import { t } from '../../i18n';

  let { collapsed, ontoggle, disabled = false, available = true, label, children }: {
    collapsed: boolean; ontoggle: () => void; disabled?: boolean; available?: boolean; label: string; children: Snippet;
  } = $props();
  const toggleLabel = $derived(t(collapsed ? 'studio.expandSidebar' : 'studio.collapseSidebar'));
</script>

<aside class="right-sidebar" class:collapsed class:unavailable={!available} inert={!available} aria-label={label}>
  <button class="sidebar-gutter" data-tooltip-position="right" onclick={ontoggle}
    title={toggleLabel} aria-label={toggleLabel} aria-expanded={!collapsed}>
    <span class="gutter-line top"></span>
    <span class="gutter-chevron" class:collapsed aria-hidden="true"><FluentIcon name="ChevronRight" size={13} /></span>
    <span class="gutter-line bottom"></span>
  </button>
  <div class="sidebar-container">
    <div class="sidebar-inner" inert={collapsed || disabled}>{@render children()}</div>
  </div>
</aside>

<style>
  .right-sidebar {
    width: 296px;
    height: 100%;
    display: flex;
    position: relative;
    user-select: none;
    transition: width var(--transition-slow, 260ms cubic-bezier(0.215, 0.61, 0.355, 1));
    flex-shrink: 0;
    overflow: hidden;
    isolation: isolate;
  }

  .right-sidebar.collapsed {
    width: 16px;
  }

  .right-sidebar.unavailable { width: 0; }

  .sidebar-gutter {
    border: 0; padding: 0;
    width: 16px;
    height: 100%;
    position: relative;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    user-select: none;
    z-index: 20;
    background: transparent;
  }

  .gutter-line {
    position: absolute;
    left: 50%;
    width: 2px;
    background: rgba(255, 255, 255, 0.25);
    border-radius: 1px;
    opacity: 0;
    transition: transform 0.22s cubic-bezier(0.4, 0, 0.2, 1),
                opacity 0.18s ease-in 0.04s;
    pointer-events: none;
  }

  .gutter-line.top {
    top: 8px;
    bottom: calc(50% + 12px);
    transform: translateX(-50%) scaleY(0);
    transform-origin: bottom center;
  }

  .gutter-line.bottom {
    top: calc(50% + 12px);
    bottom: 8px;
    transform: translateX(-50%) scaleY(0);
    transform-origin: top center;
  }

  .sidebar-gutter:hover .gutter-line {
    opacity: 1;
    transition: transform 0.22s cubic-bezier(0.16, 1, 0.3, 1),
                opacity 0.12s ease-out;
  }

  .sidebar-gutter:hover .gutter-line.top {
    transform: translateX(-50%) scaleY(1);
  }

  .sidebar-gutter:hover .gutter-line.bottom {
    transform: translateX(-50%) scaleY(1);
  }

  .gutter-chevron {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%) rotate(0deg);
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    color: var(--text-tertiary, rgba(255, 255, 255, 0.4));
    pointer-events: none;
    z-index: 2;
    transition: color 0.15s ease, transform var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
  }

  .sidebar-gutter:hover .gutter-chevron {
    color: var(--text-primary, #ffffff);
  }

  .gutter-chevron.collapsed {
    transform: translate(-50%, -50%) rotate(180deg);
  }

  .sidebar-container {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow: hidden;
    background: var(--surface-color, #121212);
    border-radius: 8px 0 0 8px;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    transition: opacity var(--transition-fast, 180ms ease);
  }

  .right-sidebar.collapsed .sidebar-container {
    opacity: 0;
    pointer-events: none;
  }

  .sidebar-inner {
    width: 280px;
    min-width: 280px;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .sidebar-gutter:focus-visible { outline: 2px solid var(--accent-color); outline-offset: -2px; }
</style>
