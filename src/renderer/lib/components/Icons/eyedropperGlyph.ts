// The button and the desktop cursor share a 20-unit silhouette and glass tube.
export const defaultLiquidLevel = 50;
export const tip = { x: 2, y: 17 };
export const silhouette = 'M2.18 16.05 2.8 14.52C2.56 13.37 2.9 12.25 3.74 11.41L8 7.15'
  + 'C7.34 6.49 7.38 5.7 8.04 5.04L8.54 4.54Q9.64 3.44 10.77 4.57L13 2.34'
  + 'A3.3 3.3 0 0 1 17.66 7L15.43 9.23Q16.56 10.36 15.46 11.46L14.96 11.96'
  + 'C14.3 12.62 13.51 12.66 12.85 12L8.59 16.26C7.75 17.1 6.63 17.44 5.48 17.2'
  + 'L3.95 17.82C2.76 18.31 1.69 17.24 2.18 16.05Z';
export const chamber = 'M9.02 8.15 11.85 10.98 7.65 15.18A2 2 0 0 1 4.82 12.35Z';
export const handle = 'M9 6.13 9.57 5.56Q9.68 5.45 9.8 5.57L10.25 6.02Q10.77 6.54 11.29 6.02'
  + 'L14.02 3.29A1.9 1.9 0 0 1 16.71 5.98L13.98 8.71Q13.46 9.23 13.98 9.75L14.43 10.2'
  + 'Q14.55 10.32 14.44 10.43L13.87 11Z';

// The liquid stays horizontal as it rises from the rounded bottom to the collar.
export function liquidY(percentage: number) {
  const level = Number.isFinite(percentage) ? Math.min(100, Math.max(0, percentage)) : 0;
  return 15.77 - (15.77 - 8.15) * level / 100;
}
