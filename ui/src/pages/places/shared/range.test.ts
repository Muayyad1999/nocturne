import { describe, expect, it } from 'vitest';
import { formatCount } from '@/lib/format';
import { isRange, MOST, namesOf } from './range';

const names = (text: string) => {
  const made = namesOf(text);
  return made.ok ? made.names : made.why;
};

describe('brackets in a name count', () => {
  it('makes five floors of Floor [0-4]', () => {
    expect(names('Floor [0-4]')).toEqual(['Floor 0', 'Floor 1', 'Floor 2', 'Floor 3', 'Floor 4']);
  });

  // The engine's own examples: what the page shows is what would be made.
  it.each([
    ['A-[101-103]', ['A-101', 'A-102', 'A-103']],
    ['[A-B][1-2]', ['A1', 'A2', 'B1', 'B2']],
    ['Rack [1,3]', ['Rack 1', 'Rack 3']],
    ['Rack [01-03]', ['Rack 01', 'Rack 02', 'Rack 03']],
    ['Rack [3-1]', ['Rack 3', 'Rack 2', 'Rack 1']],
    ['Rack [1-7/2]', ['Rack 1', 'Rack 3', 'Rack 5', 'Rack 7']],
    ['Rack [odd 1-8]', ['Rack 1', 'Rack 3', 'Rack 5', 'Rack 7']],
    ['Rack [1–3]', ['Rack 1', 'Rack 2', 'Rack 3']],
    ['Building B', ['Building B']],
    ['Room [old]', ['Room [old]']],
    ['Room [', ['Room [']],
    ['[x] [1-2]', ['x 1', 'x 2']],
  ])('%s', (text, made) => {
    expect(names(text)).toEqual(made);
  });

  it('is counted before it is spelled out', () => {
    expect(names('[1-1000][1-1000][1-1000]')).toBe(
      `That would be ${formatCount(1_000_000_000)}; ${formatCount(MOST)} is the most at once.`,
    );
    const made = namesOf(`[1-${MOST}]`);
    expect(made.ok && made.names).toHaveLength(MOST);
    expect(namesOf(`[1-${MOST + 1}]`).ok).toBe(false);
    // More than can be counted at all is refused in the same breath.
    expect(names('[1-99999999]'.repeat(40))).toMatch(/more than can be counted/);
  });

  it('is told from a name without one', () => {
    expect(isRange('Floor [0-4]')).toBe(true);
    expect(isRange('Room [old]')).toBe(false);
  });
});
