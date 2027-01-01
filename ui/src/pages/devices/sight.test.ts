// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { bringIntoSight } from './sight';

describe('bringing something into sight', () => {
  /** How it is scrolled to by somebody who did, or did not, ask for less motion. */
  function howItMoves(lessMotion: boolean): ScrollBehavior | undefined {
    vi.spyOn(window, 'matchMedia').mockImplementation(
      (query) =>
        ({ matches: lessMotion && query === '(prefers-reduced-motion: reduce)' }) as MediaQueryList,
    );
    const scroll = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => {});
    bringIntoSight(document.body, 'nearest');
    const [how] = scroll.mock.calls[0] ?? [];
    return typeof how === 'object' ? how.behavior : undefined;
  }

  it('shows where it went', () => {
    expect(howItMoves(false)).toBe('smooth');
  });

  it('moves nothing for somebody who asked for less motion', () => {
    expect(howItMoves(true)).toBe('auto');
  });
});
