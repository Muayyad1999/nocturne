// @vitest-environment happy-dom
import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { rowOf } from '@/pages/cameras/testing';
import { addressNow, mount, settled, text, type, unmount } from '@/pages/cameras/mounted';

const engine = vi.hoisted(() => ({
  methods: ['cameras.list'],
  asked: [] as unknown[],
  wait: null as Promise<void> | null,
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params?: unknown) => {
    if (method === 'app.methods') return engine.methods;
    engine.asked.push(params);
    await engine.wait;
    return { rows: [rowOf('Gate north', { number: 14 })], total: 1, reading: { read: 1, of: 1 } };
  },
  subscribe: () => () => undefined,
}));

const { CommandPalette, openPalette, registerCommand } = await (async () => {
  const [{ CommandPalette }, { usePalette }, { registerCommand }] = await Promise.all([
    import('../CommandPalette'),
    import('../palette'),
    import('../commands'),
  ]);
  return { CommandPalette, registerCommand, openPalette: () => usePalette.setState({ visible: true }) };
})();

const ran = vi.fn();
let forget = () => {};

beforeEach(() => {
  engine.methods = ['cameras.list'];
  engine.asked = [];
  engine.wait = null;
  ran.mockReset();
  forget = registerCommand({ id: 'test.14', title: 'Port 14 of something', group: 'Test', run: ran });
});
afterEach(() => {
  forget();
  unmount();
});

async function open() {
  await mount(<CommandPalette />, '/');
  await act(async () => openPalette());
  await settled();
}

async function enter() {
  const field = document.querySelector('[role="combobox"]')!;
  await act(async () => {
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  });
  await settled();
}

it('a number and Enter open the camera of that number, with its place beside it', async () => {
  await open();
  await type('Search commands', '14');
  expect(engine.asked).toEqual([{ q: '14', limit: 6 }]);
  expect(text()).toContain('14 · Gate north');
  expect(text()).toContain('SW-B2 Gi1/0/7 · Building B');
  await enter();
  expect(addressNow()).toBe('/cameras/c/gate north');
  expect(ran).not.toHaveBeenCalled();
});

it('Enter before the answer waits for it and runs nothing else', async () => {
  let answer = () => {};
  engine.wait = new Promise((done) => {
    answer = done;
  });
  await open();
  await type('Search commands', '14');
  await enter();
  expect(ran).not.toHaveBeenCalled();
  expect(addressNow()).toBe('/');
  answer();
  await settled();
  expect(addressNow()).toBe('/cameras/c/gate north');
});

it('without cameras in the build nobody asks for them and commands run as ever', async () => {
  engine.methods = [];
  await open();
  await type('Search commands', '14');
  expect(engine.asked).toEqual([]);
  await enter();
  expect(ran).toHaveBeenCalledOnce();
});
