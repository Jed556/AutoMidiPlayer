<script lang="ts">
  import type { Snippet } from 'svelte';
  import { t } from '../../../i18n';
  import WrappingText from '../../Text/WrappingText.svelte';
  import SourceIcon from './SourceIcon.svelte';
  import SourceTag from './SourceTag.svelte';

  let {
    sourceId, name, icon, embedded, fallback, official, available = true, muted = false,
    details, tags, actions, feedback,
  }: {
    sourceId: string;
    name: string;
    icon?: string;
    embedded?: string;
    fallback: string;
    official: boolean;
    available?: boolean;
    muted?: boolean;
    details?: Snippet;
    tags?: Snippet;
    actions: Snippet;
    feedback?: Snippet;
  } = $props();

  let nameWidth = $state(0);
  let tagWidth = $state(0);
  const raised = $derived(available && nameWidth > 0 && tagWidth >= nameWidth);
</script>

<span class={['source-art', { muted }]}>
  <SourceIcon {sourceId} {icon} {embedded} size={56} radius={10} framed {fallback} />
</span>
<div class="identity">
  <strong class={{ muted }} bind:clientWidth={nameWidth}><WrappingText text={name} /></strong>
  {@render details?.()}
  {#if available}
    <div class="source-tags" bind:clientWidth={tagWidth}>
      <SourceTag icon={official ? 'ShieldTask16' : 'AddSquare24'}
        label={t(official ? 'settings.sourceOfficial' : 'settings.sourceCustom')}
        title={t(official ? 'settings.officialSource' : 'discover.customSource')} />
      {@render tags?.()}
    </div>
  {/if}
  <div class={['source-actions', { raised }]}>{@render actions()}</div>
  {@render feedback?.()}
</div>

<style>
  .source-art { display: flex; flex: none; }
  .muted { opacity: .62; }
  .identity {
    flex: 1;
    min-width: 0;
    margin-inline-start: 12px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 12px;
    overflow-wrap: anywhere;
  }
  strong { display: block; grid-column: 1; font-size: 13px; font-weight: 600; line-height: 20px; }
  .source-tags {
    grid-column: 1 / -1;
    grid-row: 3;
    width: fit-content;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    margin-top: 4px;
    color: var(--text-secondary);
  }
  .source-actions {
    grid-column: 2;
    grid-row: 1 / 4;
    align-self: center;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  /* Give the tags the whole row when they reach the button column. */
  .source-actions.raised { grid-row: 1 / 3; }
</style>
