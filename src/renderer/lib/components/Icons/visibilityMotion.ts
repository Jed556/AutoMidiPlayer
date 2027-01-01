// 0 is visible, 1 is hidden. The same timeline runs backwards to show the model.
export function visibilityMotion(progress: number) {
  function ease(start: number, end: number) {
    const t = Math.min(1, Math.max(0, (progress - start) / (end - start)));
    return t * t * (3 - 2 * t);
  }

  // Blink first. Both lids meet on the same curve, then reopen before the strike.
  const blink = ease(0, .21) - ease(.25, .53);
  const strike = ease(.55, .98);
  const edge = 12 + .25 * blink;
  const half = 9.86 - .5 * blink;
  const top = 5.45 + 8.65 * blink + .87 * strike;
  const bottom = 18.55 - 4.45 * blink - .87 * strike;
  const upper = edge + (top - edge) * .59;
  const lower = edge + (bottom - edge) * .59;
  const shoulder = .82 * half, crown = .48 * half;

  return {
    lid: `M${12 - half} ${edge}C${12 - shoulder} ${upper} ${12 - crown} ${top} 12 ${top}` +
      `S${12 + shoulder} ${upper} ${12 + half} ${edge}` +
      `C${12 + shoulder} ${lower} ${12 + crown} ${bottom} 12 ${bottom}` +
      `S${12 - shoulder} ${lower} ${12 - half} ${edge}Z`,
    stroke: `M19.5 4.5L${19.5 - 15 * strike} ${4.5 + 15 * strike}`,
    opacity: Math.min(1, strike * 12),
  };
}
