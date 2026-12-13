interface IconEvents {
  hover?: (active: boolean) => void;
  click?: () => void;
  trigger?: number | boolean;
}

/** Follow the whole button, including the space around a small glyph and its label. */
export function iconButton(node: SVGSVGElement, events: IconEvents) {
  const button = node.closest('button');
  const controller = new AbortController();
  const { signal } = controller;

  if (button && events.hover) {
    const update = () => events.hover?.(button.matches(':enabled:is(:hover, :focus-visible)'));
    for (const event of ['pointerenter', 'pointerleave', 'focus', 'blur']) {
      button.addEventListener(event, update, { signal });
    }
    update();
  }
  if (button && events.click) {
    // A clear action can remove its own button in the same event.
    button.addEventListener('click', () => {
      if (events.trigger === undefined && !button.disabled && !button.inert) events.click?.();
    }, { capture: true, signal });
  }

  return {
    update(next: IconEvents) {
      // The icon preview drives replays explicitly, including its own button clicks.
      const replay = next.trigger !== undefined && next.trigger !== events.trigger;
      events = next;
      if (replay) events.click?.();
    },
    destroy: () => controller.abort()
  };
}
