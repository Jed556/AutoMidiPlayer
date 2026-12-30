<script module lang="ts">
  import { textAnchor, textLayoutAt, textRanges, textSlides, type TextLayout, type TextPoint } from '../../utils/textWrap';

  type Measure = (size: DOMRectReadOnly, visible: boolean) => (() => void) | undefined;
  const measurements = new WeakMap<Element, Measure>();
  const visible = new WeakSet<Element>();
  let sizes: ResizeObserver;
  let viewport: IntersectionObserver;

  // A link and the words on either side share a line. Measure only text
  // nodes so inline element boxes don't count as additional lines.
  function textNodes(source: HTMLElement) {
    const walker = document.createTreeWalker(source, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    while (walker.nextNode()) {
      const node = walker.currentNode as Text;
      if (node.data.trim()) nodes.push(node);
    }
    return nodes;
  }

  // Only observe natural text. Its width can change while the outer span
  // is easing to a new height. Batch all Range reads before painting.
  function observe(source: HTMLElement, measure: Measure) {
    sizes ??= new ResizeObserver(entries => {
      const paint = entries.map(({ target, contentRect }) => measurements.get(target)?.(contentRect, visible.has(target)));
      for (const update of paint) update?.();
    });
    viewport ??= new IntersectionObserver(entries => {
      for (const { target, isIntersecting } of entries) {
        if (!measurements.has(target)) continue;
        if (isIntersecting) {
          // Prime the previous line positions on scroll, even if the
          // first resize after scrolling changes a line break.
          visible.add(target);
          sizes.unobserve(target);
          sizes.observe(target);
        } else visible.delete(target);
      }
    });
    measurements.set(source, measure);
    sizes.observe(source);
    viewport.observe(source);
    return () => {
      viewport.unobserve(source);
      visible.delete(source);
      sizes.unobserve(source);
      measurements.delete(source);
    };
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';

  let { text, children }: { text?: string; children?: Snippet } = $props();
  // A refreshed row can supply the same string through a new object.
  // Keep its observer and measured lines until the text actually changes.
  const plainText = $derived(text ?? '');
  let host: HTMLSpanElement;
  let source: HTMLSpanElement;
  let layer: HTMLSpanElement;

  $effect(() => {
    const duration = animationStore.durationMs * 1.25;
    if (!duration || prefersReducedMotion.current || (!plainText && !children)) return;

    const range = document.createRange();
    let nodes: Text[] | undefined;
    let ranges: ReturnType<typeof textRanges>[] | undefined;
    let anchor = 0;
    let layout: TextLayout | undefined;
    let widths: number[] = [];
    let height = 0;
    let motion: { before: TextLayout; after: TextLayout; animation: Animation } | undefined;
    const timing = { duration, easing: 'cubic-bezier(0.215, 0.61, 0.355, 1)', fill: 'both' as const };

    function clear() {
      if (!motion) return;
      motion.animation.onfinish = null;
      motion.animation.cancel();
      motion = undefined;
      layer.replaceChildren();
      source.style.opacity = '';
    }

    function play(before: TextLayout, after: TextLayout, lineHeight: number, content: { text: string; color: string }[]) {
      clear();
      source.style.opacity = '0';
      for (const [row, { left, right, runs }] of textSlides(before, after)) {
        const line = document.createElement('span');
        line.style.top = row * lineHeight + 'px';
        line.style.height = lineHeight + 'px';
        line.classList.toggle('fade-left', left);
        line.classList.toggle('fade-right', right);
        layer.append(line);
        for (const { start, end, x, to, shift, part: index } of runs) {
          const part = content[index];
          const run = document.createElement('span');
          run.dataset.run = part.text.slice(start, end);
          run.style.color = part.color;
          run.style.left = `calc(${(anchor + shift) * 100}% + ${to}px)`;
          line.append(run);
          if (shift || Math.abs(x - to) > 0.1) {
            const translate = `calc(${-shift * 100}% + ${x - to}px)`;
            run.animate([{ translate }, { translate: '0px' }], timing);
          }
        }
      }
      const animation = layer.animate([
        { '--gradient-sweep-mask': '#000' },
        { '--gradient-sweep-mask': 'transparent', offset: 0.25 },
        { '--gradient-sweep-mask': 'transparent', offset: 0.7 },
        { '--gradient-sweep-mask': '#000' },
      ], timing);
      motion = { before, after, animation };
      animation.onfinish = clear;
    }

    const disconnect = observe(source, (size, inView) => {
      if (!size.width || !size.height) {
        layout = undefined;
        return clear;
      }

      const resized = height !== size.height;
      height = size.height;
      const setHeight = () => { host.style.height = height + 'px'; };
      if (!inView) {
        layout = undefined;
        if (resized || motion) return () => { clear(); setHeight(); };
        return;
      }

      // Scrolling back to an unchanged paragraph needs no layout reads.
      if (!resized && layout?.width === size.width) return;
      const parts = nodes ??= textNodes(source);
      const fragments = parts.flatMap(node => {
        range.selectNodeContents(node);
        return Array.from(range.getClientRects());
      });
      if (!fragments.length) return clear;
      // Identical fragment widths mean only the alignment point moves.
      if (layout && !resized && fragments.length === widths.length && fragments.every((rect, i) => rect.width === widths[i])) {
        layout = { ...layout, width: size.width };
        return;
      }
      widths = fragments.map(rect => rect.width);
      const previous = layout;
      const style = getComputedStyle(source);
      anchor = textAnchor(style.textAlign, style.direction);
      const lineCount = Math.round(height / parseFloat(style.lineHeight)) || new Set(fragments.map(rect => rect.top)).size;
      const lineHeight = height / lineCount;
      const box = source.getBoundingClientRect();
      const points: TextPoint[] = [];
      ranges ??= parts.map(node => {
        const css = node.parentElement === source ? style : getComputedStyle(node.parentElement!);
        return textRanges(node.data, css.overflowWrap !== 'normal' || css.wordBreak !== 'normal' || css.hyphens === 'auto');
      });
      for (const [part, node] of parts.entries()) {
        for (const { start, end } of ranges[part]) {
          range.setStart(node, start);
          range.setEnd(node, end);
          const rect = range.getBoundingClientRect();
          const row = Math.round((rect.top - fragments[0].top) * lineCount / box.height);
          const x = (rect.left - box.left) * size.width / box.width - anchor * size.width;
          points.push({ start, end, row, x, part });
        }
      }
      const next = { width: size.width, points };
      layout = next;
      if (previous?.points.length !== points.length || !points.some((point, i) => previous.points[i].row !== point.row)) {
        return resized ? setHeight : undefined;
      }
      // Retarget from the same width as the percentage translations.
      const before = motion
        ? textLayoutAt(
            motion.before, { ...motion.after, width: size.width },
            motion.animation.effect!.getComputedTiming().progress ?? 1,
          )
        : previous;
      const content = parts.map(node => ({
        text: node.data,
        color: node.parentElement === source ? '' : getComputedStyle(node.parentElement!).color,
      }));
      return () => {
        if (resized) setHeight();
        play(before, next, lineHeight, content);
      };
    });

    // Snippets can change language without changing the paragraph's size.
    const changes = children && new MutationObserver(() => {
      clear();
      nodes = undefined;
      ranges = undefined;
      layout = undefined;
      sizes.unobserve(source);
      sizes.observe(source);
    });
    changes?.observe(source, { childList: true, characterData: true, subtree: true });

    return () => {
      changes?.disconnect();
      disconnect();
      clear();
      host.style.height = '';
    };
  });
</script>

<span class="wrapping-text" bind:this={host}>
  <span class="copy" bind:this={source}>{#if children}{@render children()}{:else}{plainText}{/if}</span>
  <span class="lines" bind:this={layer} aria-hidden="true" inert></span>
</span>

<style>
  .wrapping-text, .copy { display: block; min-width: 0; }
  .wrapping-text {
    position: relative;
    overflow: clip;
    transition: height var(--anim-slow) cubic-bezier(0.215, 0.61, 0.355, 1);
  }
  .lines {
    position: absolute;
    inset: 0;
    pointer-events: none;
    text-align: left;
  }
  .lines:empty { display: none; }
  .lines > :global(span) { position: absolute; inset-inline: 0; }
  .lines > :global(.fade-left) { --line-left: var(--gradient-sweep-mask); }
  .lines > :global(.fade-right) { --line-right: var(--gradient-sweep-mask); }
  .lines > :global(.fade-left), .lines > :global(.fade-right) {
    mask-image: linear-gradient(to right, var(--line-left, black), black min(14px, 25%),
      black max(calc(100% - 14px), 75%), var(--line-right, black));
  }
  .lines :global([data-run]) { position: absolute; width: 100%; white-space: nowrap; }
  .lines :global([data-run])::before { content: attr(data-run); }
  @media (prefers-reduced-motion: reduce) { .wrapping-text { transition: none; } }
</style>
