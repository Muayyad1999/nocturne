// @vitest-environment happy-dom
/** What an alert's drawer says of where it rang, and of what it does not know. */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { Alert } from '@/api/types/monitor';
import { useHostKeyQuestions } from '@/app/HostKeyDialog/asked';
import { firing, screenChannel } from '@/app/LocalAlerts/harness.fixture';
import { formatDateTime } from '@/lib/time';
import { AlertDrawer } from './AlertDrawer';
import { engine } from './engine.fixture';
import { button, dialog, emit, page, press, words } from './pageKit.fixture';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});
vi.setConfig({ testTimeout: 60_000 });

const show = (patch: Partial<Alert> = {}) => page.open(<AlertDrawer alert={firing(patch)} onClose={() => {}} />);
/** A fact of the alert by its name; undefined when there is no such line. */
const fact = (name: string) => {
  const term = [...document.querySelectorAll('dt')].find((node) => words(node) === name);
  return term && words(term.nextElementSibling);
};

beforeEach(() => {
  engine.answers['alerts.rules.list'] = [];
  engine.answers['notify.channels.list'] = [
    { ...screenChannel('hook'), name: 'NOC Slack', kind: 'slack', screen: null },
    screenChannel('builtin.screens'),
    screenChannel('wall', { name: 'Operations wall', enabled: false }),
  ];
});
afterEach(() => page.close());

describe('which screens an alert rang on', () => {
  it('the drawer says which screen channels an alert rang on', async () => {
    await show({ screens: ['wall', 'builtin.screens'] });
    expect(fact('Rang on')).toBe('Operations wall, Nocturne screens');
  });

  it('a channel deleted since is said to be gone, not left out', async () => {
    await show({ screens: ['wall', 'builtin.screens', 'gone'] });
    expect(fact('Rang on')).toBe('Operations wall, Nocturne screens, a deleted channel');
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens')];
    await emit('monitor.status_changed', { what: 'channel', channel_id: 'wall' });
    expect(fact('Rang on')).toBe('Nocturne screens, 2 deleted channels');
  });

  it('an alert that reached no screen has no such line', async () => {
    await show({ screens: [] });
    expect(fact('Raised')).toBeDefined();
    expect(fact('Rang on')).toBeUndefined();
  });

  it('channels that could not be read are not called deleted', async () => {
    engine.answers['notify.channels.list'] = new RpcError('internal', 'disk full');
    await show({ screens: ['wall', 'builtin.screens'] });
    expect(fact('Rang on')).toBe('2 screen channels, whose names could not be read');
  });
});

it.each([
  ['a device', { device_id: 'd7', instance: null }],
  ['an address two devices share', { device_id: null, device: null, instance: '192.0.2.7:22' }],
])('leads from an alert about %s to its refused host key, whatever the alert is about', async (_, about) => {
  useHostKeyQuestions.setState({ asked: [], kept: {}, sought: null });
  engine.answers['app.methods'] = ['hostkeys.refused'];
  engine.answers['hostkeys.refused'] = [
    {
      host: '192.0.2.7',
      port: 22,
      known: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:old', first_seen: 1 },
      presented: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:new', openssh: 'ssh-rsa AAAA' },
      since: 2,
      at: 3,
      devices: [{ id: 'd7', name: 'SW-7' }],
    },
  ];
  await show(about);
  await press(button('Look at the key…'));
  expect(useHostKeyQuestions.getState().asked).toEqual(['192.0.2.7 22']);
});

it('what was read yesterday is not shown as if it were from this morning', async () => {
  const read = new Date();
  read.setDate(read.getDate() - 1);
  const failed = new RpcError('internal', 'disk full');
  await page.open(<AlertDrawer alert={firing({})} readAt={read.getTime()} error={failed} onClose={() => {}} />);
  expect(words(dialog())).toContain(`It is shown as it was at ${formatDateTime(read.getTime())}`);
});

it('rules that could not be read do not make this one a deleted rule', async () => {
  await show();
  expect(words(dialog())).toContain('The rule behind this alert has been deleted');
  page.close();
  engine.answers['alerts.rules.list'] = new RpcError('internal', 'disk full');
  await show();
  expect(words(dialog())).toContain('The rules could not be read, so what this one watches is not known.');
  expect(words(dialog())).not.toContain('has been deleted');
});
