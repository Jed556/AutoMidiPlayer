<script lang="ts">
  import type { Snippet } from 'svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import Button from '../Common/Button.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';

  interface Props {
    title?: string;
    subtitle?: string;
    icon?: string | Snippet;
    iconColor?: string;
    showCloseButton?: boolean;
    showBackButton?: boolean;
    onClose?: () => void;
    onBack?: () => void;
    hideFooter?: boolean;
    size?: 'normal' | 'large';
    class?: string;
    bodyClass?: string;
    overlayScrollbar?: boolean;
    scrollContainer?: HTMLDivElement;
    header?: Snippet;
    topRight?: Snippet;
    toolbar?: Snippet;
    children?: Snippet;
    footerStart?: Snippet;
    footer?: Snippet;
  }

  let {
    title = '',
    subtitle = '',
    icon,
    iconColor,
    showCloseButton,
    showBackButton = false,
    onClose = () => uiStore.closeDialog(),
    onBack,
    hideFooter = false,
    size = 'normal',
    class: className = '',
    bodyClass = '',
    overlayScrollbar = false,
    scrollContainer = $bindable(),
    header,
    topRight,
    toolbar,
    children,
    footerStart,
    footer
  }: Props = $props();

  // Standard footers include their own way out. A preference alone is not a dismissal.
  const closeVisible = $derived(showCloseButton ?? (hideFooter || !footer));
</script>

<div class={['content-dialog', className, { 'large-dialog': size === 'large' }]}>
  <div class="dialog-header">
    <div class="title-wrap">
      {#if showBackButton && onBack}
        <Button variant="ghost" size="icon" icon="ChevronLeft" iconSize={16} onclick={onBack} ariaLabel={t('dialogs.back')} />
      {/if}
      {#if icon}
        <div class="icon-wrap" style={iconColor ? `color: ${iconColor}` : undefined}>
          {#if typeof icon === 'string'}
            <FluentIcon name={icon} size={size === 'large' ? 20 : 16} />
          {:else}
            {@render icon()}
          {/if}
        </div>
      {/if}
      <div class="title-col">
        {#if header}
          {@render header()}
        {:else}
          {#if title}
            <span class="hdr-title">{title}</span>
          {/if}
          {#if subtitle}
            <span class="hdr-subtitle">{subtitle}</span>
          {/if}
        {/if}
      </div>
    </div>

    {#if topRight || closeVisible}
      <div class="top-right-wrap">
        {@render topRight?.()}
        {#if closeVisible}
          <Button variant="ghost" size="icon" icon="WindowClose" iconSize={size === 'large' ? 16 : 14}
            onclick={onClose} ariaLabel={t('dialogs.close')} />
        {/if}
      </div>
    {/if}
  </div>

  {#if toolbar}
    <div class="dialog-toolbar">{@render toolbar()}</div>
  {/if}

  <CustomScrollViewer
    bind:scrollContainer
    {overlayScrollbar}
    class="dialog-body-viewer"
    contentClass="dialog-body {bodyClass}"
    padding={size === 'large' ? '0 24px 20px' : '0 18px 18px'}
    fadeHeight={28}
  >
    {#if children}
      {@render children()}
    {/if}
  </CustomScrollViewer>

  {#if (footerStart || footer) && !hideFooter}
    <div class="dialog-footer">
      {#if footerStart}
        <div class="footer-start">{@render footerStart()}</div>
      {/if}
      {@render footer?.()}
    </div>
  {/if}
</div>

<style>
  .content-dialog {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: inherit;
    min-height: 0;
    flex: 1;
    overflow: hidden;
  }

  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    flex-shrink: 0;
    gap: 12px;
  }

  .dialog-toolbar {
    padding: 0 18px;
    flex-shrink: 0;
  }

  .large-dialog .dialog-toolbar {
    padding: 0 24px;
  }

  .large-dialog .dialog-header {
    padding: 16px 24px;
  }

  .title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .large-dialog .title-wrap {
    gap: 12px;
  }

  .icon-wrap {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--accent);
  }

  .title-col {
    min-width: 0;
    /* Center from the first line's cap height to the last line's baseline. */
    text-box: trim-both cap alphabetic;
  }

  .hdr-title, .hdr-subtitle {
    display: block;
  }

  .hdr-title + .hdr-subtitle {
    margin-top: 2px;
  }

  .hdr-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .large-dialog .hdr-title {
    font-size: 18px;
  }

  .hdr-subtitle {
    font-size: 12px;
    color: var(--text-tertiary);
    line-height: 1.2;
  }

  .large-dialog .hdr-subtitle {
    font-size: 13px;
  }

  .top-right-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  /* Dialog controls share Edit's borderless theme. Footer layout must not
     override the shared Button's text metrics or size. */
  .content-dialog :global(.fluent-btn) {
    border: none;
  }

  .content-dialog :global(.fluent-btn:is(.variant-accent, .variant-primary, .variant-danger)),
  .content-dialog :global(.split-toggle) {
    color: var(--bg-dialog, var(--card-bg));
  }

  :global(.dialog-body-viewer) {
    flex: 1;
    min-height: 0;
  }

  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 8px;
    padding: 12px 18px;
    flex-shrink: 0;
  }

  .large-dialog .dialog-footer {
    padding: 14px 24px;
    gap: 10px;
  }

  .dialog-footer:has(.footer-start) {
    padding-top: 0;
  }

  .footer-start {
    display: flex;
    align-items: center;
    flex: 1 1 min-content;
    min-width: 0;
  }

  .dialog-footer:empty {
    display: none !important;
  }

  .dialog-footer :global(.fluent-btn) {
    min-width: 80px;
  }
</style>
