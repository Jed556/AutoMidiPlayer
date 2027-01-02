<script lang="ts">
  import { onDestroy } from 'svelte';
  import { tooltip } from '../../../actions/tooltip';
  import { api } from '../../../backend';
  import { t } from '../../../i18n';
  import { notificationCenter } from '../../../ui/notificationCenter.svelte';
  import Button from '../Button.svelte';
  import OverflowText from '../../Text/OverflowText.svelte';

  let { url, section }: { url: string; section: string } = $props();
  let copied = $state(false);
  let reset: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(reset));

  async function useUrl(copy: boolean) {
    try {
      if (copy) {
        await navigator.clipboard.writeText(url);
        copied = true;
        clearTimeout(reset);
        reset = setTimeout(() => copied = false, 1800);
      } else {
        await api.settings.openUrl(url);
      }
    } catch (error) {
      notificationCenter.error(section, error instanceof Error ? error.message : String(error));
    }
  }
</script>

<div class="source-link-row" dir="ltr">
  <button type="button" class="source-link" onclick={() => void useUrl(false)}
    {@attach tooltip(() => t('settings.openSourceUrl'))}>
    <span class="link-text">
      <OverflowText text={url} hoverBehavior="bounce" hoverTarget=".source-link" showTooltip={false} />
    </span>
  </button>
  <Button variant="ghost" size="icon" class="copy-link-btn" colorMode={copied ? 'accent' : 'default'}
    icon={copied ? 'Checkmark' : 'Copy'} iconSize={13}
    title={t(copied ? 'settings.copiedSourceUrl' : 'settings.copySourceUrl')}
    onclick={() => void useUrl(true)} />
</div>

<style>
  .source-link-row {
    display: flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    min-height: 20px;
  }
  .source-link {
    background: transparent;
    border: none;
    padding: 0;
    margin: 0;
    font: inherit;
    font-size: 12px;
    line-height: 18px;
    color: var(--text-secondary);
    text-align: left;
    min-width: 0;
    white-space: nowrap;
    cursor: pointer;
    border-radius: 4px;
    transition: color var(--transition-fast);
  }
  .link-text { display: block; }
  .source-link:hover,
  .source-link:focus-visible {
    color: var(--text-primary);
  }
  .source-link:focus-visible {
    outline: none;
    box-shadow: 0 0 0 2px var(--accent-glow, rgba(29, 185, 84, 0.35));
  }
  .source-link-row :global(.copy-link-btn) {
    width: 20px;
    min-width: 20px;
    height: 20px;
    flex: none;
  }
  @media (prefers-reduced-motion: reduce) { .source-link { transition: none; } }
  :global(.no-animations) .source-link { transition: none; }
</style>
