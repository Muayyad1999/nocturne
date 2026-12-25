// @vitest-environment happy-dom
/**
 * The add dialog as a person reads it, against an engine that is a few lines
 * of test: what it shows is the whole of what would be created, and it says
 * that nothing was added only when somebody said no.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError, unreachableError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { AddPreview } from '@/api/types/discovery';
import { AddDialog } from './AddDialog';
import { PREVIEW_ALL } from './recorded.fixture';

const engine = vi.hoisted(() => ({
  preview: undefined as unknown,
  add: (): Promise<unknown> => new Promise(() => {}),
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string) => {
    if (method === 'discovery.preview') return Promise.resolve(engine.preview);
    if (method === 'discovery.add') return engine.add();
    if (method === 'devices.list' || method === 'credentials.list') return Promise.resolve([]);
    return new Promise(() => {});
  },
  subscribe: () => () => undefined,
}));

let root: Root | null = null;
let host: HTMLElement | null = null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  engine.preview = PREVIEW_ALL;
  engine.add = () => new Promise(() => {});
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

/** Waits for the page to have taken an answer in, however long this machine is about it. */
async function until(seen: () => boolean): Promise<void> {
  for (let waited = 0; !seen(); waited += 1) {
    if (waited > 2_000) throw new Error(`never seen; the page says: ${document.body.textContent}`);
    await act(() => new Promise((resolve) => setTimeout(resolve, 1)));
  }
}

function addButton(): HTMLButtonElement | undefined {
  return [...document.querySelectorAll('button')].find((button) => /^Add \d+ devices?$/.test(button.textContent));
}

async function open(): Promise<HTMLElement> {
  act(() => {
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <AddDialog open scanId={PREVIEW_ALL.scan_id} what="all" onClose={() => undefined} />
      </QueryClientProvider>,
    );
  });
  await until(() => addButton() !== undefined && !addButton()?.disabled);
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!dialog) throw new Error('the dialog is not open');
  return dialog;
}

describe('the devices the preview lists', () => {
  it('can each be read whole, and say why they are called that', async () => {
    const [first, ...rest] = PREVIEW_ALL.rows;
    if (!first) throw new Error('the recorded preview has no row');
    const why = '12 of the devices being added would be named `reception-printer`, so each has its address appended';
    engine.preview = {
      ...PREVIEW_ALL,
      rows: [
        {
          ...first,
          name: 'reception-printer (127.77.0.2)',
          evidence: [...first.evidence, { field: 'suggested.name', source: 'inventory', detail: why }],
        },
        ...rest,
      ],
    } satisfies AddPreview;
    const dialog = await open();
    const titles = [...dialog.querySelectorAll('td [title]')].map((cell) => cell.getAttribute('title'));
    expect(titles).toContain(`reception-printer (127.77.0.2): ${why}`);
    expect(titles).toContain('127.77.0.3: nothing named it, so the address is the name');
  });
});

describe('an add that failed', () => {
  it('added nothing when the engine refused it, and may have when no answer came', async () => {
    engine.add = () => Promise.reject(new RpcError('not_found', 'the scan is not there any more'));
    const refused = await open();
    act(() => addButton()?.click());
    await until(() => refused.textContent.includes('the scan is not there any more'));
    expect(refused.textContent).toContain('Nothing was added: the scan is not there any more');

    engine.add = () => Promise.reject(unreachableError());
    act(() => addButton()?.click());
    await until(() => refused.textContent.includes('Nocturne is not reachable'));
    expect(refused.textContent).not.toContain('Nothing was added');
    expect(refused.textContent).toContain('some of them may be in the inventory');
  });
});
