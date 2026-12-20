/** Top of each possible gap, measured before any rows animate. Tags can make rows taller. */
export function sourceDropSlots(heights: number[], from: number): number[] {
  const slots = [0];
  for (let i = 0; i < heights.length; i++) {
    if (i !== from) slots.push(slots[slots.length - 1] + heights[i]);
  }
  return slots;
}

export function sourceDropIndex(slots: number[], current: number, top: number): number {
  // Avoid toggling between two gaps when the pointer rests on a midpoint.
  const tolerance = 3;
  while (current + 1 < slots.length && top > (slots[current] + slots[current + 1]) / 2 + tolerance) current++;
  while (current > 0 && top < (slots[current - 1] + slots[current]) / 2 - tolerance) current--;
  return current;
}

export function sourceDisplayIndex(index: number, from: number, to: number): number {
  if (index === from) return to;
  if (index > from && index <= to) return index - 1;
  if (index < from && index >= to) return index + 1;
  return index;
}
