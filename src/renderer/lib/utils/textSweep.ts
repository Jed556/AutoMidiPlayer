type Size = Pick<DOMRect, 'width' | 'height'>;

/** Keep both labels inside the visible surface, even when a sweep is interrupted. */
export function tooltipRevealFrames(before: Size, after: Size): Keyframe[] {
  const right = 100 * Math.max(0, 1 - before.width / after.width);
  const bottom = 100 * Math.max(0, 1 - before.height / after.height);
  if (!right && !bottom) return [];

  // Browsers can swap gradient images in discrete steps. Use a single
  // gradient and animate its size alongside the continuously moving clip.
  const fade = 20;
  const frame = (offset: number, padding: number): Keyframe => {
    const inset = right * (1 - offset);
    return {
      offset,
      clipPath: `inset(0 ${inset}% ${bottom * (1 - offset)}% 0)`,
      ...(right ? {
        maskImage: `linear-gradient(to left, transparent, black ${fade}px)`,
        maskRepeat: 'no-repeat',
        maskSize: `calc(${100 - inset}% + ${padding}px) 100%`,
      } : {}),
    };
  };
  return [frame(0, fade), frame(0.18, 0), frame(0.82, 0), frame(1, fade)];
}

/** Replace a label along the same diagonal edge used by morphing tooltips. */
export function animateTextSweep(
  label: HTMLElement,
  previous: HTMLElement,
  content: HTMLElement,
  duration: number,
  previousWidth = previous.offsetWidth,
): Animation[] {
  previous.setAttribute('aria-hidden', 'true');
  previous.style.cssText = `position:absolute;left:0;top:0;width:${previousWidth}px;white-space:nowrap;pointer-events:none;`;
  content.appendChild(previous);

  const prevHeight = previous.offsetHeight;
  const currHeight = label.offsetHeight;
  const slant = Math.max(prevHeight, currHeight);
  const maxWidth = Math.max(previousWidth, label.offsetWidth);
  const extent = maxWidth + slant * 2;
  const reveal = (edge: number) => `polygon(0px 0%, ${edge + slant}px 0%, ${edge}px 100%, 0px 100%)`;
  const conceal = (edge: number) => `polygon(${edge + slant}px 0%, ${extent}px 0%, ${extent}px 100%, ${edge}px 100%)`;
  const timing = { duration, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' };
  const animations = [
    previous.animate([{ clipPath: conceal(-slant * 2) }, { clipPath: conceal(extent) }], timing),
    label.animate([{ clipPath: reveal(-slant * 2) }, { clipPath: reveal(extent) }], timing),
  ];
  void animations[1].finished.then(() => previous.remove()).catch(() => {});
  return animations;
}
