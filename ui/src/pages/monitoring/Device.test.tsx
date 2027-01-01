// @vitest-environment happy-dom
/** The open alerts of one device, on its own page and in the table of all of them. */

import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { Alert } from '@/api/types/monitor';
import { firing } from '@/app/LocalAlerts/harness.fixture';
import { DeviceView } from './Device';
import { engine } from './engine.fixture';
import { HealthTab } from './Health';
import { button, dialog, emit, page, press, words } from './pageKit.fixture';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});
vi.setConfig({ testTimeout: 60_000 });

let alert: Alert;
const open = () => page.open(<DeviceView deviceId="d1" onBack={() => {}} />);
const drawer = () => words(dialog('The cooling has stopped'));
const text = () => words(document.body);

beforeEach(() => {
  alert = firing({ id: 'a1', device_id: 'd1', device: 'SW1', title: 'The cooling has stopped' });
  engine.answers['alerts.list'] = () => (alert.state === 'resolved' ? [] : [alert]);
  engine.answers['alerts.get'] = () => alert;
  engine.answers['alerts.resolve'] = () => (alert = { ...alert, state: 'resolved', resolved_at: Date.now() });
  engine.answers['alerts.rules.list'] = [];
  engine.answers['notify.channels.list'] = [];
});
afterEach(() => page.close());

it('an alert resolved on its device’s page is not said to be firing, and not offered a second time', async () => {
  await open();
  await press(button('The cooling has stopped'));
  expect(drawer()).toContain('Firing');
  await press(button('Resolve…'));
  await press(button('Resolve'));
  expect(text()).toContain('Nothing is open for this device.');
  expect(drawer()).toContain('Resolved');
  expect(drawer()).not.toContain('Firing');
  expect(button('Resolve…')).toBeUndefined();
});

it('open alerts that could not be read are not none', async () => {
  const answer = engine.answers['alerts.list'];
  engine.answers['alerts.list'] = new RpcError('internal', 'disk full');
  await open();
  expect(text()).toContain('The open alerts could not be read');
  expect(text()).not.toContain('Nothing is open');
  engine.answers['alerts.list'] = answer;
  await emit('alerts.changed');
  expect(button('The cooling has stopped')).toBeDefined();
  expect(text()).not.toContain('could not be read');
});

it('open alerts that are still being read are not none', async () => {
  engine.answers['alerts.list'] = () => new Promise(() => {});
  await open();
  expect(text()).toContain('Open alerts');
  expect(text()).not.toContain('Nothing is open');
});

it('the table of devices does not say None where the alerts could not be read', async () => {
  const device = {
    id: 'd1', name: 'SW1', address: '10.0.0.1', site: '', role: '', lab: null,
    monitor: { enabled: true, icmp: true }, state: { reachable: true, last_checked: Date.now() },
  };
  engine.answers['devices.list'] = [device];
  engine.answers['alerts.list'] = new RpcError('internal', 'disk full');
  await page.open(<HealthTab />);
  const row = () => [...document.querySelectorAll('tbody tr')].map(words).find((entry) => entry.includes('SW1'));
  expect(row()).toContain('Could not be read');
  engine.answers['alerts.list'] = [];
  await emit('alerts.changed');
  expect(row()).toContain('None');
});
