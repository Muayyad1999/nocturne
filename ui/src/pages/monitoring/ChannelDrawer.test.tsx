// @vitest-environment happy-dom
/**
 * The channel drawer. Two things are seen nowhere else:
 *
 * A channel saved before a rule existed is sent nothing, and the drawer says
 * so, and why, where the box that answers it is — before anybody has tried it
 * and lost an alert. The engine cannot be made to hold such a channel through
 * its methods (a save refuses one), so this is the only place the words are
 * seen on a screen; they are the engine's own, as `notify.channels.list`
 * gives them.
 *
 * And a screen channel, which has no secret: what the drawer asks of the
 * others must not stand in its way.
 */

import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { RpcError } from '@/api/errors';
import type { ChannelRow, ScreenSound } from '@/api/types/monitor';
import { useThisScreen } from '@/app/LocalAlerts';
import { screenChannel } from '@/app/LocalAlerts/harness.fixture';
import { ChannelDrawer } from './ChannelDrawer';
import { engine } from './engine.fixture';
import { useVaultGate } from '@/app/VaultGate/gate';
import { box, button, dialog, input, key, list, page, press, put, settle, words } from './pageKit.fixture';
import { waitsForVault } from './vocab';

vi.mock('@/api/client', async (original) => {
  const { engine } = await import('./engine.fixture');
  return { ...(await original<object>()), rpc: engine.rpc, subscribe: engine.subscribe };
});

const samples = vi.hoisted(() => [] as string[]);
/** What a press on Play comes to. */
const outcome = vi.hoisted(() => ({ now: 'played' }));
vi.mock('@/app/LocalAlerts', async (original) => ({
  ...(await original<object>()),
  // The sound itself is the shell's, and tested there.
  playSample: (sound: ScreenSound) => {
    samples.push(sound);
    return Promise.resolve(outcome.now);
  },
}));

vi.setConfig({ testTimeout: 60_000 });

/** What `notify.channels.list` answers for an `http://` webhook nobody marked. */
const URL_IN_CLEAR =
  'the webhook URL is http://, so the URL — for most receivers the secret that lets anyone post to them — and every alert would cross the network as text anybody on the way can read: use https://, or mark the receiver as being on your own network';

function row(patch: Partial<ChannelRow> = {}): ChannelRow {
  return {
    id: 'old',
    name: 'old LAN hook',
    kind: 'webhook',
    enabled: true,
    min_severity: 'info',
    email: null,
    own_network: false,
    has_secret: true,
    last_sent_at: null,
    last_error: null,
    created_at: 0,
    updated_at: 0,
    builtin: false,
    screen: null,
    refused: null,
    locked: false,
    held: 0,
    ...patch,
  };
}

const closed = vi.fn();
const show = (channel: ChannelRow | null) => page.open(<ChannelDrawer channel={channel} onClose={closed} />);
const builtin = () => screenChannel('builtin.screens');

const statuses = () => [...document.querySelectorAll('[role="status"]')].map(words);
const text = () => words(dialog());
/** What the example says and shows. */
const example = () => [...document.querySelectorAll('[aria-label="Example"] dd')].map(words);

/** This screen's own choices, as its settings make them. */
let choose: ReturnType<typeof useThisScreen>[1] | undefined;
function Chooser() {
  [, choose] = useThisScreen();
  return null;
}

beforeEach(() => {
  closed.mockReset();
  samples.length = 0;
  outcome.now = 'played';
  engine.answers['notify.channels.list'] = [builtin()];
  engine.answers['notify.channels.save'] = (params: object) => params;
  engine.answers['notify.channels.test'] = { sent: true, attempts: 1 };
});
afterEach(() => page.close());

describe('a channel nothing is sent to', () => {
  it('says so, and what to change, before anything is tried', async () => {
    await show(row({ refused: URL_IN_CLEAR }));
    expect(statuses()).toContain(`Nothing is sent to this channel as it is saved: ${URL_IN_CLEAR}.`);
    expect(box('The receiver is on my own network'), 'the box that answers it is in the same drawer').toBeDefined();
  });

  it('says nothing of the kind about a channel that is sent to', async () => {
    await show(row());
    expect(statuses().some((words) => words.startsWith('Nothing is sent'))).toBe(false);
  });

  it('a webhook still cannot be saved without the URL it posts to', async () => {
    await show(null);
    await put(input('Name'), 'NOC Slack');
    expect(button('Save')?.disabled).toBe(true);
    expect(text()).toContain('A webhook channel cannot be saved without the URL it posts to.');
  });

  it('a mail server that asks for no log-in is not said to need a password', async () => {
    const email = { host: 'smtp.example.net', port: 25, starttls: 'auto', username: '', from: 'a@example.net', to: ['b@example.net'] };
    await show(row({ kind: 'email', has_secret: false, email }));
    expect(text()).not.toContain('cannot send anything');
    expect(button('Send a test message')?.disabled).toBe(false);
  });
});

describe('a screen channel', () => {
  it('is saved and tested without a secret', async () => {
    await show(builtin());
    expect(text()).toContain('Built in');
    expect(text()).not.toMatch(/Webhook URL|my own network|secret|cannot be saved|Password/);

    await put(input('Name'), 'Operations room');
    expect(button('Save')?.disabled).toBe(false);
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toEqual([
      {
        id: 'builtin.screens',
        name: 'Operations room',
        kind: 'screen',
        enabled: true,
        min_severity: 'high',
        screen: builtin().screen,
      },
    ]);
    expect(closed).toHaveBeenCalledOnce();

    await press(button('Test on every open screen…'));
    await press(button('Play the test'));
    expect(engine.asked('notify.channels.test')).toEqual([{ id: 'builtin.screens' }]);
  });

  it('testing it asks first, naming the channel, and says what the test is of', async () => {
    await show(builtin());
    await press(button('Test on every open screen…'));
    const question = words(dialog());
    expect(question).toContain('Play a test on every open screen?');
    expect(question).toContain('Every screen listening to Nocturne screens will play a test now.');
    expect(question).not.toContain('last saved');
    await press(button('Cancel'));
    expect(engine.asked('notify.channels.test')).toEqual([]);

    // What was changed and not saved is not what will be heard.
    await put(list('Sound for critical alerts'), 'chime');
    await press(button('Test on every open screen…'));
    expect(words(dialog())).toContain('The test uses the channel as it was last saved');
    await press(button('Play the test'));
    expect(engine.asked('notify.channels.test')).toHaveLength(1);
    expect(statuses().join()).toContain('A test went to every open screen listening to Nocturne screens. On this one,');
  });

  it('a press on Play that could not be heard says so, and where to look', async () => {
    await page.open(
      <>
        <Chooser />
        <ChannelDrawer channel={builtin()} onClose={closed} />
      </>,
    );
    outcome.now = 'waiting_for_click';
    await press(button('Play the sound for critical alerts'));
    expect(text()).toContain('This browser did not let the page play it.');
    outcome.now = 'unavailable';
    await press(button('Play the sound for critical alerts'));
    expect(text()).toContain('This browser cannot play sound from a page.');
    outcome.now = 'played';
    act(() => choose?.({ volume: 0 }));
    await press(button('Play the sound for critical alerts'));
    expect(text()).toContain('The volume of this screen is 0');
    expect(text()).not.toContain('Played at');
    act(() => choose?.({ volume: 70 }));
  });

  it('the desktop application listens to every channel, whatever was ticked in a browser', async () => {
    await page.open(
      <>
        <Chooser />
        <ChannelDrawer channel={builtin()} onClose={closed} />
      </>,
    );
    act(() => {
      choose?.({ listen: ['another'] });
      useConnection.setState({ transport: 'tauri' });
    });
    await press(button('Test on every open screen…'));
    await press(button('Play the test'));
    act(() => {
      choose?.({ listen: 'all' });
      useConnection.setState({ transport: 'http' });
    });
    expect(statuses().join()).toContain('On this one, the line across the top says so');
  });

  it('what its floor keeps away is marked beside its sound', async () => {
    await show(builtin());
    const away = () =>
      [...document.querySelectorAll('[aria-label^="Sound for"]')]
        .filter((el) => words(el.closest('div[class*="sound"]')).includes('Not sent here'))
        .map((el) => el.getAttribute('aria-label'));
    expect(away()).toEqual(['Sound for medium alerts', 'Sound for low alerts', 'Sound for info alerts']);
    await put(list('Only from'), 'low');
    expect(away()).toEqual(['Sound for info alerts']);
  });

  it('a tick taken away and put back loses nothing that stood under it', async () => {
    await show(builtin());
    await put(input('Seconds between rings'), '120');
    const again = box('Ring again until somebody acknowledges the alert');
    await press(again);
    expect(input('Seconds between rings')).toBeUndefined();
    await press(again);
    expect(input('Seconds between rings')?.value).toBe('120');

    const quiet = box('Make no sound and say nothing at certain hours');
    await press(quiet);
    await put(input('Quiet from'), '20:30');
    await press(box('Sunday'));
    await press(quiet);
    await press(quiet);
    expect(input('Quiet from')?.value).toBe('20:30');
    expect(box('Sunday')?.checked).toBe(false);
  });

  it('switched off, it says what that silences and where the alerts are then', async () => {
    await show(builtin());
    const says = 'Switched off, it makes no sound, shows no line and no system notification on any screen.';
    expect(text()).not.toContain(says);
    await press(box('Channel is on'));
    expect(text()).toContain(says);
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toMatchObject([{ id: 'builtin.screens', enabled: false }]);
  });

  it('after a test, a screen that does not listen to it says so, and a failed one says why', async () => {
    await page.open(
      <>
        <Chooser />
        <ChannelDrawer channel={builtin()} onClose={closed} />
      </>,
    );
    choose?.({ listen: ['another'] });
    await settle();
    await press(button('Test on every open screen…'));
    await press(button('Play the test'));
    expect(statuses().join()).toContain('This one does not listen to it (Settings → This screen).');

    engine.answers['notify.channels.test'] = new RpcError('not_found', 'channel `builtin.screens` not found');
    await press(button('Test on every open screen…'));
    await press(button('Play the test'));
    expect(words(document.querySelector('[role="alert"]'))).toBe('channel `builtin.screens` not found');
    expect(statuses().join()).not.toContain('A test went');
    choose?.({ listen: 'all' });
  });

  it('says which channel has the say where an alert comes on more than one', async () => {
    const says = 'An alert that comes on several rings once, the way of the one with the highest “Only from”';
    engine.answers['notify.channels.list'] = [builtin(), row(), screenChannel('wall', { name: 'Wall', enabled: false })];
    await show(builtin());
    expect(text(), 'no other can ring').not.toContain(says);
    page.close();
    engine.answers['notify.channels.list'] = [builtin(), screenChannel('wall', { name: 'Wall' })];
    await show(builtin());
    expect(text()).toContain(says);
  });

  it('the line it will say, and the notification, follow the include switches', async () => {
    await show(builtin());
    expect(example()).toEqual(['Nothing: Speak is off', 'Critical alertDevice down']);

    await press(box('Speak: say each alert once, with its first sound'));
    expect(example()[0]).toBe('“Critical alert: Device down.”“Resolved: Device down.” once it is over');
    await press(box('Include the device’s name'));
    expect(example()).toEqual([
      '“Critical alert on CORE-SW1: Device down.”“Resolved on CORE-SW1: Device down.” once it is over',
      'Critical alert on CORE-SW1Device down',
    ]);
    await press(box('Include the alert’s title'));
    expect(example()).toEqual([
      '“Critical alert on CORE-SW1: Device down CORE-SW1.”“Resolved on CORE-SW1: Device down CORE-SW1.” once it is over',
      'Critical alert on CORE-SW1Device down CORE-SW1',
    ]);

    // A line is said with its sound: none, and nothing is said.
    await put(list('Sound for critical alerts'), 'none');
    await put(list('Sound for resolved alerts'), 'none');
    expect(example()[0]).toBe('Nothing: a line is said with its sound, and that is None');
    await put(list('System notification'), 'never');
    expect(example()[1]).toBe('No system notification');
  });

  it('each sound can be heard before it is chosen for everybody, and None cannot', async () => {
    await show(builtin());
    await press(button('Play the sound for critical alerts'));
    await put(list('Sound for critical alerts'), 'double');
    await press(button('Play the sound for critical alerts'));
    await press(button('Play the sound for resolved alerts'));
    expect(samples).toEqual(['siren', 'double', 'chime']);
    expect(text()).toContain('Played at 70%, this screen’s volume.');
    expect(button('Play the sound for info alerts')?.disabled).toBe(true);
    const asked = new Set(engine.calls.map((call) => call.method));
    expect([...asked], 'a sample is this screen’s own business').toEqual(['notify.channels.list']);
  });

  it('says what the repeats come to, for the alerts that reach the channel', async () => {
    await show(builtin());
    const rhythm = () => /(An alert from \w+ up|A critical alert|Every alert)[^.;]*rings[^;.]*/.exec(text())?.[0];
    expect(rhythm()).toBe('A critical alert nobody acknowledges rings 10 times over 9m, then falls silent');
    // High is the channel's floor: what is below it never comes, whatever the repeats are for.
    await put(list('Repeats are for'), 'info');
    expect(rhythm()).toBe('An alert from high up nobody acknowledges rings 10 times over 9m, then falls silent');
    // Every severity reaches the channel, and info has no sound to repeat.
    await put(list('Only from'), 'info');
    expect(rhythm()).toBe('Every alert nobody acknowledges rings 10 times over 9m, then falls silent');
    expect(text()).toContain('it stays on the strip. Without a sound, and so without a ring: info.');
    await put(list('Only from'), 'high');
    for (const which of ['critical', 'high']) await put(list(`Sound for ${which} alerts`), 'none');
    expect(text()).toContain('An alert from high up does not ring at all: its sound above is None.');
    await put(list('Sound for high alerts'), 'alarm');
    expect(text()).toContain('without a ring: critical.');
    await put(list('Sound for critical alerts'), 'siren');
    await put(input('Rings in all'), '1');
    expect(text()).toContain('rings once: one time in all leaves nothing to repeat.');
    await put(input('Rings in all'), 'x');
    expect(rhythm()).toBeUndefined();
  });

  it('a new one starts from what is worth a noise, unless somebody has chosen already', async () => {
    await show(null);
    expect(list('Only from')?.value).toBe('info');
    await put(list('Kind'), 'screen');
    expect(list('Only from')?.value).toBe('high');
    await put(input('Name'), 'Workshop');
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')[0]).toMatchObject({ kind: 'screen', min_severity: 'high' });

    await put(list('Only from'), 'low');
    await put(list('Kind'), 'slack');
    await put(list('Kind'), 'screen');
    expect(list('Only from')?.value).toBe('low');
  });

  it('a number the engine could not read is caught here, beside its box, and nothing is sent', async () => {
    await show(builtin());
    await put(input('Seconds between rings'), '60.5');
    expect(text(), 'nobody is told off while typing').not.toContain('A whole number');
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toEqual([]);
    const every = input('Seconds between rings');
    expect(document.activeElement).toBe(every);
    expect(words(document.getElementById(every?.getAttribute('aria-describedby') ?? ''))).toBe(
      'A whole number of seconds from 30 to 3600 (an hour).',
    );
    await put(every, '90');
    expect(text()).not.toContain('A whole number');
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toMatchObject([{ screen: { repeat_every_s: 90 } }]);
  });

  it('a refusal about quiet hours is shown at them, and goes once they are changed', async () => {
    const words_ = 'quiet hours need a start and an end that differ, as HH:MM, and at least one day';
    engine.answers['notify.channels.save'] = new RpcError('invalid', words_, { field: 'quiet' });
    await show(builtin());
    await press(box('Make no sound and say nothing at certain hours'));
    await press(button('Save'));
    expect(document.activeElement).toBe(input('Quiet from'));
    const group = input('Quiet from')?.closest('section');
    expect(words(group?.querySelector('[role="alert"]'))).toBe(words_);
    expect(dialog()?.querySelectorAll('[role="alert"]')).toHaveLength(1);
    await put(input('Quiet from'), '21:00');
    expect(text()).not.toContain(words_);
    expect(closed).not.toHaveBeenCalled();
  });

  it('quiet hours without a day go to the days, and a night says when it ends', async () => {
    await show(builtin());
    await press(box('Make no sound and say nothing at certain hours'));
    expect(text()).toContain('ticked on Friday, it is quiet until 07:00 on Saturday');
    // A critical alert is not silenced by whoever only wanted a quiet night.
    const keep = 'Critical alerts sound and speak all the same';
    expect(box(keep)?.checked).toBe(true);
    await press(box(keep));
    expect(text()).toContain('Without it a critical alert makes no sound on any screen at these hours.');
    await press(box(keep));
    expect(text()).not.toContain('Without it a critical alert');
    for (const day of ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']) await press(box(day));
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toEqual([]);
    expect(text()).toContain('Tick at least one day.');
    expect(document.activeElement).toBe(box('Monday'));
    await press(box('Friday'));
    await press(button('Save'));
    expect(engine.asked('notify.channels.save')).toMatchObject([
      { screen: { quiet: { from: '22:00', to: '07:00', days: ['fri'], keep: 'critical' } } },
    ]);
  });

  it('of two times the one that is missing is marked, before any day is', async () => {
    await show(builtin());
    await press(box('Make no sound and say nothing at certain hours'));
    for (const day of ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']) await press(box(day));
    await put(input('Quiet to'), '');
    await press(button('Save'));
    expect(text()).toContain('Give both a start and an end.');
    expect(document.activeElement).toBe(input('Quiet to'));
    expect(input('Quiet from')?.getAttribute('aria-invalid')).toBeNull();
    expect(box('Monday')?.getAttribute('aria-invalid')).toBeNull();
    await put(input('Quiet to'), '22:00');
    expect(text()).toContain('The start and the end have to differ.');
    expect(input('Quiet from')?.getAttribute('aria-invalid')).toBe('true');
    expect(input('Quiet to')?.getAttribute('aria-invalid')).toBe('true');
  });

  it('one that somebody deleted meanwhile is said to be gone by its name', async () => {
    engine.answers['notify.channels.save'] = new RpcError('not_found', 'channel `h4bsq` was not found');
    await show(builtin());
    await press(button('Save'));
    expect(words(dialog()?.querySelector('[role="alert"]'))).toMatch(/^Nocturne screens was deleted while you had it open/);
  });

  it('a dozen choices are not thrown away by a slip on Escape', async () => {
    await show(builtin());
    await press(box('Include the device’s name'));
    await key('Escape');
    expect(closed).not.toHaveBeenCalled();
    await press(button('Go on editing'));
    expect(box('Include the device’s name')?.checked).toBe(true);
    await key('Escape');
    await press(button('Close without saving'));
    expect(closed).toHaveBeenCalledOnce();
  });

  it('closes at once when nothing was changed', async () => {
    await show(builtin());
    await key('Escape');
    expect(closed).toHaveBeenCalledOnce();
  });

  it('says what waits when only the locked vault is in the way, and asks for the password from there', async () => {
    useVaultGate.setState({ carriedOn: 1 });
    await show(row({ locked: true, held: 2 }));
    expect(statuses().some((text) => text.startsWith(waitsForVault({ held: 2 })))).toBe(true);
    await press(button('Unlock the vault…'));
    expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
  });

  it('names what has to be changed, and not the vault, when unlocking would not help', async () => {
    await show(row({ refused: URL_IN_CLEAR, locked: true }));
    expect(statuses()).toEqual([`Nothing is sent to this channel as it is saved: ${URL_IN_CLEAR}.`]);
  });
});
