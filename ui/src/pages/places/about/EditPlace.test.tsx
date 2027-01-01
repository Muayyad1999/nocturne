// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act } from 'react';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { ApplyParams, Gear, Place } from '@/api/types/places/door';
import type { ContactRow } from '@/api/types/places/tree';
import { useToasts } from '@/design/Toast';
import { Questions } from '../door/Questions';
import { ThingForm } from '../things/ThingForm';
import type { OwnField } from '../shared/useSettings';
import { placesOf } from '../shared/places';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { EditPlace } from './PlaceForm';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const sara: ContactRow = { ref: 'contact:s', rev: 1, name: 'Sara', phone: '0151', doors: 1 };
let place: Place;
let contacts: ContactRow[];
let broken: string | null;

const written = (more: Partial<Place>) => ({ ref: 'place:b2a', kind: 'closet', name: 'Closet 2A', rev: 3, ...more }) as Place;

beforeEach(() => {
  place = written({ notes: 'Behind the kitchen', access: { call: ['contact:s', 'contact:hidden'] } });
  contacts = [sara];
  broken = null;
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === broken) throw new RpcError('internal', 'the disk is full');
    if (method === 'app.methods') return ['settings.get'];
    if (method === 'places.get') return { ref: 'place:b2a', kind: 'place', name: place.name, path: [], record: place };
    if (method === 'places.contacts') return { rows: contacts, total: contacts.length };
    if (method === 'settings.get') return { uses: [], fields: [] };
    if (method === 'places.apply') {
      return { step: 1, hash: 'h', counts: { new: 0, changed: 1, same: 0, stopped: 0 }, ops: ((params as ApplyParams).ops ?? []).map((_, i) => ({ i, status: 'changed' })) };
    }
    return { rows: [], total: 0 };
  });
});
afterEach(unmount);

const client = () => createQueryClient();
async function open(own: OwnField[] = [], queryClient = client()) {
  mount(
    <QueryClientProvider client={queryClient}>
      <EditPlace of="place:b2a" name="Closet 2A" own={own} onClose={() => undefined} />
      <Questions />
    </QueryClientProvider>,
  );
  await settle();
  await settle();
  return queryClient;
}
/** Somebody else writes, and the pages behind the form are read again. */
async function changedBySomebody(next: Partial<Place>, queryClient: ReturnType<typeof client>) {
  place = { ...place, ...next, rev: place.rev + 1 };
  await act(() => queryClient.invalidateQueries());
  await settle();
}
const fieldOf = (label: string) => {
  const found = [...document.querySelectorAll('label')].find((one) => one.textContent?.startsWith(label));
  return document.getElementById(found?.getAttribute('for') ?? '') as HTMLInputElement;
};
const saved = () =>
  backend.rpc.mock.calls.filter(([method]) => method === 'places.apply').map(([, params]) => (params as ApplyParams).ops);
const save = async () => {
  press(fieldOf('Name') ?? null, 'Enter');
  click(byName('button', 'Save'));
  await settle();
};

describe('the form of a place', () => {
  it('sends only what was typed in it, with the state it was opened with, when somebody else wrote meanwhile', async () => {
    const queryClient = await open();
    type(fieldOf('Short'), '2A');
    await changedBySomebody({ notes: 'The ladder is in 2B', short: 'x' }, queryClient);
    await save();
    // `rev` is the old one: the door then says that somebody was faster.
    expect(saved()).toEqual([[{ op: 'place.save', ref: 'place:b2a', rev: 3, short: '2A' }]]);
  });

  it('says that it cannot be opened without the list of people, and opens when that is read', async () => {
    broken = 'places.contacts';
    await open();
    expect(byName('[role="alert"]', /The list of people could not be read/).textContent).toContain('the disk is full');
    broken = null;
    click(byName('button', 'Try again'));
    await settle();
    await settle();
    expect(fieldOf('Name').value).toBe('Closet 2A');
  });

  it('keeps whoever is to be called: one who cannot be named here, and one who got a namesake', async () => {
    const queryClient = await open();
    contacts = [sara, { ref: 'contact:t', rev: 1, name: 'Sara', phone: '0162', doors: 0 }, { ref: 'contact:p', rev: 1, name: 'Porter', doors: 0 }];
    await changedBySomebody({}, queryClient);
    click(byName('button', 'One more'));
    type(byName('input', 'Whom to call, 2') as HTMLInputElement, 'Porter');
    await save();
    expect(saved()).toEqual([
      [{ op: 'place.save', ref: 'place:b2a', rev: 3, access: { call: ['contact:s', 'contact:p', 'contact:hidden'] } }],
    ]);
  });

  it('does not empty a field of one’s own that the settings name only after it was opened', async () => {
    place = written({ fields: { cost: '4200' } });
    const queryClient = await open();
    await open([{ key: 'cost', name: 'Cost centre', kind: 'text' }], queryClient);
    expect(fieldOf('Cost centre').value).toBe('4200');
    type(fieldOf('Short'), '2A');
    await save();
    expect(saved()).toEqual([[{ op: 'place.save', ref: 'place:b2a', rev: 3, short: '2A' }]]);
  });
});

describe('a form whose write failed', () => {
  const close = vi.fn();
  const showAndFail = async () => {
    close.mockReset();
    mount(
      <QueryClientProvider client={client()}>
        <EditPlace of="place:b2a" name="Closet 2A" own={[]} onClose={close} />
      </QueryClientProvider>,
    );
    await settle();
    await settle();
    type(fieldOf('Short'), '2A');
    broken = 'places.apply';
    click(byName('button', 'Save'));
    await settle();
    expect(close).not.toHaveBeenCalled();
    broken = null;
  };
  const again = async () => {
    useToasts.getState().toasts.at(-1)?.action?.onSelect();
    await settle();
    await settle();
  };

  it('closes when Try again writes it', async () => {
    await showAndFail();
    await again();
    expect(close).toHaveBeenCalledTimes(1);
  });

  it('stays when something was typed since, which is not written yet', async () => {
    await showAndFail();
    type(fieldOf('Number'), '2.14');
    await again();
    expect(close).not.toHaveBeenCalled();
    expect(fieldOf('Number').value).toBe('2.14');
  });
});

describe('the form of a thing', () => {
  it('does not take what somebody else wrote meanwhile for its own change', async () => {
    const queryClient = client();
    const show = (record: Partial<Gear>) =>
      mount(
        <QueryClientProvider client={queryClient}>
          <ThingForm
            places={placesOf(undefined)}
            thing={{ ref: 'gear:x', name: 'ATTIC', record: { ref: 'gear:x', kind: 'unmanaged_switch', name: 'ATTIC', ...record } as Gear }}
            onClose={() => undefined}
          />
        </QueryClientProvider>,
      );
    show({ rev: 7, notes: 'Old' });
    await settle();
    type(fieldOf('Model'), 'X1');
    show({ rev: 8, notes: 'The fan is loud' });
    await settle();
    click(byName('button', 'Save'));
    await settle();
    expect(saved()).toEqual([[{ op: 'gear.save', ref: 'gear:x', rev: 7, model: 'X1' }]]);
  });
});
