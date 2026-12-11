<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { SourceAccount, SourceAuthentication } from '$shared/types/onlineMidi';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { discoveryPreviewStore } from '../../state/discoveryPreviewStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
  import SlidingTabs from '../Common/SlidingTabs.svelte';
  import ContentDialog from './ContentDialog.svelte';

  let { source }: { source: { id: string; name: string; origin: string; auth: SourceAuthentication; needsUpdate?: boolean } } = $props();
  const sourceId = untrack(() => source.id);
  const canUseBrowser = $derived(!!source.auth.authorize && !!source.auth.exchange);
  let method = $state(untrack(() => source.auth.authorize ? 'browser' : 'cookie'));
  let account = $state<SourceAccount>();
  let pending = $state<'status' | 'browser' | 'cookie' | 'forget' | 'cancel' | null>(null);
  let message = $state('');
  let input = $state<HTMLInputElement>();
  let hasCookie = $state(false);
  let revision = 0;
  let closed = false;

  const tabs = $derived([
    ...(canUseBrowser ? [{ id: 'browser', label: t('sourceAccount.browser') }] : []),
    { id: 'cookie', label: t('sourceAccount.cookie') },
  ]);
  const saved = $derived(account?.saved === true);
  const stateLabel = $derived(t('sourceAccount.' + (account?.state ?? 'signedOut')));

  function clearInput() {
    if (input) input.value = '';
    hasCookie = false;
  }

  async function run(kind: 'status' | 'browser' | 'cookie' | 'forget', action: () => Promise<SourceAccount>) {
    if (pending) return;
    const ticket = ++revision;
    pending = kind;
    message = '';
    try {
      const result = await action();
      if (ticket !== revision) return;
      account = result;
      if (!result.saved && result.state !== 'signedOut') message = t('sourceAccount.' + result.state);
    } catch (error) {
      if (ticket === revision) message = error instanceof Error ? error.message : String(error);
    } finally {
      if (ticket === revision) pending = null;
    }
  }

  function refresh() { void run('status', () => api.onlineMidi.account(sourceId)); }

  function saveCookie() {
    if (!input || !hasCookie || pending) return;
    const cookie = input.value.trim();
    clearInput();
    void run('cookie', () => api.onlineMidi.saveCookie(sourceId, cookie));
  }

  function forget() {
    void run('forget', async () => {
      await api.onlineMidi.forgetAccount(sourceId);
      if (discoveryPreviewStore.sourceId === sourceId) discoveryPreviewStore.stop();
      return { state: 'signedOut', saved: false };
    });
  }

  function cancelSignIn() {
    if (pending !== 'browser') return;
    const ticket = ++revision;
    pending = 'cancel';
    void api.onlineMidi.cancelSignIn(sourceId).then(() => {
      if (ticket !== revision) return;
      pending = null;
      refresh();
    }, () => {
      if (ticket !== revision) return;
      pending = null;
      message = t('sourceAccount.unavailable');
    });
  }

  function dismiss() {
    if (closed) return;
    closed = true;
    ++revision;
    clearInput();
    if (pending === 'browser' || pending === 'cookie') {
      void api.onlineMidi.cancelSignIn(sourceId).catch(() => {});
    }
  }

  onMount(() => {
    // DialogHost routes the close button, Escape and backdrop through this callback.
    uiStore.dialogData._resolve = dismiss;
    refresh();
    return dismiss;
  });
</script>

<ContentDialog title={t('sourceAccount.title', { name: source.name })} subtitle={source.origin} icon="PersonCircle12">
  {#snippet toolbar()}
    {#if !saved && !source.needsUpdate && canUseBrowser && (account || pending !== 'status')}
      <SlidingTabs {tabs} value={method} label={t('sourceAccount.methods')} idPrefix="source-method"
        panelId="source-auth-method" disabled={!!pending} onselect={id => { clearInput(); method = id; message = ''; }} />
    {/if}
  {/snippet}
  {#if !account && pending === 'status'}
    <p role="status">{t('sourceAccount.checking')}</p>
  {:else if saved && account}
    <div class="account-row" aria-live="polite">
      <span class="status-dot" data-state={account.state} aria-hidden="true"></span>
      <div class="account-details">
        <strong>{account.username || t('sourceAccount.account')}</strong>
        <span>{pending === 'status' ? t('sourceAccount.checking') : stateLabel}</span>
      </div>
      <Button variant="ghost" size="icon" icon="Refresh" title={t('sourceAccount.refresh')} disabled={!!pending} onclick={refresh} />
      <Button variant="ghost" size="icon" colorMode="danger" icon="Delete" title={t('sourceAccount.forget')} disabled={!!pending} onclick={forget} />
    </div>
  {:else if source.needsUpdate}
    <p>{t('sourceAccount.updateRequired')}</p>
  {:else}
    <div id="source-auth-method" role={canUseBrowser ? 'tabpanel' : undefined}
      aria-labelledby={canUseBrowser ? 'source-method-' + method : undefined} class="method-panel">
      {#if method === 'browser' && canUseBrowser}
        <p>{t('sourceAccount.browserHint', { host: source.origin })}</p>
        {#if pending === 'browser' || pending === 'cancel'}
          <div class="actions"><span role="status">{t('sourceAccount.waiting')}</span>
            <Button variant="secondary" disabled={pending === 'cancel'} onclick={cancelSignIn}>{t('sourceAccount.cancel')}</Button>
          </div>
        {:else}
          <div class="actions"><Button variant="primary" disabled={!!pending}
            onclick={() => void run('browser', () => api.onlineMidi.signIn(sourceId))}>{t('sourceAccount.open')}</Button></div>
        {/if}
      {:else}
        <form onsubmit={e => { e.preventDefault(); saveCookie(); }} autocomplete="off">
          <label for="source-cookie">{t('sourceAccount.cookieHint', { cookie: source.auth.cookieName, host: source.origin })}</label>
          <input id="source-cookie" type="password" autocomplete="off" spellcheck="false" maxlength="2150"
            placeholder={source.auth.cookieName + '=…'} bind:this={input} disabled={!!pending}
            oninput={e => hasCookie = !!e.currentTarget.value.trim()} />
          <div class="actions"><Button variant="primary" disabled={!hasCookie || !!pending} onclick={saveCookie}>
            {t(pending === 'cookie' ? 'sourceAccount.checking' : 'sourceAccount.save')}
          </Button></div>
        </form>
      {/if}
    </div>
  {/if}
  {#if message}<p class="feedback" role="alert">{message}</p>{/if}
</ContentDialog>

<style>
  .method-panel, form { display: grid; gap: 12px; }
  .method-panel { padding-top: 12px; }
  p, label, .actions span, .account-details span { margin: 0; color: var(--text-secondary); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .actions { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 12px; }
  input { box-sizing: border-box; width: 100%; padding: 8px 10px; font: inherit; color: var(--text-primary);
    background: var(--control-fill); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); }
  input:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .account-row { display: flex; align-items: center; gap: 8px; padding: 10px; background: var(--control-fill);
    border-radius: var(--radius-md); animation: account-in var(--anim-duration) cubic-bezier(.16,1,.3,1); }
  .account-details { display: grid; flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .account-details strong { font-size: 13px; }
  .status-dot { width: 8px; height: 8px; flex: none; border-radius: 50%; background: var(--text-secondary); }
  .status-dot[data-state="active"] { background: var(--success-color, #22b96b); }
  .status-dot:is([data-state="unverified"], [data-state="rateLimited"]) { background: var(--warning-color, #e6a23b); }
  .status-dot:is([data-state="expired"], [data-state="banned"], [data-state="restricted"]) { background: var(--danger, #ed6262); }
  .feedback { margin-top: 12px; }
  @keyframes account-in {
    from, to { mask-image: linear-gradient(to bottom, black 40%, transparent 62%); mask-size: 100% 260%; mask-repeat: no-repeat; }
    from { opacity: 0; transform: translateY(-7px); mask-position: 0 100%; }
    to { opacity: 1; transform: none; mask-position: 0 0; }
  }
  @media (prefers-reduced-motion: reduce) { .account-row { animation: none; } }
  :global(.no-animations) .account-row { animation: none; }
</style>
