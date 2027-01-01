// @vitest-environment happy-dom
/** The table of notification channels: what each row says of its channel, and what can be done with it. */

import { act } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { ChannelRow } from '@/api/types/monitor';
import { screenChannel } from '@/app/LocalAlerts/harness.fixture';
import { toast } from '@/design/Toast';
import { formatTime } from '@/lib/time';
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

it('a channel that is switched off says so beside its name', async () => {
  engine.answers['notify.channels.list'] = [{ ...builtin, enabled: false }, wall];
  await page.open(<RulesTab />);
  expect(cells('Nocturne screens')[0]).toBe('Nocturne screensScreensBuilt inOff');
  expect(cells('Operations wall')[0]).toBe('Operations wallScreens');
});

it('a channel behind the locked vault waits, and one that is switched off waits for nothing', async () => {
  engine.answers['notify.channels.list'] = [{ ...hook, locked: true, held: 2 }, { ...hook, id: 'off', name: 'Old hook', enabled: false, locked: true }];
  await page.open(<RulesTab />);
  expect(cells('NOC Slack')[0]).toBe('NOC SlackSlackWaits for the vault');
  expect(cells('Old hook')[0]).toBe('Old hookSlackOff');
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
  const read = Date.now();
  await act(() => vi.advanceTimersByTimeAsync(10 * 60_000));
  engine.answers['notify.channels.list'] = new RpcError('internal', 'disk full');
  await emit('monitor.status_changed', { what: 'channel' });
  expect(text()).toContain('The channels could not be read again.');
  const from = /as they were at (\d\d:\d\d:\d\d)/.exec(text())?.[1];
  expect([formatTime(read - 1_000), formatTime(read)], 'when they were read, not when that failed').toContain(from);
  expect(row('Nocturne screens')).toBeDefined();
});

it('the rule editor does not take channels it could not read for none', async () => {
  const rule = {
    id: 'r1', name: 'Core down', enabled: true, severity: 'critical', for_s: 0, builtin: false, notify: ['wall'],
    condition: { type: 'device_down' }, scope: { device_ids: [], sites: [], roles: [], tags: [], include_lab: false },
  };
  engine.answers['alerts.rules.list'] = [rule];
  engine.answers['notify.channels.list'] = new RpcError('internal', 'disk full');
  await page.open(<RulesTab />);
  const cell = [...document.querySelectorAll('td')].find((td) => words(td).includes('Core down'));
  act(() => void cell?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
  await settle();
  expect(words(dialog())).toContain('The channels could not be read: disk full. What this rule names is kept as it is.');
  expect(words(dialog())).not.toContain('No channels yet');
});

it('two quick presses on a rule’s switch are presses on the switch, and open no editor', async () => {
  engine.answers['alerts.rules.list'] = [
    {
      id: 'r1', name: 'Core down', enabled: true, severity: 'critical', for_s: 0, builtin: false, notify: [],
      condition: { type: 'device_down' }, scope: { device_ids: [], sites: [], roles: [], tags: [], include_lab: false },
    },
  ];
  await page.open(<RulesTab />);
  const twice = async (on: Element | null | undefined) => {
    act(() => void on?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
    await settle();
  };
  const toggle = document.querySelector('input[role="switch"]');
  await twice(toggle);
  await twice(toggle?.closest('label')?.querySelector('span'));
  expect(dialog()).toBeUndefined();
  await twice([...document.querySelectorAll('td')].find((td) => words(td).includes('Core down')));
  expect(words(dialog()?.querySelector('h2'))).toContain('Core down');
});

it('rules sort by how bad their alerts are, not by the alphabet', async () => {
  const scope = { device_ids: [], sites: [], roles: [], tags: [], include_lab: false };
  engine.answers['alerts.rules.list'] = ['low', 'critical', 'info', 'medium', 'high'].map((severity) => ({
    id: severity, name: `rule ${severity}`, enabled: true, severity, for_s: 0, builtin: false, notify: [], condition: { type: 'device_down' }, scope,
  }));
  await page.open(<RulesTab />);
  await press([...(table('Alert rules')?.querySelectorAll<HTMLElement>('thead button') ?? [])].find((el) => words(el) === 'Severity'));
  const names = [...(table('Alert rules')?.querySelectorAll('tbody tr') ?? [])].map((tr) => /rule (critical|high|medium|low|info)/.exec(words(tr))?.[1]);
  expect(names.join()).toBe('critical,high,medium,low,info');
});

it('a channel held back by a locked vault is looked at again once the vault is open', async () => {
  engine.answers['notify.channels.list'] = [{ ...hook, refused: 'the vault is locked' }, builtin];
  await page.open(<RulesTab />);
  expect(words(row('NOC Slack'))).toContain('Sends nothing');
  engine.answers['notify.channels.list'] = [hook, builtin];
  await emit('vault.changed', { locked: false });
  expect(words(row('NOC Slack'))).not.toContain('Sends nothing');
});
