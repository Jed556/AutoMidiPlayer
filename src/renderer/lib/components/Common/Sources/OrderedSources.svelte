<script lang="ts" generics="T">
  import { onDestroy, tick, type Snippet } from 'svelte';
  import { portal } from '../../../actions/portal';
  import { animationStore } from '../../../state/animationStore.svelte';
  import { sourceDisplayIndex, sourceDropIndex, sourceDropSlots } from '../../../utils/midiSourceReorder';
  import { isMotionReduced, revealFromLeft, sourceRowReveal } from './sourceTransitions';

  let { items, label, keyOf, handleLabel, onreorder, busy = false, highlighted = null,
    dragging = $bindable(false), children }: {
    items: T[];
    label: string;
    keyOf: (item: T) => string;
    handleLabel: (item: T) => string;
    onreorder: (order: T[]) => Promise<unknown>;
    busy?: boolean;
    highlighted?: string | null;
    dragging?: boolean;
    children: Snippet<[T]>;
  } = $props();

  onDestroy(() => cancelAnimationFrame(scrollFrame));

  let pending: { pointer: number; from: number; x: number; y: number } | null = null;
  let drag = $state<{
    order: T[]; from: number; to: number; slots: number[]; height: number;
    row: HTMLElement; width: number; compactWidth?: number; x: number; y: number; grabX: number; grabY: number;
    scroller: HTMLElement | null; dropping: boolean; motion: number;
  } | null>(null);
  let list: HTMLUListElement;
  let scrollFrame = 0;
  // Keep the layout used to calculate the gap until both the drop and save finish.
  const installed = $derived(drag?.order ?? items);
  const canReorder = $derived(installed.length >= 2);

  function reorder(from: number, to: number) {
    if (to < 0 || to >= installed.length || from === to) return;
    const next = [...installed];
    next.splice(to, 0, ...next.splice(from, 1));
    return onreorder(next);
  }

  async function moveByKey(event: KeyboardEvent & { currentTarget: HTMLButtonElement }, index: number) {
    if (pending || drag || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return;
    event.preventDefault();
    if (busy) return;
    const handle = event.currentTarget;
    await reorder(index, index + (event.key === 'ArrowUp' ? -1 : 1));
    await tick();
    // Saving temporarily disables the handle. Keep the moved row ready for
    // another key press unless the user focused something else during the save.
    if (handle.isConnected && document.activeElement === document.body) handle.focus({ preventScroll: true });
    if (document.activeElement === handle) handle.scrollIntoView({ block: 'nearest' });
  }

  function startDrag(event: PointerEvent & { currentTarget: HTMLButtonElement }, index: number) {
    if (event.button !== 0 || !canReorder || busy || pending || drag) return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    pending = { pointer: event.pointerId, from: index, x: event.clientX, y: event.clientY };
  }

  function moveDrag(event: PointerEvent) {
    if (!pending || pending.pointer !== event.pointerId) return;
    if (!drag) {
      const { from, x, y } = pending;
      if (Math.hypot(event.clientX - x, event.clientY - y) < 5) return;
      if (busy || list.children.length !== installed.length) return;
      const row = list.children[from].querySelector<HTMLElement>('.source-row')!;
      const rect = row.getBoundingClientRect();
      const heights = Array.from(list.children, item => item.getBoundingClientRect().height);
      dragging = true;
      drag = {
        order: installed, from, to: from, slots: sourceDropSlots(heights, from), height: heights[from],
        row, width: rect.width, x: rect.left, y: rect.top, grabX: x - rect.left, grabY: y - rect.top,
        scroller: list.closest<HTMLElement>('.scroll-content'), dropping: false,
        motion: isMotionReduced() ? 0 : animationStore.durationMs,
      };
    }
    drag.x = event.clientX - drag.grabX;
    drag.y = event.clientY - drag.grabY;
    updateGap();
  }

  function updateGap() {
    cancelAnimationFrame(scrollFrame);
    if (!drag || drag.dropping) return;
    const bounds = list.getBoundingClientRect();
    drag.to = sourceDropIndex(drag.slots, drag.to, drag.y - bounds.top - drag.row.offsetTop);
    const { scroller } = drag;
    if (!scroller) return;
    const view = scroller.getBoundingClientRect();
    const y = drag.y + drag.grabY;
    const speed = y < view.top + 40 && bounds.top < view.top ? -Math.min(16, view.top + 40 - y)
      : y > view.bottom - 40 && bounds.bottom > view.bottom ? Math.min(16, y - view.bottom + 40) : 0;
    if (speed) {
      const before = scroller.scrollTop;
      scroller.scrollTop += speed;
      if (scroller.scrollTop !== before) scrollFrame = requestAnimationFrame(updateGap);
    }
  }

  async function finishDrag(cancel = false, event?: PointerEvent) {
    if (event && pending?.pointer !== event.pointerId) return;
    pending = null;
    cancelAnimationFrame(scrollFrame);
    if (!drag || drag.dropping) return;
    const current = drag;
    // A refresh can replace entries while a pointer is captured. Never
    // write a stale list over a newly installed or removed source.
    if (cancel || items.length !== current.order.length ||
        items.some((item, i) => keyOf(item) !== keyOf(current.order[i]))) current.to = current.from;
    current.dropping = true;
    const bounds = list.getBoundingClientRect();
    current.x = bounds.left;
    current.y = bounds.top + current.slots[current.to] + current.row.offsetTop;
    try {
      await Promise.all([
        reorder(current.from, current.to),
        new Promise<void>(resolve => setTimeout(resolve, current.motion)),
      ]);
    } finally {
      drag = null;
      dragging = false;
    }
  }

  // Measure the visible content, including the longest line of wrapped badges.
  // The name and unavailable message stretch across the grid, so measure their text.
  function previewWidth(row: HTMLElement, labels: NodeListOf<Element>) {
    const rect = row.getBoundingClientRect();
    const range = document.createRange();
    let right = rect.left;
    for (const label of labels) {
      range.selectNodeContents(label);
      right = Math.max(right, range.getBoundingClientRect().right);
    }
    for (const item of row.querySelectorAll('.source-link, .source-tags > *')) {
      right = Math.max(right, item.getBoundingClientRect().right);
    }
    return Math.min(rect.width, Math.ceil(right - rect.left + parseFloat(getComputedStyle(row).paddingRight)));
  }

  // Keep the snapshot at its original width so shrinking the frame never reflows the content.
  function sourcePreview(node: HTMLElement) {
    const current = drag;
    if (!current) return;
    const copy = current.row.cloneNode(true) as HTMLElement;
    // Measure natural text even if we cloned the row in the middle of a wrap.
    const labels = copy.querySelectorAll('.identity > strong, .identity > small');
    for (const label of labels) label.replaceChildren(label.textContent ?? '');
    const rank = copy.querySelector<HTMLElement>('.rank')!;
    $effect(() => {
      rank.textContent = String(current.to + 1).padStart(2, '0');
    });
    node.appendChild(copy);
    current.compactWidth = previewWidth(copy, labels);
    document.body.classList.add('source-dragging');
    return () => {
      copy.remove();
      document.body.classList.remove('source-dragging');
    };
  }
</script>

<svelte:window onblur={() => finishDrag(true)} onkeydown={e => { if (e.key === 'Escape') void finishDrag(true); }} />

<ul bind:this={list} aria-label={label} class={{ 'is-dragging': !!drag }}
  style:--source-motion={drag ? `${drag.motion}ms` : undefined}>
{#each installed as entry, index (keyOf(entry))}
  {const position = $derived(drag ? sourceDisplayIndex(index, drag.from, drag.to) : index)}
  <li
    class={['source-item', {
      dragging: drag?.from === index,
      highlighted: highlighted === keyOf(entry)
    }]}
    style:transform={drag && drag.from !== index ? `translateY(${(position - index) * drag.height}px)` : undefined}
    data-source-id={keyOf(entry)}
    transition:sourceRowReveal
  >
    <div class="source-row">
      {#if canReorder}
        <div class="handle-slot" transition:revealFromLeft>
          <button type="button" class="drag-handle" disabled={busy}
            aria-label={handleLabel(entry)}
            onpointerdown={e => startDrag(e, index)} onpointermove={moveDrag}
            onpointerup={e => finishDrag(false, e)}
            onpointercancel={e => finishDrag(true, e)}
            onlostpointercapture={e => finishDrag(true, e)}
            onkeydown={e => void moveByKey(e, index)}>
            <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <circle cx="5" cy="9" r="1.4" /><circle cx="12" cy="9" r="1.4" /><circle cx="19" cy="9" r="1.4" />
              <circle cx="5" cy="15" r="1.4" /><circle cx="12" cy="15" r="1.4" /><circle cx="19" cy="15" r="1.4" />
            </svg>
          </button>
          <span class="rank">{String(position + 1).padStart(2, '0')}</span>
        </div>
      {/if}
      {@render children(entry)}
    </div>
  </li>
{/each}
</ul>
{#if drag}
  <div {@attach portal} {@attach sourcePreview} class={['source-preview', {
    dropping: drag.dropping,
    compact: drag.compactWidth !== undefined && !drag.dropping
  }]}
    inert aria-hidden="true" style:--source-motion={`${drag.motion}ms`}
    style:--row-width={`${drag.width}px`} style:--compact-width={`${drag.compactWidth ?? drag.width}px`}
    style:transform={`translate3d(${drag.x}px, ${drag.y}px, 0)`}></div>
{/if}

<style>
  ul { display: flex; flex-direction: column; gap: 0; padding: 0; margin: 0 -10px; list-style: none; }
  .source-item { list-style: none; position: relative; }
  .is-dragging .source-item {
    pointer-events: none;
    transition: transform var(--source-motion) cubic-bezier(.16, 1, .3, 1);
  }
  .source-item.dragging { visibility: hidden; }
  :global(body.source-dragging), :global(body.source-dragging *) {
    cursor: grabbing !important;
    user-select: none !important;
  }
  .source-preview {
    --preview-motion: var(--source-motion) cubic-bezier(.22, 1, .36, 1);
    position: fixed;
    inset: 0 auto auto 0;
    width: var(--row-width);
    overflow: hidden;
    z-index: 9999;
    pointer-events: none;
    border-radius: var(--radius-md);
    background: var(--surface-color);
    box-shadow: 0 12px 32px rgba(0, 0, 0, .6);
    transition: width var(--preview-motion);
  }
  .source-preview::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px var(--accent-color);
  }
  .source-preview.compact { width: var(--compact-width); }
  .source-preview.dropping { transition-property: width, transform; }
  .source-preview :global(.source-row) { width: var(--row-width); }
  .source-preview :global(strong) { color: var(--accent-color); }
  .source-preview :global(.source-actions),
  .source-preview :global(.copy-link-btn > svg) {
    /* Keep the fade inside the moving edge of the card, including on wide action groups. */
    mask-image: linear-gradient(90deg, #000 calc(50% - 10px), transparent 50%);
    mask-size: calc(200% + 20px) 100%;
    mask-position: 0 0;
    transition: mask-position var(--preview-motion), transform var(--preview-motion), opacity var(--preview-motion);
  }
  .source-preview.compact :global(.source-actions),
  .source-preview.compact :global(.copy-link-btn > svg) {
    mask-position: 100% 0;
    transform: translateX(-6px);
    opacity: 0;
  }
  .source-preview.compact :global(.source-actions) {
    /* Slide through the empty space without crossing the source text. */
    transform: translateX(min(-6px, calc(var(--compact-width) - var(--row-width) + 100%)));
  }
  .handle-slot { flex: none; display: flex; align-items: center; gap: 8px; margin-inline-end: 12px; }
  .drag-handle {
    flex: none; display: grid; place-items: center; color: var(--text-secondary); background: transparent;
    border: 0; padding: 6px 0; touch-action: none; border-radius: 4px;
    transition: color var(--anim-duration) cubic-bezier(.22, 1, .36, 1);
  }
  .drag-handle:enabled { cursor: grab; }
  .drag-handle svg { display: block; pointer-events: none; }
  .rank {
    flex: none; min-width: 24px; line-height: 20px; font-size: 16px; font-weight: 700;
    font-variant-numeric: tabular-nums; color: var(--text-primary); opacity: .3;
  }
  .drag-handle:disabled { cursor: default; opacity: 1; }
  .drag-handle:enabled:hover { color: var(--text-primary); }
  .drag-handle:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 2px; }
  .drag-handle:active { cursor: grabbing; }
  .source-item::before {
    content: '';
    display: block;
    height: 1px;
    margin: 0 10px;
    background: var(--border-subtle);
    transition: opacity var(--transition-normal);
  }
  .source-item.highlighted::before,
  .source-item.highlighted + .source-item::before {
    opacity: 0;
  }
  .source-row {
    display: flex;
    align-items: center;
    padding: 10px;
    border-radius: var(--radius-md, 8px);
    transition: background var(--transition-normal);
  }
  .source-item.highlighted .source-row {
    background: color-mix(in srgb, var(--accent, var(--accent-color)) 14%, transparent);
  }
  @media (prefers-reduced-motion: reduce) {
    .drag-handle, .source-item, .source-item::before, .source-row { transition: none; }
  }
  :global(.no-animations) .drag-handle,
  :global(.no-animations) .source-item,
  :global(.no-animations) .source-item::before,
  :global(.no-animations) .source-row { transition: none; }
</style>
