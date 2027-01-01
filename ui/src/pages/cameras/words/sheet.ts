import { formatCount } from '@/lib/format';

export const SHEET = {
  left: (cells: number) =>
    cells === 1
      ? 'One pasted cell has no row or column here and was left out'
      : `${formatCount(cells)} pasted cells have no row or column here and were left out`,
};
