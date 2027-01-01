// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { ApplyParams } from '@/api/types/places/door';
import { Questions } from '../door/Questions';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { PutDialog } from '../things/PutDialog';
import { PlaceQuestions } from './PlaceQuestions';
import { askPlace } from './usePlaceActions';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const code = { name: 'Door code', changed_at: 1, by: { id: 'local', name: 'This computer' } };

beforeEach(() => {
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'places.list') return { places: campus(), without_place: 0, nowhere: 0, rev: 1 };
    if (method === 'places.secret.names') {
      const isHere = (params as { ref: string }).ref === 'place:b2a';
      return { rows: [isHere ? code : { ...code, name: 'door code' }], total: 1 };
    }
    if (method === 'places.apply') {
      const { ops = [], dry_run } = params as ApplyParams;
      const counts = { new: 0, changed: 1, same: 0, stopped: 0 };
      return { ...(dry_run ? {} : { step: 5 }), hash: 'h', counts, ops: ops.map((_op, i) => ({ i, status: 'changed' })) };
    }
    return { rows: [], total: 0 };
  });
});
afterEach(() => {
  act(() => askPlace(null));
  unmount();
});

const merges = () =>
  backend.rpc.mock.calls
    .filter(([method, params]) => method === 'places.apply' && !(params as ApplyParams).dry_run)
    .map(([, params]) => (params as ApplyParams).ops?.[0]);

describe('the field that Enter also submits', () => {
  const enter = async (text: string) => {
    const field = document.querySelector<HTMLInputElement>('[role="dialog"] [role="combobox"]');
    if (!field) throw new Error('no field');
    if (text !== '') type(field, text);
    press(field, 'Enter');
    await settle();
  };
  const written = () =>
    backend.rpc.mock.calls
      .filter(([method]) => method === 'places.apply' || method === 'places.set')
      .map(([, params]) => params);
  const show = async (node: ReactNode) => {
    mount(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>{node}</MemoryRouter>
      </QueryClientProvider>,
    );
    await settle();
    await settle();
  };

  it('moves a place to what was chosen last, never to what stood there before', async () => {
    await show(<PlaceQuestions />);
    const place = placesOf({ places: campus() }).byRef.get('place:c1a');
    if (!place) throw new Error('no closet 1');
    act(() => askPlace({ ask: 'move', places: [place] }));
    await settle();
    await settle();
    await enter('Building B');
    await enter('Hill mast');
    expect(written()).toEqual([]);
    await enter('');
    expect(written()).toMatchObject([{ ops: [{ op: 'place.move', ref: 'place:c1a', to: 'place:m' }] }]);
  });

  it('puts a thing where it was chosen last, by keyboard and with the mouse', async () => {
    const places = placesOf({ places: campus() });
    await show(<PutDialog things={[{ ref: 'gear:a', name: 'SW-A' }]} places={places} onClose={() => undefined} onDone={() => undefined} />);
    await enter('Building B');
    type(document.querySelector<HTMLInputElement>('[role="dialog"] [role="combobox"]') as HTMLInputElement, 'Hill');
    click(byName('[role="option"]', /^Hill mast/));
    await settle();
    expect(written()).toEqual([]);
    click(byName('button', 'Place'));
    await settle();
    expect(written()).toMatchObject([{ things: ['gear:a'], to: 'place:m' }]);
  });
});

describe('two places that are one', () => {
  async function open() {
    mount(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>
          <PlaceQuestions />
          <Questions />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const place = placesOf({ places: campus() }).byRef.get('place:b2a');
    if (!place) throw new Error('no closet 2A');
    act(() => askPlace({ ask: 'merge', place }));
    await settle();
    await settle();
  }
  const other = async (name: string) => {
    const field = document.querySelector<HTMLInputElement>('[role="dialog"] [role="combobox"]');
    if (!field) throw new Error('no field');
    type(field, name);
    press(field, 'Enter');
    await settle();
    await settle();
  };
  const choose = (name: RegExp) => click(byName('label', name).querySelector('input'));
  const button = () => byName('button', 'Make them one') as HTMLButtonElement;

  it('keep the code that was chosen, whichever of the two names stays', async () => {
    await open();
    await other('Building C');
    expect(button().disabled).toBe(true);
    choose(/^HQ \/ Building C/);
    choose(/^That of .*Closet 2A/);
    click(button());
    await settle();
    await settle();
    expect(merges()).toEqual([{ op: 'place.merge', keep: 'place:c', drop: 'place:b2a', secrets: { 'Door code': 'drop' } }]);
  });

  it('ask again which code is right when the other one is another', async () => {
    await open();
    await other('Building C');
    choose(/^That of .*Building C/);
    expect(button().disabled).toBe(false);
    await other('Building B');
    expect(button().disabled).toBe(true);
  });
});
