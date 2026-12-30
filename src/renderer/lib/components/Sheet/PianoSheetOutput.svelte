<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { on } from 'svelte/events';
  import { fromAction } from 'svelte/attachments';
  import { FrameTween } from '../../utils/frameTween';
  import { themeStore } from '../../state/themeStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { persistScroll } from '../../actions/persistScroll';
  import type { SheetPart } from '../../utils/pianoSheet';
  import { layoutSheetRows, sheetVisibleRange, sheetAttackMs, type SheetFragment, type SheetRow } from '../../utils/sheetViewport';
  import { sheetGlowValue, startSheetGlow, releaseSheetGlow, sheetGlowAnimating, type SheetGlowPulse } from '../../utils/sheetGlow';

  let { parts, activeParts, strikeParts, playing, resetKey, speed, label, fontSize, zooming, onZoom, followedPart, motionDuration, onManualScroll }: {
    parts: SheetPart[]; activeParts: Set<number>; strikeParts: Set<number>; playing: boolean;
    resetKey: object; speed: number; label: string;
    followedPart: number | null; motionDuration: number; onManualScroll: () => void;
    zooming: boolean; fontSize: number; onZoom: (direction: number) => void;
  } = $props();
  const text = $derived(parts.map(part => part.text).join(''));
  let host: HTMLDivElement;
  let input: HTMLTextAreaElement;
  let baseCanvas: HTMLCanvasElement;
  let glowCanvas: HTMLCanvasElement;
  let invalidate = (_colorsChanged = false) => {};
  let requestLayout = () => {};

  // The first part is metadata. Fit the musical lines using the same font and tab stops as the textarea.
  export function fitWidthPercent(): number | undefined {
    const context = document.createElement('canvas').getContext('2d');
    if (!context || !input?.clientWidth) return;
    const style = getComputedStyle(input);
    context.font = `13px ${style.fontFamily}`;
    const available = input.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const tabWidth = 8 * context.measureText('M').width;
    const body = text.slice(parts[0]?.text.length ?? 0);
    let widest = 0;
    for (const line of (body || text).split('\n')) {
      let width = 0;
      for (const [i, run] of line.split('\t').entries()) {
        if (i > 0) width = (Math.floor(width / tabWidth) + 1) * tabWidth;
        width += context.measureText(run).width;
      }
      widest = Math.max(widest, width);
    }
    if (widest > 0 && available > 0) return Math.max(1, Math.floor(100 * (available - 1) / widest));
  }

  $effect(() => { fontSize; followedPart; motionDuration; untrack(() => requestLayout()); });
  $effect(() => { parts; speed; untrack(() => invalidate()); });
  $effect(() => { activeParts; strikeParts; playing; resetKey; untrack(() => invalidate()); });
  $effect(() => { themeStore.accentColor; themeStore.themeProgress; untrack(() => invalidate(true)); });

  onMount(() => on(input, 'wheel', event => {
    if (!event.deltaY) return;
    if (!(event.ctrlKey || event.metaKey)) {
      onManualScroll();
      return;
    }
    event.preventDefault();
    onZoom(event.deltaY < 0 ? 1 : -1);
  }, { passive: false }));

  onMount(() => {
    const baseContext = baseCanvas.getContext('2d');
    const glowContext = glowCanvas.getContext('2d');
    const colorContext = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    if (!baseContext || !glowContext || !colorContext) {
      input.style.color = 'var(--text-primary)';
      input.style.webkitTextFillColor = 'currentColor';
      return;
    }
    const base: CanvasRenderingContext2D = baseContext;
    const glow: CanvasRenderingContext2D = glowContext;
    colorContext.canvas.width = colorContext.canvas.height = 1;
    const padding = 14;
    let measuredFontSize = 0;
    let lineHeight = 0, cellWidth = 0, baseline = 0;
    const widths = new Map<string, number>();
    const widthOf = (character: string) => {
      let width = widths.get(character);
      if (width === undefined) {
        width = base.measureText(character).width / cellWidth;
        widths.set(character, width);
      }
      return width;
    };
    let rows: SheetRow[] = [];
    let partRows = new Int32Array(0);
    const followScroll = new FrameTween();
    let previousFollowTarget: number | null = null;
    let visible = new Map<number, Array<{ fragment: SheetFragment; row: number }>>();
    let previousParts: SheetPart[] | undefined;
    let previousActive = new Set<number>();
    let previousStrikes: Set<number> | undefined;
    let previousResetKey: object | undefined;
    const wrapRange = { min: Infinity, max: 0 };
    let readingAnchor: { part: number; columnOffset: number; fraction: number } | null = null;
    let columns = 0;
    let width = 0, height = 0, ratio = 0, scrollTop = -1, scrollLeft = -1;
    let frame = 0;
    let disposed = false;
    let baseDirty = true;
    let baseColor = '#ffffff', background = '#1f1f1f', accent = '#1db954';
    let primaryRgba = [255, 255, 255, 255], accentRgba = [29, 185, 84, 255];
    const pulses = new Map<number, SheetGlowPulse>();
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    const rgba = (color: string) => {
      colorContext.clearRect(0, 0, 1, 1);
      colorContext.fillStyle = color;
      colorContext.fillRect(0, 0, 1, 1);
      return [...colorContext.getImageData(0, 0, 1, 1).data];
    };
    const requestPaint = () => {
      if (!disposed && !frame && !document.hidden) frame = requestAnimationFrame(paint);
    };
    const sync = (colorsChanged = false) => {
      const now = performance.now();
      let changed = colorsChanged;
      if (previousParts !== parts) {
        previousParts = parts;
        columns = 0;
        readingAnchor = null;
        partRows = new Int32Array(parts.length);
        previousFollowTarget = null;
        followScroll.cancel();
        pulses.clear();
        previousActive = new Set();
        baseDirty = true;
      }
      if (previousResetKey !== resetKey || !playing) {
        changed ||= pulses.size > 0;
        pulses.clear();
        previousActive = new Set();
        previousResetKey = resetKey;
      }
      for (const index of previousActive) {
        if (!activeParts.has(index)) {
          changed = true;
          const pulse = pulses.get(index);
          if (pulse) releaseSheetGlow(pulse, now);
        }
      }
      for (const index of playing ? activeParts : []) {
        if (!previousActive.has(index)) {
          const part = parts[index];
          if (!part?.presses) continue;
          changed = true;
          const pulse = pulses.get(index);
          pulses.set(index, startSheetGlow(now, sheetAttackMs(part, speed), pulse ? sheetGlowValue(pulse, now, motion.matches) : 0));
        }
      }
      if (playing && previousStrikes !== strikeParts) {
        for (const index of strikeParts) {
          if (pulses.has(index)) continue;
          const part = parts[index];
          if (!part?.presses) continue;
          const pulse = startSheetGlow(now, sheetAttackMs(part, speed));
          if (!activeParts.has(index)) releaseSheetGlow(pulse, now);
          pulses.set(index, pulse);
          changed = true;
        }
      }
      previousStrikes = strikeParts;
      previousActive = playing ? activeParts : new Set();
      if (colorsChanged) {
        const styles = getComputedStyle(host);
        baseColor = styles.color;
        background = styles.backgroundColor;
        accent = styles.getPropertyValue('--accent-color').trim();
        primaryRgba = rgba(baseColor);
        accentRgba = rgba(accent);
        baseDirty = true;
      }
      if (changed || baseDirty) requestPaint();
    };
    function paint(now: number) {
      frame = 0;
      if (disposed || document.hidden) return;
      const nextWidth = input.clientWidth, nextHeight = input.clientHeight;
      if (nextWidth <= 0 || nextHeight <= 0) return;
      const nextRatio = window.devicePixelRatio || 1;
      const resized = nextWidth !== width || nextHeight !== height || nextRatio !== ratio;
      if (resized) {
        width = nextWidth; height = nextHeight; ratio = nextRatio;
        for (const canvas of [baseCanvas, glowCanvas]) {
          canvas.width = Math.max(1, Math.round(width * ratio));
          canvas.height = Math.max(1, Math.round(height * ratio));
          canvas.style.width = `${width}px`; canvas.style.height = `${height}px`;
        }
        for (const context of [base, glow]) {
          context.setTransform(ratio, 0, 0, ratio, 0, 0);
          context.textBaseline = 'alphabetic';
        }
        baseDirty = true;
      }
      const fontChanged = measuredFontSize !== fontSize;
      if (fontChanged && !readingAnchor && followedPart === null && columns && scrollTop > padding) {
        const position = (scrollTop - padding) / lineHeight;
        const row = Math.floor(position);
        const part = rows[row]?.fragments[0]?.partIndex;
        if (part !== undefined) {
          readingAnchor = { part, columnOffset: (row - partRows[part]) * columns, fraction: position - row };
        }
      }
      if (resized || fontChanged) {
        const style = getComputedStyle(input);
        base.font = glow.font = `${style.fontSize} ${style.fontFamily}`;
        if (fontChanged) {
          measuredFontSize = fontSize;
          lineHeight = parseFloat(style.lineHeight);
          cellWidth = base.measureText('M').width;
          const metrics = base.measureText('Mg');
          const ascent = metrics.fontBoundingBoxAscent ?? fontSize * 0.9;
          const descent = metrics.fontBoundingBoxDescent ?? fontSize * 0.2;
          baseline = (lineHeight - ascent - descent) / 2 + ascent;
          // Monospace widths usually retain their proportions throughout the tween.
          for (const [character, oldWidth] of widths) {
            if (base.measureText(character).width / cellWidth !== oldWidth) {
              widths.clear();
              columns = 0;
              break;
            }
          }
          baseDirty = true;
        }
      }
      const nextColumns = Math.max(1, (width - padding * 2) / cellWidth);
      const breaksChanged = nextColumns < wrapRange.min - 1e-6 || nextColumns >= wrapRange.max - 1e-6;
      if (!columns || (nextColumns !== columns && breaksChanged)) {
        rows = layoutSheetRows(parts, nextColumns, widthOf, partRows, wrapRange);
        baseDirty = true;
      }
      columns = nextColumns;
      if (fontChanged && followedPart === null && readingAnchor) {
        const row = partRows[readingAnchor.part] + Math.floor(readingAnchor.columnOffset / columns);
        input.scrollTop = padding + (row + readingAnchor.fraction) * lineHeight;
      }
      if (!zooming || followedPart !== null) readingAnchor = null;
      if (followedPart === null) {
        previousFollowTarget = null;
        followScroll.cancel();
      } else {
        const row = partRows[followedPart] ?? 0;
        const target = Math.max(0, Math.min(input.scrollHeight - height,
          padding + (row + 0.5) * lineHeight - height / 2));
        if (!motionDuration) {
          followScroll.cancel();
          input.scrollTop = target;
        } else {
          const step = followScroll.advance(now);
          if (step) input.scrollTop = step.value;
          if (previousFollowTarget !== target) {
            followScroll.start(input.scrollTop, target, now, motionDuration);
          }
        }
        previousFollowTarget = target;
      }
      if (scrollTop !== input.scrollTop || scrollLeft !== input.scrollLeft) {
        scrollTop = input.scrollTop; scrollLeft = input.scrollLeft; baseDirty = true;
      }
      if (baseDirty) {
        base.clearRect(0, 0, width, height);
        visible = new Map();
        const range = sheetVisibleRange(rows.length, Math.max(0, scrollTop - padding), height, lineHeight);
        for (let rowIndex = range.start; rowIndex < range.end; rowIndex++) {
          let run = '', runColumn = 0, runDim = false;
          const flush = () => {
            if (!run) return;
            base.globalAlpha = runDim ? 0.35 : 1;
            base.fillStyle = baseColor;
            base.fillText(run, padding + runColumn * cellWidth - scrollLeft, padding + rowIndex * lineHeight + baseline - scrollTop);
            run = '';
          };
          for (const fragment of rows[rowIndex].fragments) {
            const part = parts[fragment.partIndex];
            const dim = !!(part.delimiter || part.notation);
            if (run && runDim !== dim) flush();
            if (!run) { runColumn = fragment.column; runDim = dim; }
            run += fragment.text;
            if (part.presses) {
              const locations = visible.get(fragment.partIndex) ?? [];
              locations.push({ fragment, row: rowIndex });
              visible.set(fragment.partIndex, locations);
            }
          }
          flush();
        }
        base.globalAlpha = 1;
        baseDirty = false;
      }
      glow.clearRect(0, 0, width, height);
      const drawing: Array<{ index: number; value: number; fragment: SheetFragment; row: number }> = [];
      let animating = false;
      for (const [index, pulse] of pulses) {
        const value = sheetGlowValue(pulse, now, motion.matches);
        if (pulse.releaseAt !== null && now >= pulse.releaseAt && value <= 0.001) { pulses.delete(index); continue; }
        const locations = visible.get(index);
        if (!locations) continue;
        if (sheetGlowAnimating(pulse, now, motion.matches)) animating = true;
        for (const location of locations) drawing.push({ index, value, ...location });
      }
      // Erase the static glyphs beneath active cells before painting their eased colors.
      glow.globalAlpha = 1;
      glow.fillStyle = background;
      for (const { fragment, row } of drawing) {
        glow.fillRect(padding + fragment.column * cellWidth - scrollLeft, padding + row * lineHeight - scrollTop,
          fragment.width * cellWidth, lineHeight);
      }
      for (const { index, value, fragment, row } of drawing) {
        const channels = primaryRgba.map((channel, i) => channel + (accentRgba[i] - channel) * value);
        glow.fillStyle = `rgba(${channels[0]},${channels[1]},${channels[2]},${channels[3] / 255})`;
        glow.globalAlpha = parts[index].notation ? 0.35 : 1;
        glow.shadowColor = `rgba(${accentRgba[0]},${accentRgba[1]},${accentRgba[2]},${0.65 * value})`;
        glow.shadowBlur = 8 * value;
        glow.fillText(fragment.text, padding + fragment.column * cellWidth - scrollLeft, padding + row * lineHeight + baseline - scrollTop);
      }
      glow.globalAlpha = 1; glow.shadowBlur = 0;
      if (animating || followScroll.active) requestPaint();
    }
    invalidate = sync;
    requestLayout = requestPaint;
    const observer = new ResizeObserver(() => { baseDirty = true; requestPaint(); });
    observer.observe(input);
    input.addEventListener('scroll', requestPaint, { passive: true });
    window.addEventListener('resize', requestPaint);
    motion.addEventListener('change', requestPaint);
    document.addEventListener('visibilitychange', requestPaint);
    sync(true);
    return () => {
      disposed = true;
      invalidate = () => {};
      requestLayout = () => {};
      cancelAnimationFrame(frame);
      observer.disconnect();
      input.removeEventListener('scroll', requestPaint);
      window.removeEventListener('resize', requestPaint);
      motion.removeEventListener('change', requestPaint);
      document.removeEventListener('visibilitychange', requestPaint);
    };
  });
</script>

<div class="sheet-output" bind:this={host} style:font-size={`${fontSize}px`}>
  <canvas class="sheet-base" bind:this={baseCanvas} aria-hidden="true"></canvas>
  <canvas class="sheet-glow" bind:this={glowCanvas} aria-hidden="true"></canvas>
  <textarea class="sheet-native" bind:this={input} {@attach fromAction(persistScroll, () => `sheet:${playbackStore.activeSong?.id ?? 'none'}`)} value={text} readonly aria-label={label} spellcheck="false" wrap="soft"></textarea>
</div>

<style>
  .sheet-output {
    position: relative;
    flex: 1;
    min-height: 0;
    width: 100%;
    overflow: hidden;
    contain: strict;
    background: var(--card-bg);
    color: var(--text-primary);
    font-family: 'Consolas', 'Courier New', monospace;
    line-height: 1.6;
  }
  canvas {
    position: absolute;
    left: 0;
    top: 0;
    pointer-events: none;
  }
  .sheet-native {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    padding: 14px;
    border: 0;
    outline: none;
    resize: none;
    scrollbar-gutter: stable;
    background: transparent;
    color: transparent;
    -webkit-text-fill-color: transparent;
    caret-color: transparent;
    font: inherit;
    font-variant-ligatures: none;
    white-space: pre-wrap;
    word-break: break-all;
    line-break: anywhere;
    overflow-wrap: anywhere;
    user-select: text;
    cursor: text;
  }
  .sheet-native::selection {
    color: transparent;
    background: color-mix(in srgb, var(--accent-color) 30%, transparent);
  }
</style>
