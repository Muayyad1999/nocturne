// @vitest-environment happy-dom
/**
 * *Place* in the forms that are not of these pages: a device that is added or
 * edited, and a list of them that is imported. The finds of a search are in
 * `tests/places-paste.spec.ts`, where there is something to find.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { ImportResult, ImportRow } from '@/api/types/core';
import type { ApplyParams } from '@/api/types/places/door';
import { useToasts } from '@/design/Toast';
import { DeviceDrawer } from '@/pages/devices/DeviceDrawer';
import { deviceRow } from '@/pages/devices/fixtures';
import { ImportDialog } from '@/pages/devices/ImportDialog';
import { Questions } from '../door/Questions';
import { campus, row as place } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const step = { step: 7, hash: 'h', counts: { new: 0, changed: 1, same: 0, stopped: 0 }, ops: [] };
let answers: Record<string, (params: never) => unknown>;
const asked = <T,>(method: string) => backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params as T);

beforeEach(() => {
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  answers = {
    'app.methods': () => ['places.list', 'places.of', 'places.set', 'places.apply', 'devices.test'],
    'credentials.list': () => [],
    'devices.list': () => [],
    'profiles.list': () => ({ profiles: [], problems: [] }),
    'places.list': () => ({ places: [...campus(), place('b2x', 'closet', 'Closet 1', 'b2')], without_place: 0, nowhere: 0 }),
    'places.mine': () => ({ favourites: [], recent: [], views: {}, shows: {} }),
    'places.of': ({ device_ids: ids }: { device_ids: string[] }) => ({ rows: ids.map((id) => ({ device_id: id })), total: ids.length }),
    'places.set': () => step,
    'places.apply': () => step,
    'devices.create': (params: object) => deviceRow({ ...params, id: 'new', port: null, monitor: deviceRow().monitor }),
  };
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    const answer = answers[method];
    if (!answer) throw new RpcError('unknown_method', `no such method: ${method}`);
    return answer(params as never);
  });
});
afterEach(unmount);

async function show(node: React.ReactNode) {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter>
        {node}
        <Questions />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await calm();
}
async function calm() {
  for (let n = 0; n < 8; n++) await settle();
}
const field = (label: RegExp) => {
  const found = [...document.querySelectorAll('label')].find((one) => label.test(one.textContent ?? ''));
  return document.getElementById(found?.htmlFor ?? '') as HTMLInputElement;
};

describe('a device that is added with its place', () => {
  const add = async (by = 'Add device') => {
    type(field(/^Name/), 'SW-41');
    type(field(/^Address/), '10.20.0.51');
    type(field(/^Place/), 'Closet 2A');
    press(field(/^Place/), 'Enter');
    click(byName('button', by));
    await calm();
  };

  it('is put there after it is made, and then the form closes', async () => {
    const onClose = vi.fn();
    await show(<DeviceDrawer open device={null} devices={[]} onClose={onClose} />);
    await add();
    expect(asked('devices.create')).toHaveLength(1);
    expect(asked('places.set')).toEqual([expect.objectContaining({ things: ['gear:dev:new'], to: 'place:b2a' })]);
    expect(onClose).toHaveBeenCalled();
  });

  it('is put there as well by the button that saves it to test it', async () => {
    answers['devices.test'] = () => ({ ok: true, elapsed_ms: 1, profile_detected: false, warnings: [] });
    await show(<DeviceDrawer open device={null} devices={[]} onClose={() => undefined} />);
    await add('Save and test connection');
    expect(asked('places.set')).toHaveLength(1);
    expect(asked('devices.test')).toEqual([{ id: 'new' }]);
  });

  it('keeps the form open where the place could not be written, and says why', async () => {
    answers['places.set'] = () => {
      throw new RpcError('invalid', 'Closet 2A is closed.');
    };
    const onClose = vi.fn();
    await show(<DeviceDrawer open device={null} devices={[]} onClose={onClose} />);
    await add();
    expect(onClose).not.toHaveBeenCalled();
    expect(document.body.textContent + JSON.stringify(useToasts.getState().toasts)).toContain('Closet 2A is closed.');
  });
});

/** What somebody pasted in Places before the switch had an address. */
const byHand = (name: string, more: object = {}) => ({
  ref: `gear:${name.toLowerCase()}`,
  name,
  kind: 'switch',
  place: { id: 'c1a', ref: 'place:c1a', kind: 'closet', name: 'Closet 1' },
  state: { word: 'not_asked' },
  keep_off: false,
  basis: { mark: 'written' },
  ...more,
});
const writtenDown = (...rows: object[]) => {
  answers['app.methods'] = () => ['places.list', 'places.of', 'places.set', 'places.apply', 'places.contents', 'devices.test'];
  answers['places.contents'] = ({ tray }: { tray?: string }) => ({ rows: tray ? [] : rows, total: tray ? 0 : rows.length });
};

describe('a device that is written down in Places already', () => {
  const made = (name = 'SW-41') => deviceRow({ name, id: 'new', monitor: deviceRow().monitor });
  const add = async (place?: string) => {
    type(field(/^Name/), 'sw-41');
    type(field(/^Address/), '10.20.0.51');
    if (place) {
      type(field(/^Place/), place);
      press(field(/^Place/), 'Enter');
    }
    await calm();
    answers['devices.list'] = () => [made()];
  };

  it('is that one, which is said before, and keeps its place where none is chosen', async () => {
    writtenDown(byHand('SW-41'), byHand('SW-42'));
    const onClose = vi.fn();
    await show(<DeviceDrawer open device={null} devices={[]} onClose={onClose} />);
    await add();
    expect(document.body.textContent).toContain('SW-41 is written down in Places already, in Closet 1: it becomes this device');
    click(byName('button', 'Add device'));
    await calm();
    expect(asked<ApplyParams>('places.apply').map((step) => step.ops)).toEqual([[{ op: 'gear.save', ref: 'gear:sw-41', device_id: 'new' }]]);
    expect(onClose).toHaveBeenCalled();
  });

  it('goes to the place that was chosen in the same step', async () => {
    writtenDown(byHand('SW-41'));
    await show(<DeviceDrawer open device={null} devices={[]} onClose={() => undefined} />);
    await add('Closet 2A');
    click(byName('button', 'Save and test connection'));
    await calm();
    expect(asked('places.set')).toEqual([]);
    expect(asked<ApplyParams>('places.apply').map((step) => step.ops)).toEqual([
      [
        { op: 'gear.save', ref: 'gear:sw-41', device_id: 'new' },
        { op: 'gear.put', ref: 'gear:sw-41', place: 'place:b2a' },
      ],
    ]);
  });

  it('is not taken for one of two that are called so, nor for what is a device, retired or of a lab', async () => {
    const campusWithLab = [...campus(), { ...place('lab', 'building', 'Lab'), lab_id: 'demo' }];
    answers['places.list'] = () => ({ places: campusWithLab, without_place: 0, nowhere: 0 });
    const inLab = { place: { id: 'lab', ref: 'place:lab', kind: 'building', name: 'Lab' } };
    for (const rows of [
      [byHand('SW-41'), byHand('SW-41', { ref: 'gear:other' })],
      [byHand('SW-41', { device_id: 'old' })],
      [byHand('SW-41', { standing: 'retired' })],
      [byHand('SW-41', inLab)],
    ]) {
      writtenDown(...rows);
      await show(<DeviceDrawer open device={null} devices={[]} onClose={() => undefined} />);
      await add();
      expect(document.body.textContent).not.toContain('written down in Places already');
      click(byName('button', 'Add device'));
      await calm();
      expect(asked('places.apply')).toEqual([]);
      unmount();
    }
    expect(asked('devices.create')).toHaveLength(4);
  });

  it('says so where nobody could compare it', async () => {
    writtenDown(byHand('SW-41'));
    await show(<DeviceDrawer open device={null} devices={[]} onClose={() => undefined} />);
    await add();
    answers['places.contents'] = () => {
      throw new RpcError('internal', 'the store is busy');
    };
    click(byName('button', 'Add device'));
    await calm();
    expect(useToasts.getState().toasts.map((toast) => toast.title)).toContain('Not compared with what is written in Places');
  });
});

describe('a list of devices with their places', () => {
  const row = (name: string, place?: string): ImportRow => ({ input: { name, address: '10.0.0.1' }, status: 'new', ...(place ? { place } : {}) }) as ImportRow;
  const rows = [row('SW-1', 'Building B / Closet 2A'), row('SW-2', 'Building D'), row('SW-3', 'Closet 1'), row('SW-4')];
  const result: ImportResult = {
    created: 4,
    updated: 0,
    skipped: [],
    places: rows.flatMap((one, n) => (one.place ? [{ device_id: String(n + 1), name: one.input.name ?? '', place: one.place }] : [])),
  };
  const openWith = async () => {
    answers['devices.import_preview'] = () => ({ format: 'csv', rows, new: 4, update: 0, invalid: 0 });
    answers['devices.import'] = () => result;
    await show(<ImportDialog open onClose={() => undefined} />);
    type(byName('textarea', 'Devices to import') as HTMLTextAreaElement, 'name,place');
    await vi.waitFor(async () => {
      await calm();
      byName('button', 'Import 4 devices');
    }, 3000);
    await calm();
  };

  it('shows what becomes of each before anything is written, and writes them all in one step after it', async () => {
    await openWith();
    // The floor may go from a narrow column; the building and the closet not.
    const ways = [...document.querySelectorAll('tbody tr')].map((line) => [...line.querySelectorAll('td')].at(-2)?.textContent);
    expect(ways).toEqual(['Building B / … / Closet 2A', 'HQ / Building D (new)', 'Closet 1: which one?', '—']);
    expect(document.body.textContent).toContain('Closet 1: which one?');
    expect(asked('places.apply')).toEqual([]);
    click(byName('button', 'Import 4 devices'));
    await calm();
    const steps = asked<ApplyParams>('places.apply');
    expect(steps).toHaveLength(1);
    expect(steps[0]?.ops?.map((op) => op.op)).toEqual(['place.save', 'gear.put', 'gear.put']);
  });

  it('does not lose the places without a word where they could not be read', async () => {
    answers['places.list'] = () => {
      throw new RpcError('internal', 'the store is busy');
    };
    await openWith();
    expect(document.body.textContent).toContain('The places could not be read');
    click(byName('button', 'Import 4 devices'));
    await calm();
    expect(asked('places.apply')).toEqual([]);
    expect(useToasts.getState().toasts.map((toast) => toast.title)).toContain('3 devices without the place the list says');
  });

  it('makes nothing twice of what is written down in Places, and says so before and after', async () => {
    writtenDown(byHand('SW-1'), byHand('SW-4'));
    await openWith();
    expect(document.body.textContent).toContain('2 are written down in Places already, and become the devices with their places and cables: SW-1 and SW-4.');
    answers['devices.list'] = () => rows.map((one, n) => deviceRow({ name: one.input.name ?? '', id: String(n + 1) }));
    click(byName('button', 'Import 4 devices'));
    await calm();
    const steps = asked<ApplyParams>('places.apply');
    expect(steps).toHaveLength(1);
    expect(steps[0]?.ops).toEqual([
      { op: 'gear.save', ref: 'gear:sw-1', device_id: '1' },
      // One without a place in the list keeps the one it has.
      { op: 'gear.save', ref: 'gear:sw-4', device_id: '4' },
      expect.objectContaining({ op: 'place.save' }),
      expect.objectContaining({ op: 'gear.put', ref: 'gear:sw-1' }),
      expect.objectContaining({ op: 'gear.put', ref: 'gear:dev:2' }),
    ]);
    expect(useToasts.getState().toasts.map((toast) => toast.description)).toContain('2 devices were written down in Places already, and are those now.');
  });
});
