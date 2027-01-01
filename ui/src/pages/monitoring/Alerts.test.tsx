// @vitest-environment happy-dom
/**
 * An alert opened by its address: what the strip's Open, a click on a browser
 * notification and a link somebody sent all do.
 */

import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { Alert } from '@/api/types/monitor';
import { LocalAlerts } from '@/app/LocalAlerts';
import { fakeActivation, fakeAudio } from '@/app/LocalAlerts/fakes.fixture';
import { firing, screenChannel } from '@/app/LocalAlerts/harness.fixture';
import { UNREAD_MS } from '@/design/Dialog';
import { useToasts } from '@/design/Toast/toasts';
import { AlertsTab } from './Alerts';
import { engine } from './engine.fixture';
import { button, dialog, emit, key, named, page, press, settle, words } from './pageKit.fixture';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});
vi.setConfig({ testTimeout: 60_000 });

let alerts: Alert[];
const open = (query = '') => page.open(<AlertsTab />, `/monitoring/alerts${query}`);
const change = async (id: string, patch: Partial<Alert>) => {
  alerts = alerts.map((alert) => (alert.id === id ? { ...alert, ...patch } : alert));
  await emit('alerts.changed', {});
};

beforeEach(() => {
  alerts = [
    firing({ id: 'a1', title: 'The cooling has stopped' }),
    firing({ id: 'a2', title: 'SW2 is not answering' }),
    firing({ id: 'old', title: 'Long over', state: 'resolved', resolved_at: Date.now() }),
  ];
  engine.answers['alerts.list'] = () => alerts.filter((alert) => alert.state !== 'resolved');
  engine.answers['alerts.get'] = ({ id }: { id: string }) =>
    alerts.find((alert) => alert.id === id) ?? new RpcError('not_found', `alert \`${id}\` not found`);
  engine.answers['alerts.rules.list'] = [];
  engine.answers['notify.channels.list'] = [];
});
afterEach(() => page.close());

it('an alert in the address is open, and closing it takes it out of the address', async () => {
  await open('?alert=a2');
  expect(words(dialog('SW2 is not answering'))).toContain('Firing');
  await key('Escape');
  expect(dialog()).toBeUndefined();
  expect(page.address()).toBe('/monitoring/alerts');
});

it('one that is not among the rows is fetched', async () => {
  await open('?alert=old');
  expect(words(dialog('Long over'))).toContain('Resolved');
  expect(engine.asked('alerts.get')).toEqual([{ id: 'old' }]);
});

it('one that is not kept any more is said to be gone', async () => {
  await open('?alert=nothing');
  expect(words(dialog('Alert'))).toContain('This alert is not kept any more');
  expect(button('Try again'), 'asking again finds the same').toBeUndefined();
});

it('an address that names no alert opens none', async () => {
  await open('?alert=');
  expect(dialog()).toBeUndefined();
  expect(engine.asked('alerts.get')).toEqual([]);
});

it('one that could not be read can be asked for again', async () => {
  const answer = engine.answers['alerts.get'];
  engine.answers['alerts.get'] = new RpcError('internal', 'disk full');
  await open('?alert=old');
  expect(words(dialog('Alert'))).toContain('The alert could not be read');
  expect(words(dialog('Alert'))).toContain('disk full');
  engine.answers['alerts.get'] = answer;
  await press(button('Try again'));
  expect(dialog('Long over')).toBeDefined();
});

it('opens also where the list could not be read', async () => {
  engine.answers['alerts.list'] = new RpcError('internal', 'disk full');
  await open('?alert=a1');
  expect(document.body.textContent).toContain('The alerts could not be loaded');
  expect(dialog('The cooling has stopped')).toBeDefined();
});

it('an open alert follows what others do with it, and stays open when it leaves the table', async () => {
  await open('?alert=a1');
  expect(button('Acknowledge')).toBeDefined();
  await change('a1', { state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' });
  expect(words(dialog('The cooling has stopped'))).toContain('on my way');
  expect(button('Acknowledge')).toBeUndefined();
  await change('a1', { state: 'resolved', resolved_at: Date.now() });
  expect(words(dialog('The cooling has stopped'))).toContain('Resolved');
  expect(button('Resolve…'), 'nothing is left to do').toBeUndefined();
});

it('one that was looked at a moment ago is asked for again, for what happened to it since', async () => {
  // Only what fires is listed, so the row goes when somebody takes the alert.
  engine.answers['alerts.list'] = () => alerts.filter((alert) => alert.state === 'firing');
  await open('?alert=a1');
  await key('Escape');
  await change('a1', { state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' });
  await page.go('/monitoring/alerts?alert=a1');
  expect(words(dialog('The cooling has stopped'))).toContain('on my way');
  expect(button('Acknowledge'), 'nobody takes it a second time').toBeUndefined();
});

it('one in the table opens as the table has it while it is being asked for again', async () => {
  await open('?alert=a1');
  await key('Escape');
  await change('a1', { state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' });
  engine.answers['alerts.get'] = () => new Promise(() => {});
  await page.go('/monitoring/alerts?alert=a1');
  expect(words(dialog('The cooling has stopped'))).toContain('on my way');
});

it('one that could not be read again says how old what it shows is, until it can', async () => {
  // Only what fires is listed, so once somebody has taken it there is no row to go by.
  engine.answers['alerts.list'] = () => alerts.filter((alert) => alert.state === 'firing');
  await open('?alert=a1');
  const answer = engine.answers['alerts.get'];
  engine.answers['alerts.get'] = new RpcError('internal', 'disk full');
  await change('a1', { state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' });
  const drawer = () => words(dialog('The cooling has stopped'));
  expect(drawer()).toMatch(/The alert could not be read again\. It is shown as it was at \d/);
  expect(drawer()).toContain('disk full');
  expect(drawer(), 'what was known of it stays').toContain('Firing');
  engine.answers['alerts.get'] = answer;
  await press(button('Try again'));
  expect(drawer()).not.toContain('could not be read');
  expect(drawer()).toContain('on my way');
});

it('a failed read is not held against a row read after it', async () => {
  await open('?alert=a1');
  const drawer = () => words(dialog('The cooling has stopped'));
  const list = engine.answers['alerts.list'];
  engine.answers['alerts.get'] = new RpcError('internal', 'disk full');
  engine.answers['alerts.list'] = () => new Promise(() => {});
  await emit('alerts.changed');
  expect(drawer()).toContain('could not be read again');
  // Then the list is answered, and the alert itself is still waited for.
  engine.answers['alerts.get'] = () => new Promise(() => {});
  engine.answers['alerts.list'] = list;
  await change('a1', { state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' });
  expect(drawer()).toContain('on my way');
  expect(drawer()).not.toContain('could not be read');
});

it('one opened again after a while is asked for once, not twice', async () => {
  await open('?alert=a1');
  await key('Escape');
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  await page.go('/monitoring/alerts?alert=a1');
  expect(engine.asked('alerts.get')).toEqual([{ id: 'a1' }, { id: 'a1' }]);
});

it('a note typed for one alert is not left for the next one that is opened', async () => {
  await open('?alert=a1');
  const note = () => document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Note"]');
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(note(), 'the fan is seized');
    note()?.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await page.go('/monitoring/alerts?alert=a2');
  expect(dialog('SW2 is not answering')).toBeDefined();
  expect(note()?.value).toBe('');
  await page.go('/monitoring/alerts?alert=a1');
  await press(button('Acknowledge'));
  expect(engine.asked('alerts.ack')).toEqual([{ id: 'a1', seen: null }]);
});

it('a note goes with the answer it was typed for, and a resolve that was thought better of sends nothing', async () => {
  const type = (what: string) =>
    act(() => {
      const note = document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Note"]');
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(note, what);
      note?.dispatchEvent(new Event('input', { bubbles: true }));
    });
  engine.answers['alerts.ack'] = () => (alerts = alerts.map((alert) => ({ ...alert, state: 'acknowledged' })))[0];
  await open('?alert=a1');
  type(' on my way ');
  await press(button('Acknowledge'));
  expect(engine.asked('alerts.ack')).toEqual([{ id: 'a1', note: 'on my way', seen: null }]);
  type('fan replaced');
  await press(button('Resolve…'));
  await press(button('Cancel'));
  expect(engine.asked('alerts.resolve')).toEqual([]);
  await press(button('Resolve…'));
  await press(button('Resolve'));
  expect(engine.asked('alerts.resolve')).toEqual([{ id: 'a1', note: 'fan replaced' }]);
});

it('two people take one alert: the second is told about the first before anything of theirs is kept', async () => {
  await open('?alert=a1');
  const field = (label: string, what: string) =>
    act(() => {
      const found = [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')].find(
        (input) => input.labels?.[0]?.textContent === label,
      )!;
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(found), 'value')?.set?.call(found, what);
      found.dispatchEvent(new Event('input', { bubbles: true }));
    });
  field('Note', 'in the closet now');
  field('Your name', 'Omar');
  const at = Date.now() - 3_000;
  const sara = { state: 'acknowledged' as const, acked_at: at, acked_by: 'Sara', ack_note: 'on my way' };
  engine.answers['alerts.ack'] = ({ seen }: { seen: { at: number } | null }) =>
    seen?.at === at
      ? (alerts = alerts.map((alert) => ({ ...alert, ...sara, acked_at: at + 1, acked_by: 'Omar', ack_note: 'in the closet now' })))[0]
      : new RpcError('conflict', 'Sara has already acknowledged that alert', { by: 'Sara', at, note: 'on my way' });
  await press(button('Acknowledge'));
  const question = () => words(dialog('Already acknowledged'));
  expect(question()).toContain('Sara acknowledged this 3 seconds ago: “on my way”.');
  expect(useToasts.getState().toasts.filter(({ tone }) => tone === 'error'), 'nothing has failed').toEqual([]);
  await change('a1', sara);
  // The second press of a double click comes down beside the question, and does not answer it.
  await act(async () => {
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) document.body.dispatchEvent(new PointerEvent(type, { bubbles: true }));
  });
  expect(question()).toContain('Sara acknowledged this');
  const later = performance.now() + UNREAD_MS;
  const now = vi.spyOn(performance, 'now').mockReturnValue(later);
  // The drawer behind it has a Close of its own.
  await press([...dialog('Already acknowledged')!.querySelectorAll('button')].find((found) => words(found) === 'Close'));
  now.mockRestore();
  expect(question()).toBe('');
  expect(engine.asked('alerts.ack')).toHaveLength(1);
  const drawer = () => words(dialog('The cooling has stopped'));
  expect(drawer()).toContain('by Sara — on my way');

  // The drawer has said whose it is: no second question. And the name it
  // shows is the one that goes, also where this browser remembers none.
  localStorage.clear();
  await press(button('Put mine on top'));
  expect(engine.asked('alerts.ack')[1]).toEqual({ id: 'a1', note: 'in the closet now', author: 'Omar', seen: { at } });
  await emit('alerts.changed', {});
  expect(drawer()).toContain('by Omar — in the closet now');
  localStorage.clear();
});

it('closing an alert leaves the rest of the address as it was', async () => {
  await open('?from=mail&alert=a1');
  await key('Escape');
  expect(page.address()).toBe('/monitoring/alerts?from=mail');
});

it('a snoozed alert offers the end of its snooze, not another one', async () => {
  alerts = [firing({ id: 'a1', title: 'The cooling has stopped', snoozed_until: Date.now() + 3_600_000 })];
  await open('?alert=a1');
  await press(button('Snooze'));
  expect([...document.querySelectorAll('[role="menuitem"]')].map(words)).toEqual(['Cancel the snooze']);
  await press(named('[role="menuitem"]', 'Cancel the snooze'));
  expect(engine.asked('alerts.snooze')).toEqual([{ id: 'a1', minutes: 0 }]);
});

it('the menu of a resolved alert offers nothing to do about it', async () => {
  engine.answers['alerts.list'] = [alerts[2]];
  await open();
  const row = [...document.querySelectorAll<HTMLElement>('tbody tr')].find((tr) => words(tr).includes('Long over'));
  act(() => void row?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 })));
  await settle();
  expect([...document.querySelectorAll('[role="menuitem"]')].map(words)).toEqual(['Open']);
});

it('a row that is opened puts its alert in the address, for a link to somebody else', async () => {
  await open();
  const row = [...document.querySelectorAll<HTMLElement>('tbody tr')].find((tr) => words(tr).includes('The cooling'));
  expect(row, 'the row is on the page').toBeDefined();
  act(() => void row?.querySelector('td')?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
  expect(dialog('The cooling has stopped')).toBeDefined();
  expect(page.address()).toBe('/monitoring/alerts?alert=a1');
});

it('two quick presses on a device’s link go to the device, and do not open the alert over it', async () => {
  alerts = [firing({ id: 'a1', device_id: 'd1', device: 'SW1', title: 'The cooling has stopped' })];
  await open();
  const link = named('a', 'SW1');
  await press(link);
  act(() => void link?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
  expect(page.address()).toBe('/monitoring/health?device=d1');
});

it('a name in Arabic keeps its own direction, so that a narrow column cuts its end', async () => {
  alerts = [firing({ id: 'a1', device_id: 'd1', device: 'مفتاح المبنى الشمالي', title: 'انقطع الاتصال — SW1' })];
  await open();
  const cut = [...document.querySelectorAll('tbody [dir="auto"]')].map(words);
  expect(cut).toEqual(['مفتاح المبنى الشمالي', 'انقطع الاتصال — SW1']);
});

describe('on a screen that rings, with the event stream cut, what is done here silences it at once:', () => {
  const strip = () => words(document.querySelector('section[aria-label="Alerts that need attention"]'));

  // One for all of them: a page makes its audio once, when it is loaded.
  const audio = fakeAudio({ allowed: true });

  /** Only the one alert, open and ringing; nothing the engine publishes arrives. */
  async function ringing() {
    const silent = audio.notes.length;
    const activation = fakeActivation();
    activation.use();
    vi.stubGlobal('AudioContext', audio.Context);
    Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });
    alerts = [firing({ id: 'a1', title: 'The cooling has stopped' })];
    engine.answers['app.methods'] = ['app.methods', 'notify.channels.list', 'alerts.list', 'alerts.ack'];
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens')];
    engine.answers['alerts.list'] = ({ state }: { state: string }) =>
      alerts.filter((alert) => (state === 'open' ? alert.state !== 'resolved' : alert.state === state));
    const stored = (patch: Partial<Alert>) => () => (alerts = [{ ...alerts[0]!, ...patch }])[0];
    engine.answers['alerts.ack'] = stored({ state: 'acknowledged', acked_at: Date.now() });
    engine.answers['alerts.resolve'] = stored({ state: 'resolved', resolved_at: Date.now() });
    await page.open(
      <>
        <LocalAlerts />
        <AlertsTab />
      </>,
      '/monitoring/alerts?alert=a1',
    );
    await act(() => vi.advanceTimersByTimeAsync(3_000));
    const first = audio.notes.length;
    expect(first, 'it rings').toBeGreaterThan(silent);
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(audio.notes.length, 'and rings again').toBeGreaterThan(first);
  }
  const silentFromNow = async () => {
    expect(strip()).not.toContain('The cooling has stopped');
    const before = audio.notes.length;
    await act(() => vi.advanceTimersByTimeAsync(3 * 60_000));
    expect(audio.notes).toHaveLength(before);
  };
  afterEach(() => vi.unstubAllGlobals());

  it('an acknowledgement, before the lists have been read again', async () => {
    await ringing();
    engine.answers['alerts.list'] = () => new Promise(() => {});
    await press(button('Acknowledge'));
    await silentFromNow();
  });

  it('but not an acknowledgement the engine could not take', async () => {
    await ringing();
    engine.answers['alerts.ack'] = new RpcError('internal', 'disk full');
    await press(button('Acknowledge'));
    const before = audio.notes.length;
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(strip()).toContain('The cooling has stopped');
    expect(audio.notes.length, 'nobody has it, so it goes on').toBeGreaterThan(before);
  });

  it('a resolve', async () => {
    await ringing();
    await press(button('Resolve…'));
    await press(button('Resolve'));
    await silentFromNow();
  });

  it('a snooze', async () => {
    await ringing();
    engine.answers['alerts.snooze'] = () => (alerts = [{ ...alerts[0]!, snoozed_until: Date.now() + 3_600_000 }])[0];
    await press(button('Snooze'));
    expect([...document.querySelectorAll('[role="menuitem"]')].map(words)).toEqual(['For 1 hour', 'For 4 hours', 'For a day']);
    await press(named('[role="menuitem"]', 'For a day'));
    const before = audio.notes.length;
    await act(() => vi.advanceTimersByTimeAsync(3 * 60_000));
    expect(engine.asked('alerts.snooze')).toEqual([{ id: 'a1', minutes: 1_440 }]);
    expect(audio.notes).toHaveLength(before);
  });

  it('an acknowledgement that came after somebody else’s, which the page then shows', async () => {
    await ringing();
    engine.answers['alerts.ack'] = () => {
      alerts = [{ ...alerts[0]!, state: 'acknowledged', acked_at: Date.now(), ack_note: 'on my way' }];
      return new RpcError('conflict', 'the alert is acknowledged already');
    };
    await press(button('Acknowledge'));
    expect(words(dialog('The cooling has stopped'))).toContain('on my way');
    await silentFromNow();
  });
});
