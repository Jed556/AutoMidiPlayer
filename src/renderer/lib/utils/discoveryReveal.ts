export type RevealShape = { bar: Element; target: HTMLElement; from: DOMRect; to: DOMRect };
export type DetailLayout = { host: HTMLElement; content: HTMLElement; startHeight: number; endHeight: number };

/** Keep the final change on the last frame for every row, including sparse MIDI indices. */
export function trackCounterValue(target: number, progress: number) {
  if (!target || progress <= 0) return 0;
  if (progress >= 1) return target;
  const steps = Math.min(target, 8);
  return Math.round(target * Math.floor(progress * steps) / steps);
}

/** Cards fade their opaque placeholder over the loaded song. The transparent
 * details list needs both layers to fade after the panel has resized. */
export function playDiscoveryReveal(
  skeleton: HTMLElement, shapes: RevealShape[], beat: number, onfinish: () => void, details?: DetailLayout,
) {
  const animations: Animation[] = [];
  const labels = new Map<Element, { bar: SVGRectElement; width: number }>();
  const transforms = new Map<Element, Animation>();
  const morph = details
    ? { duration: beat, easing: 'cubic-bezier(.22, 1, .36, 1)' }
    : { duration: beat * 2, easing: 'cubic-bezier(.32, 0, .2, 1)' };
  for (const { bar, target, from, to } of shapes) {
    if (from.width <= 0 || from.height <= 0) continue;
    if (!details && (target.dataset.shape === 'title' || target.dataset.shape === 'credit')) {
      labels.set(target, { bar: bar as SVGRectElement, width: to.width });
      // A replacement song may supply a credit that the first one lacked.
      if (!to.width) continue;
    }
    // Details grow in from their respective column edges.
    const rightAligned = details && target.dataset.shape === 'value';
    const dx = rightAligned ? to.x + to.width - (from.x + from.width) : to.x - from.x;
    const dy = (to.y + to.height / 2) - (from.y + from.height / 2);
    if (!dx && !dy && from.width === to.width) continue;
    transforms.set(bar, bar.animate([
      { transform: 'none' },
      { transform: `translate(${dx}px, ${dy}px) scaleX(${to.width / from.width})` },
    ], { ...morph, fill: 'forwards' }));
  }
  const fade: KeyframeAnimationOptions = details
    ? { duration: beat, delay: beat, fill: 'both' }
    : { duration: morph.duration, easing: 'ease-in-out', fill: 'both' };
  if (details) {
    const { host, content, startHeight, endHeight } = details;
    if (Math.abs(endHeight - startHeight) > 0.5) {
      const heights = [{ height: startHeight + 'px' }, { height: endHeight + 'px' }];
      for (const surface of [host, skeleton]) {
        animations.push(surface.animate(heights, { ...morph, fill: 'forwards' }));
      }
    }
    animations.push(content.animate([{ opacity: 0 }, { opacity: 1 }], fade));
  }
  const reveal = skeleton.animate([{ opacity: 1 }, { opacity: 0 }], fade);
  reveal.onfinish = onfinish;

  // A late page can replace a song in a reused slot. Follow the visible
  // label from the current bar width without restarting the card fade.
  const observer = labels.size ? new ResizeObserver(entries => {
    const remaining = morph.duration - Number(reveal.currentTime);
    if (remaining <= 0) return;
    const changes = [];
    for (const { target, contentRect } of entries) {
      const label = labels.get(target);
      if (!label || Math.abs(label.width - contentRect.width) < 0.1) continue;
      label.width = contentRect.width;
      const { bar } = label;
      const base = bar.getBBox().width;
      if (base > 0) changes.push({ bar, start: bar.getBoundingClientRect().width / base, end: label.width / base });
    }
    for (const { bar, start, end } of changes) {
      transforms.get(bar)?.cancel();
      transforms.set(bar, bar.animate([
        { transform: `scaleX(${start})` }, { transform: `scaleX(${end})` },
      ], { duration: remaining, easing: morph.easing, fill: 'both' }));
    }
  }) : undefined;
  for (const target of labels.keys()) observer?.observe(target);
  return () => {
    observer?.disconnect();
    reveal.onfinish = null;
    reveal.cancel();
    for (const animation of transforms.values()) animation.cancel();
    for (const animation of animations) animation.cancel();
  };
}
