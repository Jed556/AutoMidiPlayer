<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  const controls = [
    { action: 'minimize', icon: 'WindowMinimize', label: 'titleBar.minimize' },
    { action: 'maximize', icon: 'WindowMaximize', label: 'titleBar.maximize' },
    { action: 'close', icon: 'WindowClose', label: 'titleBar.close' },
  ] as const;
  type Control = typeof controls[number]['action'];

  let isMaximized = $state(false);
  let hovered = $state<Control | null>(null);
  let focused = $state<Control | null>(null);
  let minimizeTrigger = $state(0);
  let revision = 0;

  // A resize can arrive during a maximize request or while changing screens.
  async function syncMaximized(toggle = false) {
    const current = ++revision;
    const maximized = await (toggle ? api.window.maximize() : api.window.isMaximized()).catch(() => false);
    if (current === revision) isMaximized = maximized;
  }

  onMount(() => {
    const stopListening = api.window.onResized(() => { void syncMaximized(); });
    void syncMaximized();
    return () => {
      revision++;
      stopListening();
    };
  });

  function activate(action: Control) {
    if (action === 'maximize') return syncMaximized(true);
    if (action === 'minimize') {
      minimizeTrigger++;
      hovered = null;
    }
    return api.window[action]().catch(console.warn);
  }
</script>

<div class="window-buttons">
  {#each controls as { action, icon, label }}
    <button
      type="button"
      class="win-btn {action}"
      aria-label={t(label)}
      onpointerenter={() => hovered = action}
      onpointerleave={() => hovered = null}
      onfocus={event => focused = event.currentTarget.matches(':focus-visible') ? action : null}
      onblur={() => focused = null}
      onclick={() => activate(action)}
    >
      <FluentIcon
        name={icon}
        size={12}
        maximized={isMaximized}
        trigger={action === 'minimize' ? minimizeTrigger : undefined}
        hovered={hovered === action || focused === action}
      />
    </button>
  {/each}
</div>

<style>
  .window-buttons {
    display: flex;
    height: 100%;
    -webkit-app-region: no-drag;
  }
  .win-btn {
    height: 100%;
    width: 44px;
    flex-shrink: 0;
    padding: 0;
    background: transparent;
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background var(--transition-fast), color var(--transition-fast);
  }
  .win-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
  .win-btn.close {
    opacity: 0.7;
    transition: background var(--transition-fast), color var(--transition-fast), opacity var(--transition-fast);
  }
  .win-btn.close:hover,
  .win-btn.close:focus-visible {
    background: #e81123;
    color: #ffffff;
    opacity: 1;
  }
</style>
