// The measured groups include their trailing dividers. Only the action text
// can collapse, so it must never affect the decision to change rows.
export function sheetToolbarLayout(width: number, format: number, split: number, label: number) {
  const iconButton = 8 + 15 + 8;
  const minimum = split + iconButton;
  const wrapped = width - format < minimum;
  const available = wrapped ? width : width - format;
  const fullWidth = minimum + label;
  return { wrapped, compact: available < fullWidth, fullWidth };
}

// Move the controls through the two edges as one strip. As in Discover,
// the row containing the center keeps the real inputs and keyboard focus.
export function sheetToolbarPositions(width: number, start: number, controls: number, progress: number) {
  const gutter = 18;
  const travel = Math.max(width - start, controls) + gutter;
  const upper = start + travel * progress;
  const lower = travel * (progress - 1);
  const onLowerRow = lower + controls / 2 >= 0;
  return { upper, lower, onLowerRow };
}
