<script lang="ts">
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { tooltip } from '../../actions/tooltip';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { url, enabled = true }: { url: string; enabled?: boolean } = $props();
  let connected = $state(false);
  const label = $derived(t(connected ? 'settings.sourceConnected' : 'settings.sourceDisconnected'));
  $effect(() => {
    let current = true;
    connected = false;
    if (!enabled) return;
    api.onlineMidi.checkConnection(url).then(
      () => { if (current) connected = true; },
      () => { if (current) connected = false; },
    );
    return () => { current = false; };
  });
</script>

<span class="connection" use:tooltip={label}>
  <FluentIcon name={connected ? 'PlugConnected24' : 'PlugDisconnected24'} size={13} />
  <span class="tag-label">{t(connected ? 'systemInfo.connected' : 'systemInfo.disconnected')}</span>
</span>

<style>
  .connection { display: inline-flex; width: fit-content; align-items: center; gap: 4px; font-size: 12px; line-height: 1; }
  .tag-label { line-height: 1; }
</style>
