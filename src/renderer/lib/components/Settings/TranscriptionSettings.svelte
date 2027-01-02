<script lang="ts">
  import { onMount } from 'svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { converterStore } from '../../state/converterStore.svelte';
  import { t } from '../../i18n';
  import TimeFields from '../Common/TimeFields.svelte';
  import ToggleSwitch from '../Common/ToggleSwitch.svelte';
  import SettingReveal from './SettingReveal.svelte';
  import ConversionActions from './ConversionActions.svelte';
  import { getCatalogRefreshOptions } from './settingsOptions';
  import { optionText } from './settingsSearch';
  import Dropdown from '../Common/Dropdown.svelte';
  import Slider from '../Common/Slider.svelte';
  import WrappingText from '../Text/WrappingText.svelte';
  import SettingsPathText from '../Text/SettingsPathText.svelte';

  const prefs = $derived(settingsStore.settings.midiTranscription);
  const hardware = $derived(converterStore.hardware);
  const device = $derived(hardware?.devices.find(d => d.id === prefs.processingDevice));
  const missing = $derived(!!hardware && prefs.processingDevice !== 'auto' && !device);
  const label = (name: string, backend: string) => backend === 'CPU' ? 'CPU' : `${name} (${backend})`;
  const max = $derived(hardware?.availableThreads ?? 1);
  const manual = $derived(prefs.cpuThreads != null);
  const effective = $derived(Math.max(1, Math.min(max, prefs.cpuThreads ?? hardware?.autoThreads ?? 1)));
  let sliderValue = $state(1);
  $effect(() => { sliderValue = effective; });
  const update = settingsStore.setTranscription.bind(settingsStore);
  const deviceOptions = $derived([
    { value: 'auto', label: t('converter.auto'), description: hardware?.devices[0]?.name },
    ...(missing ? [{ value: prefs.processingDevice, label: t('converter.missingDevice'), disabled: true }] : []),
    ...(hardware?.devices ?? []).map(d => ({ value: d.id, label: label(d.name, d.backend) })),
  ]);
  const threadsOptions = $derived([
    { value: 'auto', label: t('converter.autoCount', { count: hardware?.autoThreads ?? '…' }) },
    { value: 'manual', label: t('converter.manual') },
  ]);
  const retentionOptions = $derived([
    { value: 'adaptive', label: t('converter.adaptive'), description: t('converter.adaptiveHint') },
    { value: 'immediate', label: t('converter.unloadNow') },
    { value: 'custom', label: t('converter.customDuration') },
  ]);
  const focusOptions = $derived([
    { value: 'throttle', label: t('converter.throttle') },
    { value: 'pauseAndUnload', label: t('converter.pauseAndUnload') },
  ]);
  const speedOptions = $derived([
    { value: 'auto', label: t('converter.autoCount', { count: '25%' }) },
    { value: 'manual', label: t('converter.manual') },
  ]);
  const refreshOptions = $derived(getCatalogRefreshOptions(t));
  const delay = $derived(prefs.resumeDelaySeconds);
  const keep = $derived(prefs.modelRetentionSeconds);
  const speed = $derived(prefs.backgroundSpeed ?? 25);
  let speedValue = $state(25);
  $effect(() => {
    // Keep the manual value on the outgoing slider when Auto takes over.
    if (prefs.backgroundSpeed !== null) speedValue = prefs.backgroundSpeed;
  });

  onMount(() => { void converterStore.detect(); });
</script>

<div class="processing">
  <div class="control" data-search-options={optionText(deviceOptions)}>
    <WrappingText text={t('converter.device')} />
    <Dropdown
      width="100%" portalMenu ariaLabel={t('converter.device')}
      value={prefs.processingDevice}
      options={deviceOptions}
      onchange={(processingDevice) => update('processingDevice', processingDevice)}
    />
    <small class="device">
      <WrappingText text={missing ? t('converter.fallback')
        : t('converter.effectiveDevice', { name: device?.name ?? hardware?.devices[0]?.name ?? '…' })} />
    </small>
  </div>
  <div class="control" data-search-options={optionText(threadsOptions)}>
    <WrappingText text={t('converter.threads')} />
    <div>
      <Dropdown
        width="100%" portalMenu ariaLabel={t('converter.threads')} disabled={!hardware}
        value={manual ? 'manual' : 'auto'}
        options={threadsOptions}
        onchange={(v) => update('cpuThreads', v === 'manual' ? effective : null)}
      />
      <SettingReveal open={manual && !!hardware}>
        {#if max > 1}
          <Slider min={1} {max} step={1} value={sliderValue} ariaLabel={t('converter.threads')}
            oninput={value => sliderValue = Math.round(value)}
            onchange={value => update('cpuThreads', Math.max(1, Math.min(max, Math.round(value))))} />
        {/if}
        <small><WrappingText text={t('converter.effectiveThreads', { count: sliderValue, max })} /></small>
      </SettingReveal>
    </div>
  </div>
</div>
{#if hardware?.warning}<small class="warning"><WrappingText text={hardware.warning} /></small>{/if}

<div class="control">
  <ToggleSwitch label={t('converter.preloadModels')}
    checked={prefs.preloadModels} onchange={v => update('preloadModels', v)} />
  <small><WrappingText text={t('converter.preloadModelsHint')} /></small>
</div>

<div class="control" data-search-options={optionText(retentionOptions)}>
  <WrappingText text={t('converter.keepLoaded')} />
  <div>
    <Dropdown width="100%" portalMenu ariaLabel={t('converter.keepLoaded')}
      value={prefs.modelRetention} options={retentionOptions}
      onchange={v => update('modelRetention', v === 'immediate' || v === 'custom' ? v : 'adaptive')} />
    <SettingReveal open={prefs.modelRetention === 'custom'}>
      <TimeFields duration hour={Math.floor(keep / 3600)} minute={Math.floor(keep / 60) % 60}
        second={keep % 60} onchange={v => update('modelRetentionSeconds', v)} />
    </SettingReveal>
  </div>
  <small><WrappingText text={t('converter.keepLoadedHint')} /></small>
</div>

<div class="control" data-search-options={optionText(refreshOptions)}>
  <WrappingText text={t('converter.catalogRefreshInterval')} />
  <Dropdown width="100%" portalMenu ariaLabel={t('converter.catalogRefreshInterval')}
    value={prefs.catalogRefreshInterval} options={refreshOptions}
    onchange={v => update('catalogRefreshInterval', v)} />
  <small>
    <WrappingText>
      <SettingsPathText text={t(prefs.catalogRefreshInterval === 'manual' ? 'converter.catalogManualHint' : 'converter.catalogRefreshHint')} />
    </WrappingText>
  </small>
</div>

{#if settingsStore.isWayland}
  <ToggleSwitch label={t('converter.background')}
    checked={prefs.paceWhenBackgrounded} onchange={v => update('paceWhenBackgrounded', v)} />
  <small><WrappingText text={t('converter.wayland')} /></small>
{/if}
{#if !settingsStore.isWayland || prefs.paceWhenBackgrounded}
  <div class="processing">
    <div class="control" data-search-options={optionText(focusOptions) + (prefs.gameFocus === 'throttle' ? '' : ' ' + t('converter.speed'))}>
      <WrappingText text={t(settingsStore.isWayland ? 'converter.whenAway' : 'converter.whenFocused')} />
      <Dropdown width="100%" portalMenu ariaLabel={t(settingsStore.isWayland ? 'converter.whenAway' : 'converter.whenFocused')}
        value={prefs.gameFocus} options={focusOptions}
        onchange={v => update('gameFocus', v === 'throttle' ? 'throttle' : 'pauseAndUnload')} />
      <small>
        <WrappingText text={prefs.gameFocus === 'throttle'
          ? t('converter.pacingHint')
          : t('converter.pauseAndUnloadHint', { percent: speed })} />
      </small>
    </div>
    {#if prefs.gameFocus === 'throttle'}
      <div class="control" data-search-options={optionText(speedOptions)}>
        <WrappingText text={t('converter.speed')} />
        <div class={{ 'auto-speed': prefs.backgroundSpeed === null }}>
          <Dropdown width="100%" portalMenu ariaLabel={t('converter.speed')}
            value={prefs.backgroundSpeed === null ? 'auto' : 'manual'}
            options={speedOptions}
            onchange={v => update('backgroundSpeed', v === 'auto' ? null : speed)} />
          <SettingReveal open={prefs.backgroundSpeed !== null}>
            <Slider min={1} max={100} step={1} value={speedValue} ariaLabel={t('converter.speed')}
              oninput={v => speedValue = Math.round(v)} onchange={v => update('backgroundSpeed', Math.round(v))} />
            <small><WrappingText text={t('converter.speedTarget', { percent: speedValue })} /></small>
          </SettingReveal>
        </div>
      </div>
    {/if}
  </div>
{/if}
<div class="control protection">
  <ToggleSwitch label={t('converter.protection')} checked={prefs.playbackProtection}
    onchange={v => update('playbackProtection', v)} />
  <small><WrappingText text={t('converter.protectionHint')} /></small>
</div>
<ConversionActions />
<div class="control">
  <WrappingText text={t('converter.delay')} />
  <TimeFields duration hour={Math.floor(delay / 3600)} minute={Math.floor(delay / 60) % 60}
    second={delay % 60} disabled={!prefs.playbackProtection}
    onchange={v => update('resumeDelaySeconds', v)} />
  <small><WrappingText text={t('converter.delayHint')} /></small>
</div>

<style>
  /* Let the menu start fading before the slider slides up behind it. */
  .auto-speed {
    --transition-slow: var(--anim-slow) ease-in-out calc(var(--anim-normal) * 0.5);
  }
  .protection { padding-top: 18px; border-top: 1px solid var(--border-color); }
  .processing { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr)); gap: 20px; }
  .control { display: flex; flex-direction: column; gap: 8px; min-width: 0; font-size: 14px; font-weight: 500; }
  small { font-size: 12px; font-weight: 400; line-height: 1.45; color: var(--text-secondary); }
  .device, .warning { overflow-wrap: anywhere; }
  .warning { color: var(--warning-color); }
</style>
