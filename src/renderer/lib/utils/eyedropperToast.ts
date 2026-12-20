import type { EyedropperToast } from '../../../shared/types/system';

// Each display measures its own notice. Only the display with the pointer
// reveals it, and can reuse it as the pointer crosses back and forth.
export function prepareEyedropperToast(
  card: HTMLElement, notice: EyedropperToast, durationMs: number, pill: Pick<DOMRect, 'width' | 'height'>,
) {
  card.querySelector('.primary-text')!.textContent = notice.title;
  card.querySelector('.secondary-text')!.textContent = notice.message;
  card.classList.toggle('light', !notice.dark);
  card.style.setProperty('--anim-normal', durationMs + 'ms');
  card.classList.add('preparing');
  card.hidden = false;
  const view = card.ownerDocument.defaultView;
  const bounds = card.getBoundingClientRect();
  if (!view || !bounds.width || !bounds.height || bounds.left < 0 || bounds.top < 0
      || bounds.right > view.innerWidth || bounds.bottom > view.innerHeight
      || card.scrollWidth > card.clientWidth || view.getComputedStyle(card).position !== 'fixed') {
    card.hidden = true;
    return null;
  }

  // Use the resting bounds even while the toast is sliding away.
  const clearanceX = bounds.width + pill.width + 48;
  const clearanceY = bounds.height + pill.height + 48;
  card.hidden = true;
  let offscreen = false;
  let visible = false;
  let exit: Animation | undefined;

  function setOffscreen(next: boolean) {
    if (next === offscreen) return;
    offscreen = next;
    card.classList.toggle('offscreen', next);
  }

  return {
    show() {
      if (visible) return;
      visible = true;
      // An immediate return should continue from the current opacity and scale.
      if (exit) {
        exit.reverse();
        return;
      }
      card.hidden = false;
      card.classList.remove('preparing');
    },
    avoid(x: number, y: number, width: number, height: number) {
      // Wait for a little extra clearance before returning to avoid edge jitter.
      const buffer = offscreen ? 16 : 0;
      setOffscreen(width - x < clearanceX + buffer && height - y < clearanceY + buffer);
    },
    restore() {
      setOffscreen(false);
    },
    async dismiss() {
      if (!visible) return exit?.finished;
      visible = false;
      if (exit) {
        exit.reverse();
        return exit.finished;
      }
      try {
        if (!durationMs || view.matchMedia('(prefers-reduced-motion: reduce)').matches || !card.animate) return;
        // Match ToastContainer's cubic-in exit, including a pick during entry.
        const current = view.getComputedStyle(card);
        exit = card.animate([
          { opacity: current.opacity, transform: current.transform },
          { opacity: 0, transform: 'scale(0.85) translateY(12px)' },
        ], {
          duration: Math.round(durationMs * 0.85),
          easing: 'cubic-bezier(0.33333, 0, 0.66667, 0)',
          fill: 'forwards',
        });
        await exit.finished;
      } finally {
        card.hidden = !visible;
        exit?.cancel();
        exit = undefined;
      }
    },
  };
}
