// @vitest-environment happy-dom
/**
 * The list of the nights before. One of them can still wait for whoever takes
 * over; the ones before it cannot, and a warning on each would hide the one.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { HandoverHead, HandoverListParams } from '@/api/types/ops';
import { SavedHandovers } from './SavedHandovers';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const HOUR = 3_600_000;

/** The handover of a night so many days ago. */
function night(daysAgo: number, author: string, head: Partial<HandoverHead> = {}): HandoverHead {
  const until = 1_798_170_000_000 - daysAgo * 24 * HOUR;
  return {
    id: author.toLowerCase(),
    period: { since: until - 8 * HOUR, until },
    author,
    waiting: true,
    has_notes: true,
    unavailable: [],
    created_at: until,
    updated_at: until,
    ...head,
  };
}

const HEADS = [
  night(0, 'Omar'),
  night(1, 'Hasan', { alerts_fired: null, changes_applied: 0, incidents_opened: 2 }),
  night(2, 'Sara', { waiting: false, taken_over: { by: 'Ali', at: 1_798_000_000_000 } }),
  // Written by a version that could not ask: nobody knows whether.
  night(3, 'Zaid', { waiting: false }),
];

async function rows(): Promise<string[]> {
  const page = document.createElement('div');
  act(() =>
    createRoot(page).render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>
          <SavedHandovers />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  // Every test has some; a busy machine only needs longer to show them.
  for (let round = 0; round < 100 && page.querySelector('li') === null; round += 1) {
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));
  }
  return [...page.querySelectorAll('li')].map((row) => row.textContent ?? '');
}

beforeEach(() => {
  backend.rpc.mockReset().mockImplementation(async (_method, params) => {
    const { limit = 100 } = params as HandoverListParams;
    return { handovers: HEADS.slice(0, limit), next_cursor: null };
  });
});

describe('who has taken over', () => {
  it('is asked of the newest handover only, and said of the others as far as it is known', async () => {
    const [omars, hasans, saras, zaids] = await rows();
    expect(omars).toContain('Nobody has taken over yet');
    expect(omars).not.toContain('nobody said');
    expect(hasans).not.toContain('Nobody has taken over yet');
    expect(hasans).toContain('nobody said they took it over');
    expect(saras).toContain('taken over by Ali');
    expect(zaids).not.toMatch(/taken over|took it over/);
  });
});

describe('what a night had', () => {
  it('is not called nothing where it could not be counted', async () => {
    const [, hasans] = await rows();
    expect(hasans).toContain('2 incidents');
    expect(hasans).toContain('alerts not known');
    expect(hasans).not.toMatch(/change|null/);
  });
});
