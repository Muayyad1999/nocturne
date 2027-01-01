// @vitest-environment happy-dom
/**
 * The dialogs that add and ignore finds, as a person reads them, against an
 * engine that is a few lines of test: what would be created can be read whole,
 * and nothing is said to have been left undone unless the engine said no.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError, unreachableError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { AddParams, AddPreview } from '@/api/types/discovery';
import { AddDialog } from './AddDialog';
import { IgnoreDialog } from './IgnoreDialog';
import { PREVIEW_ALL } from './recorded.fixture';

const engine = vi.hoisted(() => ({
  preview: undefined as unknown,
  /** What the engine was asked to preview, in order. */
  previewed: [] as unknown[],
  add: (): Promise<unknown> => new Promise(() => {}),
  ignore: (): Promise<unknown> => new Promise(() => {}),
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string, params?: unknown) => {
    if (method === 'discovery.preview') {
      engine.previewed.push(params);
      return Promise.resolve(engine.preview);
    }
    if (method === 'discovery.add') return engine.add();
    if (method === 'discovery.ignore') return engine.ignore();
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
  engine.previewed = [];
  engine.add = () => new Promise(() => {});
  engine.ignore = () => new Promise(() => {});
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

/** The button that does it, as soon as it can be pressed. */
function button(label: RegExp): HTMLButtonElement | undefined {
  return [...document.querySelectorAll('button')].find((entry) => label.test(entry.textContent) && !entry.disabled);
}

async function open(dialog: ReactNode, does: RegExp): Promise<HTMLElement> {
  act(() => {
    root?.render(<QueryClientProvider client={createQueryClient()}>{dialog}</QueryClientProvider>);
  });
  await until(() => button(does) !== undefined);
  const shown = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!shown) throw new Error('the dialog is not open');
  return shown;
}

const ADD = /^Add \d+ devices?$/;
const openAdd = () => open(<AddDialog open scanId={PREVIEW_ALL.scan_id} what="all" onClose={() => undefined} />, ADD);

describe('the preview', () => {
  it('asks for the finds that were chosen and never first for none, which the engine refuses', async () => {
    // The page keeps the dialog and opens it when finds are chosen.
    const queries = createQueryClient();
    const show = (what: readonly string[]) =>
      act(() => {
        root?.render(
          <QueryClientProvider client={queries}>
            <AddDialog open={what.length > 0} scanId={PREVIEW_ALL.scan_id} what={what} onClose={() => undefined} />
          </QueryClientProvider>,
        );
      });
    show([]);
    show(['127.77.0.2']);
    await until(() => button(ADD) !== undefined);
    show([]);
    show(['127.77.0.3']);
    await until(() => engine.previewed.length > 1 && button(ADD) !== undefined);
    expect(engine.previewed).toEqual(
      [['127.77.0.2'], ['127.77.0.3']].map((addresses) => ({ scan_id: PREVIEW_ALL.scan_id, addresses, defaults: {} })),
    );
  });
});

describe('what is typed for the devices', () => {
  it('asks for one preview once it is typed, and adds nothing until that is there', async () => {
    const dialog = await openAdd();
    const label = [...dialog.querySelectorAll('label')].find((entry) => entry.textContent === 'Site');
    const site = label && dialog.querySelector<HTMLInputElement>(`#${CSS.escape(label.htmlFor)}`);
    if (!site) throw new Error('no field for the site');
    for (const typed of ['N', 'No', 'Nor', 'North']) {
      act(() => {
        // As typing does it: React hears of a value it did not set itself.
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(site, typed);
        site.dispatchEvent(new Event('input', { bubbles: true }));
      });
      // What is on screen was made for another site.
      expect(button(ADD)).toBeUndefined();
    }
    await until(() => button(ADD) !== undefined);
    expect(engine.previewed.map((asked) => (asked as AddParams).defaults)).toEqual([{}, { site: 'North' }]);
  });
});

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
    const dialog = await openAdd();
    const titles = [...dialog.querySelectorAll('td [title]')].map((cell) => cell.getAttribute('title'));
    expect(titles).toContain(`reception-printer (127.77.0.2): ${why}`);
    expect(titles).toContain('127.77.0.3: nothing named it, so the address is the name');
  });
});

describe('an add that failed', () => {
  it('added nothing when the engine refused it, and may have when no answer came', async () => {
    engine.add = () => Promise.reject(new RpcError('not_found', 'the scan is not there any more'));
    const dialog = await openAdd();
    act(() => button(ADD)?.click());
    await until(() => dialog.textContent.includes('the scan is not there any more'));
    expect(dialog.textContent).toContain('Nothing was added: the scan is not there any more');

    engine.add = () => Promise.reject(unreachableError());
    act(() => button(ADD)?.click());
    await until(() => dialog.textContent.includes('Nocturne is not reachable'));
    expect(dialog.textContent).not.toContain('Nothing was added');
    expect(dialog.textContent).toContain('some of them may be in the inventory');
  });
});

describe('the note kept with an ignored address', () => {
  it('is not carried over to the next one', async () => {
    // The page keeps the dialog and opens it when addresses are chosen.
    const ask = (address: string) =>
      open(
        <IgnoreDialog open addresses={[address]} onClose={() => undefined} onIgnored={() => undefined} />,
        /^Ignore 1 address$/,
      );
    const note = (dialog: HTMLElement) => dialog.querySelector('input');
    const first = await ask('127.77.0.4');
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(note(first), 'a printer');
      note(first)?.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(note(first)?.value).toBe('a printer');
    const next = await ask('127.77.0.5');
    expect(next.textContent).toContain('127.77.0.5');
    expect(note(next)?.value).toBe('');
  });
});

describe('an address that could not be ignored', () => {
  it('is said not to be when the engine refused it, and is left open when no answer came', async () => {
    const does = /^Ignore 1 address$/;
    engine.ignore = () => Promise.reject(new RpcError('invalid', 'the note is longer than 500 characters'));
    const dialog = await open(
      <IgnoreDialog open addresses={['127.77.0.4']} onClose={() => undefined} onIgnored={() => undefined} />,
      does,
    );
    act(() => button(does)?.click());
    await until(() => dialog.textContent.includes('the note is longer than 500 characters'));
    expect(dialog.textContent).toContain('Nothing was ignored: the note is longer than 500 characters');

    engine.ignore = () => Promise.reject(unreachableError());
    act(() => button(does)?.click());
    await until(() => dialog.textContent.includes('Nocturne is not reachable'));
    expect(dialog.textContent).not.toContain('Nothing was ignored');
    expect(dialog.textContent).toContain('the Ignore list shows whether');
  });
});
