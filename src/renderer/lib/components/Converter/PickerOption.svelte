<script lang="ts">
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import OverflowText from '../Text/OverflowText.svelte';

  let { label, description, onrename, onremove, removeTitle }: {
    label: string;
    description?: string;
    onrename?: () => void;
    onremove?: () => void;
    removeTitle: string;
  } = $props();
</script>

{#snippet action(icon: 'Edit' | 'Delete', title: string, run: () => void)}
  <span role="button" tabindex="0" class={['action', { danger: icon === 'Delete' }]} {title} aria-label={title}
    onclick={event => { event.stopPropagation(); run(); }}
    onkeydown={event => {
      if (event.key !== 'Enter' && event.key !== ' ') return;
      event.preventDefault();
      event.stopPropagation();
      run();
    }}>
    <FluentIcon name={icon} size={14} />
  </span>
{/snippet}

<span class="details">
  <OverflowText text={label} hoverTarget="button" showTooltip="overflow" />
  {#if description}
    <span class="description"><OverflowText text={description} hoverTarget="button" showTooltip="overflow" /></span>
  {/if}
</span>
{#if onrename || onremove}
  <span class={['actions', { paired: !!onrename }]}>
    {#if onrename}{@render action('Edit', t('converter.renameVersion'), onrename)}{/if}
    {#if onremove}{@render action('Delete', removeTitle, onremove)}{/if}
  </span>
{/if}

<style>
  .details { display: flex; flex-direction: column; min-width: 0; gap: 1px; }
  .description { font-size: 11px; color: var(--text-secondary); opacity: .75; }
  .actions { display: grid; grid-template-columns: 24px; gap: 2px; flex: none; }
  .paired { grid-template-columns: repeat(2, 24px); }
  .action { display: grid; place-items: center; height: 24px; border-radius: 4px; color: var(--text-secondary);
    transition: color var(--transition-fast); }
  .action:hover, .action:focus-visible { color: var(--text-primary); }
  .danger:hover, .danger:focus-visible { color: var(--danger, #ef4444); }
</style>
