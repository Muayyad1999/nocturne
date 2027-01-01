import { beforeEach, expect, it, vi } from 'vitest';
import type { SwitchRow } from '@/api/types/cameras/place';

const rpc = vi.hoisted(() => vi.fn());
vi.mock('@/api/client', () => ({ rpc }));
const { giveLogin } = await import('./login');

const rows: SwitchRow[] = ['SW-1', 'SW-2', 'SW-3', 'SW-4'].map((name) => ({
  device_id: name,
  name,
  what: 'switch',
  building: '',
  cameras: 0,
  login: false,
  lab: false,
}));
const holds = new Map<string, string>();
let refusing: string | undefined;

beforeEach(() => {
  holds.clear();
  refusing = undefined;
  rpc.mockReset().mockImplementation(async (method: string, params: { id: string; credential_id?: string }) => {
    if (method === 'devices.update') holds.set(params.id, params.credential_id ?? '');
    return { ok: params.id !== refusing, error: { message: 'refused' } };
  });
});

it('a login goes to the others only after two have taken it', async () => {
  expect(await giveLogin(rows, 'c1', () => undefined)).toEqual({ took: ['SW-1', 'SW-2', 'SW-3', 'SW-4'] });
  expect(rpc.mock.calls.filter(([method]) => method === 'devices.test')).toHaveLength(2);
});

it('a login that is refused is tried on no other switch and is not left on that one', async () => {
  refusing = 'SW-2';
  const tried = await giveLogin(rows, 'c1', () => undefined);
  expect(tried).toEqual({ stopped: { name: 'SW-2', why: 'refused' }, took: ['SW-1'] });
  expect([...holds]).toEqual([
    ['SW-1', 'c1'],
    ['SW-2', ''],
  ]);
});
