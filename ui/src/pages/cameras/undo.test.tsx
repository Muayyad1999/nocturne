// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { Toaster } from '@/design/Toast';
import { mount, press, settled, text, unmount } from './mounted';

const engine = vi.hoisted(() => ({ calls: [] as { method: string; params: unknown }[], undo: (() => ({})) as () => unknown, save: (() => ({})) as () => unknown }));
vi.mock('@/api/client', () => ({
  rpc: async (method: string, params?: unknown) => {
    engine.calls.push({ method, params });
    return method === 'cameras.undo' ? engine.undo() : engine.save();
  },
  subscribe: () => () => undefined,
}));
const { useSaving } = await import('./frame/data');

let saving: ReturnType<typeof useSaving>;
function Screen() {
  saving = useSaving();
  return <Toaster />;
}

const NOTHING = { rows: [], conflicts: [] };
let step = 0;
beforeEach(async () => {
  engine.calls = [];
  engine.undo = () => NOTHING;
  engine.save = () => ({ ...NOTHING, step: `s${(step += 1)}` });
  await mount(<Screen />);
});
afterEach(unmount);

const save = () =>
  act(async () => {
    await saving.save([{ device_id: 'gate', rev: 1, set: { name: 'Gate' } }]);
  });
const undone = () =>
  engine.calls.filter((call) => call.method === 'cameras.undo').map((call) => (call.params as { step: string }).step);

it('edits are taken back one after the other, the last first', async () => {
  await save();
  const first = step;
  await save();
  await press('Undo');
  await act(() => saving.undo());
  expect(undone()).toEqual(expect.arrayContaining([`s${first}`, `s${first + 1}`]));
  await act(() => saving.undo());
  await settled();
  expect(undone()).toHaveLength(2);
  expect(text()).toContain('Nothing is left to take back');
});

it('an edit that can no longer be taken back does not block the one before it', async () => {
  await save();
  const first = step;
  await save();
  engine.undo = () => {
    throw new RpcError('not_found', 'that step is gone');
  };
  await act(() => saving.undo());
  expect(text()).toContain('that step is gone');
  engine.undo = () => NOTHING;
  await act(() => saving.undo());
  expect(undone()).toEqual([`s${first + 1}`, `s${first}`]);
});

it('a step that was refused can be taken back once its reason is gone', async () => {
  await save();
  engine.undo = () => {
    throw new RpcError('invalid', 'the vault is locked');
  };
  await act(() => saving.undo());
  expect(text()).toContain('the vault is locked');
  engine.undo = () => NOTHING;
  await press('Try again');
  await settled();
  expect(undone()).toEqual([`s${step}`, `s${step}`]);
  expect(text()).toContain('Taken back');
});

it('a field somebody else wrote meanwhile is named with who wrote it', async () => {
  engine.save = () => ({
    rows: [],
    conflicts: [{ device_id: 'gate', field: 'looks_at', now: 'Yard', by: 'night shift' }],
    login_left_out: ['gate'],
  });
  await act(async () => {
    await saving.save([{ device_id: 'gate', rev: 1, set: { looks_at: 'Gate' } }], {
      names: new Map([['gate', 'Gate 3']]),
    });
  });
  await settled();
  expect(text()).toContain('Gate 3: looks_at was written by night shift meanwhile.');
  expect(text()).toContain('The login in the address was not kept');
});

it('a password of a list that stays in the vault is named, with the way there', async () => {
  await save();
  engine.undo = () => ({ ...NOTHING, removed: ['gate'], logins_kept: ['Cameras out of a list 2'] });
  await act(() => saving.undo());
  await settled();
  expect(text()).toContain('Still in the vault');
  expect(text()).toContain('Cameras out of a list 2');
  expect(text()).toContain('Open the vault');
});
