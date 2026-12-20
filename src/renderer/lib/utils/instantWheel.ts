/** Bypass native wheel easing only for vertical scrolling in app lists and panes. */
export function handleInstantWheel(event: WheelEvent) {
  if (event.defaultPrevented || !event.cancelable || !event.deltaY || event.deltaX ||
      event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;

  const target = event.target;
  if (!(target instanceof Element) || target.closest('textarea, select, input:focus, [contenteditable]')) return;
  const viewport = target.closest<HTMLElement>('.scroll-content');
  if (!viewport) return;

  const { scrollTop, scrollHeight, clientHeight } = viewport;
  if (event.deltaY < 0 ? scrollTop <= 0 : scrollTop + clientHeight >= scrollHeight) return;
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? clientHeight : 1;
  event.preventDefault();
  viewport.scrollBy({ top: event.deltaY * unit, behavior: 'instant' });
}
