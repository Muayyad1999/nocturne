// @vitest-environment happy-dom
/** The table of notification channels: what each row says of its channel, and what can be done with it. */

import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { ChannelRow } from '@/api/types/monitor';
import { screenChannel } from '@/app/LocalAlerts/harness.fixture';
import { toast } from '@/design/Toast';
import { engine } from './engine.fixture';
import { button, dialog, emit, page, press, settle, words } from './pageKit.fixture';
import { RulesTab } from './Rules';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});
vi.setConfig({ testTimeout: 60_000 });

const hook: ChannelRow = { ...screenChannel('hook'), name: 'NOC Slack', kind: 'slack', screen: null, has_secret: true };
const wall = screenChannel('wall', { name: 'Operations wall' });
const builtin = screenChannel('builtin.screens');

const table = (name: string) => document.querySelector<HTMLElement>(`table[aria-label="${name}"]`);
const row = (name: string) =>
  [...(table('Notification channels')?.querySelectorAll<HTMLElement>('tbody tr') ?? [])].find((tr) => words(tr).includes(name));
const cells = (name: string) => [...(row(name)?.querySelectorAll('td') ?? [])].map(words);
const menu = () => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
const item = (label: string) => menu().find((entry) => words(entry).startsWith(label));

async function openMenu(name: string): Promise<void> {
  act(() => void row(name)?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 })));
  await settle();
}

beforeEach(() => {
  engine.answers['alerts.rules.list'] = [];
  engine.answers['maintenance.list'] = [];
  engine.answers['notify.channels.list'] = [hook, wall, builtin];
  engine.answers['notify.channels.test'] = { sent: true, attempts: 1 };
  engine.answers['notify.channels.delete'] = { deleted: true };
});
afterEach(() => {
  vi.restoreAllMocks();
  page.close();
});

it('a screen channel is named in words, and needs no secret', async () => {
  await page.open(<RulesTab />);
  expect(cells('NOC Slack').slice(0, 2)).toEqual(['NOC SlackSlack', 'Set']);
  expect(cells('Operations wall').slice(0, 2)).toEqual(['Operations wallScreens', 'Not needed']);
  expect(cells('Nocturne screens').slice(0, 2)).toEqual(['Nocturne screensScreensBuilt in', 'Not needed']);
});

it('the built-in channel offers no Delete, and says why', async () => {
  await page.open(<RulesTab />);
  await openMenu('Nocturne screens');
  expect(item('Delete…')).toBeUndefined();
  expect(item('The built-in channel cannot be deleted')?.getAttribute('aria-disabled')).toBe('true');
});

it('another screen channel can be deleted, and nobody is told of a URL it never had', async () => {
  await page.open(<RulesTab />);
  await openMenu('Operations wall');
  await press(item('Delete…'));
  expect(words(dialog())).toContain('no screen rings for it any more');
  expect(words(dialog())).not.toMatch(/URL|password|vault/);
  await press(button('Delete'));
  expect(engine.asked('notify.channels.delete')).toEqual([{ id: 'wall' }]);
});

it('a test of a screen channel asks first, from the table too', async () => {
  const said = vi.spyOn(toast, 'success');
  const failed = vi.spyOn(toast, 'error');
  await page.open(<RulesTab />);
  await openMenu('Operations wall');
  await press(item('Test on every open screen…'));
  expect(words(dialog())).toContain('Every screen listening to Operations wall will play a test now.');
  await press(button('Cancel'));
  expect(engine.asked('notify.channels.test')).toEqual([]);
  expect(said).not.toHaveBeenCalled();

  await openMenu('Operations wall');
  await press(item('Test on every open screen…'));
  await press(button('Play the test'));
  expect(engine.asked('notify.channels.test')).toEqual([{ id: 'wall' }]);
  expect(said.mock.calls[0]?.[0]).toBe('A test went to every open screen listening to Operations wall');

  engine.answers['notify.channels.test'] = new RpcError('unavailable', 'the engine is away');
  await openMenu('Operations wall');
  await press(item('Test on every open screen…'));
  await press(button('Play the test'));
  expect(failed.mock.calls).toEqual([['The test could not be sent', { description: 'the engine is away' }]]);
});

it('lists that could not be read are not called empty', async () => {
  engine.answers['notify.channels.list'] = new RpcError('internal', 'disk full');
  engine.answers['maintenance.list'] = new RpcError('internal', 'disk full');
  await page.open(<RulesTab />);
  const text = () => words(document.body);
  expect(text()).toContain('The channels could not be read');
  expect(text()).toContain('The maintenance windows could not be read');
  expect(text()).not.toMatch(/No channels|No maintenance windows/);

  engine.answers['notify.channels.list'] = [builtin];
  await emit('monitor.status_changed', { what: 'channel' });
  expect(row('Nocturne screens')).toBeDefined();
  expect(text()).not.toContain('The channels could not be read');

  // Read once and then not again: what is known stays, with its age.
  engine.answers['notify.channels.list'] = new RpcError('internal', 'disk full');
  await emit('monitor.status_changed', { what: 'channel' });
  expect(text()).toMatch(/The channels could not be read again\. They are shown as they were at \d\d:\d\d/);
  expect(row('Nocturne screens')).toBeDefined();
});

it('a channel held back by a locked vault is looked at again once the vault is open', async () => {
  engine.answers['notify.channels.list'] = [{ ...hook, refused: 'the vault is locked' }, builtin];
  await page.open(<RulesTab />);
  expect(words(row('NOC Slack'))).toContain('Sends nothing');
  engine.answers['notify.channels.list'] = [hook, builtin];
  await emit('vault.changed', { locked: false });
  expect(words(row('NOC Slack'))).not.toContain('Sends nothing');
});
