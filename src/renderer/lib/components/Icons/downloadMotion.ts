interface MotionOptions {
  hovered?: boolean;
  trigger?: number | boolean;
  reduced: boolean;
}

// A dropdown action is a separate control nested inside its option. Listen to
// the closest target so moving across the row doesn't fire the download icon.
export function downloadMotion(svg: SVGSVGElement, options: MotionOptions) {
  const control = svg.closest('button, [role="button"], [role="option"]');
  let pass = 0;

  function play() {
    if (options.reduced || svg.hasAttribute('data-motion') ||
        control?.closest(':disabled, [aria-disabled="true"], [inert]')) return;
    const token = ++pass;
    svg.setAttribute('data-motion', '');
    // Finish all strokes even when the pointer leaves or immediately returns.
    const strokes = svg.getAnimations({ subtree: true }).filter(a => a instanceof CSSAnimation);
    void Promise.allSettled(strokes.map(a => a.finished)).then(() => {
      if (token === pass) svg.removeAttribute('data-motion');
    });
  }

  function onIntent(event: Event) {
    if (options.hovered !== undefined || (event.type === 'focus' && !control?.matches(':focus-visible'))) return;
    play();
  }

  // Shared Button and the icon inspector already provide their own hover state.
  if (options.hovered === undefined) {
    control?.addEventListener('pointerenter', onIntent);
    control?.addEventListener('focus', onIntent);
  }
  if (options.hovered) play();

  return {
    update(next: MotionOptions) {
      const entered = next.hovered && !options.hovered;
      const replay = next.trigger !== undefined && next.trigger !== options.trigger;
      options = next;
      if (next.reduced) {
        pass++;
        svg.removeAttribute('data-motion');
      } else if (entered || replay) {
        play();
      }
    },
    destroy() {
      pass++;
      control?.removeEventListener('pointerenter', onIntent);
      control?.removeEventListener('focus', onIntent);
    },
  };
}
