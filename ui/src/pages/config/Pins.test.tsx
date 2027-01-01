// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigVersion, DiffResult } from '@/api/types/config';
import { ConfirmHost } from '@/design/Dialog';
import { useToasts } from '@/design/Toast';
import { readPlace } from './place';
import { VersionPane } from './VersionPane';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface Asked {
  version_id: number;
  reason: string;
}
const pinned = vi.fn<(params: Asked) => void>();
const unpinned = vi.fn<(params: Asked) => void>();
const restored = vi.fn<(params: { version_id: number }) => void>();
/** Whether the engine refuses what it is asked. */
let refuses = false;

vi.mock('./data', () => {
  const idle = { isPending: false, isError: false, isFetching: false };
  return {
    useDiff: () => ({ ...idle, data: NO_DIFF }),
    usePin: () => ({
      ...idle,
      mutate: (params: Asked, handlers?: { onSuccess?: () => void }) => {
        pinned(params);
        if (!refuses) handlers?.onSuccess?.();
      },
    }),
    useUnpin: () => ({
      ...idle,
      mutateAsync: (params: Asked) => {
        unpinned(params);
        return refuses ? Promise.reject(new Error('no')) : Promise.resolve();
      },
    }),
    useRestore: () => ({ ...idle, mutate: (params: { version_id: number }) => restored(params) }),
  };
});
vi.mock('./ConfigView', () => ({ default: () => null }));

const FOR_CHANGE = 'needed to roll back change c7';
const CHANGE = { id: 'c7', role: 'before' as const, title: 'Guest VLAN', state: 'applied' };

const version = (partial: Partial<ConfigVersion> = {}): ConfigVersion => ({
  id: 300,
  number: 3,
  device_id: 'd1',
  kind: 'running',
  sha256: 'abcdef0123456789',
  lines: 90,
  bytes: 2_000,
  first_seen: 1,
  last_seen: 2,
  origin: 'manual',
  pinned: (partial.pin_reasons?.length ?? 0) > 0,
  previous_id: 200,
  previous_number: 2,
  added: 1,
  removed: 0,
  ...partial,
});

const NO_DIFF: DiffResult = {
  a: version(),
  b: version(),
  redacted: true,
  sections: [],
  diff: { added: 0, removed: 0, lines: [] },
};

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  refuses = false;
  pinned.mockReset();
  unpinned.mockReset();
  restored.mockReset();
  useToasts.setState({ toasts: [] });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function show(shown: ConfigVersion): void {
  act(() =>
    root.render(
      <MemoryRouter>
        <VersionPane
          deviceName="SW1"
          kind="running"
          version={shown}
          newest={false}
          before={undefined}
          against={undefined}
          place={readPlace(new URLSearchParams('device=d1'))}
          go={() => undefined}
          canRestore
          onDelete={() => undefined}
        />
        <ConfirmHost />
      </MemoryRouter>,
    ),
  );
}

const facts = () => host.querySelector('[data-testid="version-meta"]')?.textContent ?? '';
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"], [role="alertdialog"]');
function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll('button')].find((entry) => entry.textContent === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}
const press = (name: string, within?: ParentNode) => act(async () => button(name, within).click());
const write = (text: string) =>
  act(() => {
    const input = dialog()!.querySelector('input')!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
async function choose(item: string): Promise<void> {
  await act(async () =>
    document.querySelector<HTMLElement>('[aria-label="More for this version"]')!.click(),
  );
  const found = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
    (entry) => entry.textContent === item,
  );
  if (!found) throw new Error(`no menu item ${item}`);
  await act(async () => found.click());
}

describe('a pinned version', () => {
  it('is asked why it is kept before it is pinned', async () => {
    show(version());
    await press('Pin…');
    expect(pinned).not.toHaveBeenCalled();
    expect(button('Pin it', dialog()!).disabled).toBe(true);
    await write('   ');
    expect(button('Pin it', dialog()!).disabled).toBe(true);
    await write(' before the core swap ');
    await press('Pin it', dialog()!);
    expect(pinned).toHaveBeenCalledExactlyOnceWith({ version_id: 300, reason: 'before the core swap' });
    expect(dialog()).toBeNull();
  });

  it('keeps what was typed when the pin is refused', async () => {
    refuses = true;
    show(version());
    await press('Pin…');
    await write('before the core swap');
    await press('Pin it', dialog()!);
    expect(dialog()?.querySelector('input')?.value).toBe('before the core swap');
  });

  it('says why, in the words of whoever pinned it, and beside that which change needs it', () => {
    show(version({ pin_reasons: ['before the core swap', FOR_CHANGE], changes: [CHANGE] }));
    expect(facts()).toContain('Pinnedbefore the core swap');
    expect(facts()).toContain('Kept forBefore “Guest VLAN”');
    expect(facts()).not.toContain('c7');
  });

  it('is let go at once, and the reason can be put back', async () => {
    show(version({ pin_reasons: ['before the core swap'] }));
    await press('Unpin');
    expect(unpinned).toHaveBeenCalledExactlyOnceWith({ version_id: 300, reason: 'before the core swap' });
    const [told] = useToasts.getState().toasts;
    expect(told?.title).toBe('Version 3 is no longer pinned');
    act(() => told?.action?.onSelect());
    expect(pinned).toHaveBeenCalledExactlyOnceWith({ version_id: 300, reason: 'before the core swap' });
  });

  it('is not said to be let go when that was refused', async () => {
    refuses = true;
    show(version({ pin_reasons: ['before the core swap'] }));
    await press('Unpin');
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it('loses only the reason of whoever unpins it, not the pin of a change', async () => {
    show(version({ pin_reasons: ['before the core swap', FOR_CHANGE], changes: [CHANGE] }));
    await press('Unpin');
    expect(unpinned).toHaveBeenCalledExactlyOnceWith({ version_id: 300, reason: 'before the core swap' });
    const [told] = useToasts.getState().toasts;
    expect(told?.title).toBe('Your pin of version 3 is off');
    expect(told?.description).toContain('a change needs it');
  });

  it('can be given a reason of one’s own while a change keeps it', async () => {
    show(version({ pin_reasons: [FOR_CHANGE], changes: [CHANGE] }));
    await press('Pin…');
    await write('the audit asks for it');
    await press('Pin it', dialog()!);
    expect(pinned).toHaveBeenCalledWith({ version_id: 300, reason: 'the audit asks for it' });
  });

  it('is taken from the change that needs it only after a question', async () => {
    show(version({ pin_reasons: [FOR_CHANGE], changes: [CHANGE] }));
    await choose('Unpin it from its change…');
    expect(unpinned).not.toHaveBeenCalled();
    expect(dialog()?.textContent).toContain('“Guest VLAN” keeps this version for the way back.');
    await press('Unpin', dialog()!);
    expect(unpinned).toHaveBeenCalledExactlyOnceWith({ version_id: 300, reason: FOR_CHANGE });
  });

  it('stays with its change when the question is answered with Cancel', async () => {
    show(version({ pin_reasons: [FOR_CHANGE], changes: [CHANGE] }));
    await choose('Unpin it from its change…');
    await press('Cancel', dialog()!);
    expect(dialog()).toBeNull();
    expect(unpinned).not.toHaveBeenCalled();
  });
});

describe('a version taken for a change that no longer keeps it', () => {
  it('is not said to be kept', () => {
    show(version({ changes: [CHANGE] }));
    expect(facts()).toContain('TakenBefore “Guest VLAN”');
    expect(facts()).not.toContain('Kept for');
    expect(facts()).not.toContain('Pinned');
  });
});

describe('restoring a version', () => {
  it('drafts a change only once that is what somebody wants', async () => {
    show(version());
    await press('Restore this version…');
    expect(dialog()?.textContent).toContain('Nothing is sent to the device');
    await press('Cancel', dialog()!);
    expect(restored).not.toHaveBeenCalled();

    await press('Restore this version…');
    await press('Draft the change', dialog()!);
    expect(restored).toHaveBeenCalledExactlyOnceWith({ version_id: 300 });
  });
});
