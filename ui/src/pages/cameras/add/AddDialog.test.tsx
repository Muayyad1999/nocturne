// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CameraAddParams } from '@/api/types/cameras/add';
import { RpcError } from '@/api/errors';
import { mount, press, settled, text, type, unmount, until } from '../mounted';

const engine = vi.hoisted(() => ({ held: false, asked: [] as unknown[], reads: 0, added: [] as unknown[], fails: 0, dry: {}, hangs: '', ended: 'succeeded' }));
vi.mock('@/api/client', () => ({
  rpc: async (method: string, params?: unknown) => {
    switch (method) {
      case 'cameras.import.read':
        engine.reads += 1;
        engine.asked.push(params);
        if (engine.held) {
          const taken = (params as { take?: number[] }).take?.includes(1);
          return {
            columns: [
              { heading: '', field: 'name', sure: false },
              { heading: '', field: 'address', sure: false },
              { heading: '', sure: false, held: true },
            ],
            rows: [{ row: 1, name: 'Gate 3', address: '192.0.2.14', ...(taken ? { notes: 'north door' } : {}) }],
            problems: taken ? [] : [{ row: 1, why: '2 words stand behind the address' }],
            ...(taken ? {} : { held: [1] }),
            passwords: 0,
          };
        }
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
          state: engine.ended,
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
  Object.assign(engine, { held: false, asked: [], reads: 0, added: [], fails: 0, dry: {}, hangs: '', ended: 'succeeded' });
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

it('a list stopped half way still says which cameras were taken in', async () => {
  engine.ended = 'cancelled';
  await press('Add 1 camera');
  await until('1 new');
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

it('words behind an address are held back until somebody says of that line that they are a note', async () => {
  engine.held = true;
  await type('The list', 'Gate 3 192.0.2.14 north door');
  await until('2 words stand behind the address');
  expect(text()).toContain('Behind the address');
  expect(document.querySelector('table')?.textContent).not.toContain('north door');
  await press('Take as note: Gate');
  await until('Note: north door');
  expect(engine.asked.at(-1)).toMatchObject({ take: [1] });
  expect(text()).not.toContain('Take as note');
  // Another list is another question.
  await type('The list', 'Yard 192.0.2.15 admin word');
  await until('2 words stand behind the address');
  expect(engine.asked.at(-1)).not.toHaveProperty('take');
});
