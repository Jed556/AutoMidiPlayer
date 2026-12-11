<script lang="ts">
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import type { SourceCompatibilityWarning } from '$shared/types/onlineMidi';

  let { sourceId, url, name, enabled, disabled, ontoggle, oncompatibility }: {
    url: string; name: string; enabled: boolean; disabled: boolean; ontoggle: () => Promise<void>;
    sourceId: string; oncompatibility: (warning: SourceCompatibilityWarning | null) => void;
  } = $props();
  let checking = $state(false);
  let changing = $state(false);
  let reachable = $state(false);
  const label = $derived(t(enabled ? 'sourceAccount.disconnect' : 'sourceAccount.connect', { name }));
  const feedback = $derived(changing || checking
    ? t(changing && enabled ? 'sourceAccount.disconnecting' : 'sourceAccount.connecting')
    : enabled && !reachable ? label + ' · ' + t('settings.sourceDisconnected') : label);
  $effect(() => {
    let current = true;
    reachable = false;
    checking = enabled;
    if (!url) return;
    const online = enabled;
    const manifestUrl = url;
    const id = sourceId;
    async function check() {
      try {
        const warning = await api.onlineMidi.checkConnection(manifestUrl, id, !online);
        if (current) { reachable = online; oncompatibility(warning); }
      } catch {
        if (current && online) {
          const saved = await api.onlineMidi.checkConnection(manifestUrl, id, true).catch(() => null);
          if (current) oncompatibility(saved);
        }
      } finally {
        if (current) checking = false;
      }
    }
    void check();
    return () => { current = false; };
  });
  async function toggle() {
    changing = true;
    try { await ontoggle(); } finally { changing = false; }
  }
</script>

<span class="connection" class:enabled class:working={checking || changing} aria-busy={checking || changing}>
  <Button variant="ghost" size="icon" pressed={enabled} disabled={disabled || changing}
    ariaLabel={label} title={feedback}
    onclick={toggle}>
    {#key enabled}
      <span class="plug"><FluentIcon name={enabled ? 'PlugConnected24' : 'PlugDisconnected24'} size={16} /></span>
    {/key}
  </Button>
</span>

<style>
  .connection, .plug { display: inline-flex; }
  .plug { color: var(--text-secondary); animation: disconnect var(--transition-normal); }
  .enabled .plug { color: var(--success-color, #22b96b); animation-name: connect; }
  .working .plug { animation: pulse calc(var(--anim-duration, .2s) * 4) ease-in-out infinite alternate; }
  @keyframes connect { from { opacity: .3; transform: translateX(-3px) scale(.78); } }
  @keyframes disconnect { from { opacity: .3; transform: translateX(3px) scale(.78); } }
  @keyframes pulse { to { opacity: .5; transform: scale(.88); } }
  @media (prefers-reduced-motion: reduce) { .connection .plug { animation: none; } }
  :global(.no-animations) .connection .plug { animation: none; }
</style>
