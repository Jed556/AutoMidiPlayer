/** Move a popup outside clipping ancestors and detach it when its owner unmounts. */
export function portal(node: HTMLElement, target: HTMLElement = document.body) {
  if (node.parentElement !== target) target.appendChild(node);
  return () => node.remove();
}
