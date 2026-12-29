// The tab has a flat top and two rounded lower corners.
function contour(halfWidth: number, height: number, radius: number, inset = 0) {
  const x = halfWidth - inset;
  const y = height - inset - radius;
  return `M${-x} ${inset}H${x}V${y}a${radius} ${radius} 0 0 1 ${-radius} ${radius}H${radius - x}a${radius} ${radius} 0 0 1 ${-radius} ${-radius}Z`;
}

export function saveMotion(progress: number) {
  function ease(start: number, end: number) {
    const t = Math.min(1, Math.max(0, (progress - start) / (end - start)));
    return (1 - Math.cos(Math.PI * t)) / 2;
  }

  // Shrink from the outlined tab to the solid one. Thicken the inside edge
  // until both sides meet, without expanding the tab beyond its slot.
  const tab = ease(.04, .72);
  const halfWidth = 4.5 - 1.5 * tab;
  const height = 6.5 - 1.25 * tab;
  const stroke = 1.5 + 1.125 * tab;
  const body = ease(.39, .79);
  // The two Fluent variants place the label corners at y=14.25 and y=15.
  const corner = 14.25 + .75 * body;
  return {
    lift: 2.85 * (ease(0, .29) - ease(.29, .60)),
    press: ease(.48, .64) - ease(.64, .94),
    body,
    labelSlot: `M6 21V${corner}a2.25 2.25 0 0 1 2.25 -2.25h7.5a2.25 2.25 0 0 1 2.25 2.25V21H16.5` +
      `V${corner}a.75 .75 0 0 0 -.75 -.75h-7.5a.75 .75 0 0 0 -.75 .75V21Z`,
    tabColor: ease(.04, .34),
    center: 11.5 - .25 * tab,
    tabPath: contour(halfWidth, height, 2.25 - 1.5 * tab)
      + contour(halfWidth, height, .75 * (1 - tab), stroke)
  };
}
