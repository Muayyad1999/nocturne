// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CameraAddParams } from '@/api/types/cameras/add';
import { RpcError } from '@/api/errors';
import { mount, press, settled, text, type, unmount, until } from '../mounted';

const engine = vi.hoisted(() => ({ reads: 0, added: [] as unknown[], fails: 0, dry: {}, hangs: '' }));
vi.mock('@/api/client', () => ({
  rpc: async (method: string, params?: unknown) => {
    switch (method) {
      case 'cameras.import.read':
        engine.reads += 1;
        return {
          columns: [{ heading: 'Name', field: 'name', sure: true }],
          rows: [{ row: 1, name: 'Gate', login: 0, hangs_on: engine.hangs }],
          problems: [],
          passwords: 1,
          // Good for one time, as the engine has it.
          logins: `ticket-${engine.reads}`,
        };
      case 'cameras.add': {
        const asked = params as CameraAddParams;
        if (asked.dry_run) {
          return { added: [{ row: 1, name: 'Gate' }], joined: [], refused: [], remarks: [], boxes: [], logins: 0, ...engine.dry };
        }
        engine.added.push(asked);
        if (engine.fails > 0) {
          engine.fails -= 1;
          throw new RpcError('conflict', 'somebody else is adding a list');
        }
        return { job_id: 'j1' };
      }
      case 'jobs.get':
        return {
          id: 'j1',
          state: 'succeeded',
          result: { added: [{ row: 1, name: 'Gate', device_id: 'gate' }], joined: [], refused: [], remarks: [], boxes: [], logins: 1 },
        };
      default:
        return [];
    }
  },
  subscribe: () => () => undefined,
  onConnection: () => () => undefined,
}));
const { AddDialog } = await import('./AddDialog');

beforeEach(async () => {
  Object.assign(engine, { reads: 0, added: [], fails: 0, dry: {}, hangs: '' });
  await mount(<AddDialog onClose={() => undefined} />);
  await type('The list', 'Gate\tadmin\tsecret');
  await until('Add 1 camera');
});
afterEach(unmount);

const tick = () =>
  act(async () => {
    const box = [...document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].at(-1);
    box?.click();
  });

it('the passwords of a list go to the vault only when somebody says so', async () => {
  await press('Add 1 camera');
  expect(engine.added).toHaveLength(1);
  expect(engine.added[0]).not.toHaveProperty('logins');
});

it('a second try after a failure brings the passwords again', async () => {
  engine.fails = 1;
  await tick();
  await press('Add 1 camera');
  expect(text()).toContain('somebody else is adding a list');
  // Reading begins when one stops typing.
  while (engine.reads < 2) await settled(50);
  await press('Add 1 camera');
  expect(engine.added.map((one) => (one as CameraAddParams).logins)).toEqual(['ticket-1', 'ticket-2']);
});

it('a switch that is being written down is not called missing as well', async () => {
  const why = 'no device is called `SW-9 Gi1/0/7`';
  engine.hangs = 'SW-9 Gi1/0/7';
  engine.dry = {
    boxes: [{ name: 'SW-9', rows: 1, known: false }],
    remarks: [{ row: 1, field: 'hangs_on', why }],
  };
  await type('The list', 'Gate\tSW-9 Gi1/0/7');
  await until('Write down SW-9');
  expect(text()).not.toContain(why);
  // Somebody does not want it: then it is missing.
  await act(async () => {
    document.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click();
  });
  expect(text()).toContain(why);
});
