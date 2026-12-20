<script lang="ts">
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import Button from '../Common/Button.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import type { SourceConnectionCheck } from '$shared/types/onlineMidi';

  let { sourceId, url, name, enabled, disabled, hasCheck, ontoggle, oncheck }: {
    url: string; name: string; enabled: boolean; disabled: boolean; ontoggle: () => Promise<void>;
    sourceId: string; hasCheck: boolean; oncheck: (check: SourceConnectionCheck, online: boolean) => void;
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
        const result = await api.onlineMidi.checkConnection(manifestUrl, id, !online);
        if (current) { reachable = online; oncheck(result, online); }
      } catch {
        if (current && online) {
          const saved = await api.onlineMidi.checkConnection(manifestUrl, id, true).catch(() => null);
          if (current && saved) oncheck(saved, false);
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

<span class="connection" class:enabled class:working={changing || (checking && !hasCheck)} aria-busy={checking || changing}>
  <Button variant="ghost" size="icon" pressed={enabled} disabled={disabled || changing}
    ariaLabel={label} title={feedback}
    onclick={toggle}>
    <span class="plug"><FluentIcon name={enabled ? 'PlugConnected24' : 'PlugDisconnected24'} size={16} /></span>
  </Button>
</span>

<style>
  .connection, .plug { display: inline-flex; }
  .plug { color: var(--text-secondary); transition: color var(--transition-normal); }
  .enabled .plug { color: var(--success-color, #22b96b); }
  .working .plug { animation: pulse calc(var(--anim-duration, .2s) * 4) ease-in-out infinite alternate; }
  @keyframes pulse { to { opacity: .5; } }
  @media (prefers-reduced-motion: reduce) { .connection .plug { animation: none; transition: none; } }
  :global(.no-animations) .connection .plug { animation: none; transition: none; }
</style>
