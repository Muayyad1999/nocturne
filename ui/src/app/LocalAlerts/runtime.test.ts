/**
 * A running screen, end to end but for the browser: what is heard is what the
 * oscillators were asked to play, what is seen is the strip's lines. First
 * what people ask of it — quiet, silence, an answer — and then what goes
 * wrong around it: a browser that keeps nothing, timers that run once a
 * minute, an engine that does not answer, a clock that is wrong.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Alert, ScreenSettings, Severity } from '@/api/types/monitor';
import { createElection } from './election';
import { fakeLocks, fakeStorage, fullStorage } from './fakes.fixture';
import { SETTLE_MS } from './gate';
import { firing, quietAroundT0, screenChannel, screenHarness, T0, type Harness } from './harness.fixture';
import { HEARD_KEY, SILENCED_KEY } from './memory';
import { agoText, GATHER_MS, LOOKED_AT_ONCE, RETRY_MIN_MS } from './runtime';

const MINUTE = 60_000;
const SPEAKS = [screenChannel('builtin.screens', {}, { speak: true })];

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

async function started(screen: Harness): Promise<Harness> {
  screen.start();
  await pass(0);
  return screen;
}

/** Notes whose sound was cut before its own end. */
const cut = (screen: Harness) => screen.audio.notes.filter((note) => note.until < note.at + 0.2499);

describe('quiet hours, mute and silence here', () => {
  it("the channel's quiet hours keep every alert on the strip and hold back its sound and its line, but critical when asked", async () => {
    const quiet = await started(screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak: true, quiet: quietAroundT0('none') })] }));
    const critical = firing({ severity: 'critical' });
    const high = firing({ severity: 'high' });
    quiet.announce(critical);
    quiet.announce(high);
    await pass(5_000);
    expect(quiet.frequencies()).toEqual([]);
    expect(quiet.speech.lines).toEqual([]);
    expect(quiet.lines().map((line) => [line.key, line.status])).toEqual([
      [critical.id, 'Quiet hours'],
      [high.id, 'Quiet hours'],
    ]);

    const kept = await started(screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak: true, quiet: quietAroundT0('critical') })] }));
    kept.announce(high);
    await pass(5_000);
    expect(kept.frequencies()).toEqual([]);
    kept.announce(critical);
    await pass(2_000);
    expect(kept.sirens()).toBe(1);
    await pass(2_500);
    expect(kept.speech.lines).toEqual(['Critical alert: Device down.']);

    // Half an hour on, the quiet period is over and the next slot sounds.
    await pass(30 * MINUTE);
    const later = firing({ severity: 'high' });
    quiet.announce(later);
    await pass(2_000);
    expect(quiet.frequencies()).toEqual([880, 880, 880]);
  });

  it("the end of an alert is shown, and heard with the channel's sound for it: not in its quiet hours, and not at all with none", async () => {
    const ended = async (severity: Severity, settings: Partial<ScreenSettings>) => {
      const screen = await started(screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak: true, ...settings })] }));
      screen.change(firing({ severity, state: 'resolved', resolved_at: Date.now() }), 'resolved');
      await pass(4_000);
      expect(screen.lines()).toMatchObject([{ kind: 'resolved', status: 'Resolved' }]);
      return [screen.frequencies(), screen.speech.lines];
    };
    const heard = [[1318.51, 1046.5], ['Resolved: Device down.']];
    const nothing = [[], []];
    expect(await ended('high', {})).toEqual(heard);
    expect(await ended('critical', { quiet: quietAroundT0('none') })).toEqual(nothing);
    expect(await ended('high', { quiet: quietAroundT0('critical') })).toEqual(nothing);
    // Kept for critical alerts, quiet hours let one wake somebody: once, and not again to say that it is over.
    expect(await ended('critical', { quiet: quietAroundT0('critical') })).toEqual(nothing);
    expect(await ended('critical', { resolved: 'none' })).toEqual(nothing);
  });

  it('the end of an alert that somebody acknowledged is told like any other', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
    expect(screen.lines()).toEqual([]);
    await pass(MINUTE);
    screen.change({ ...alert, state: 'resolved', acked_at: Date.now(), resolved_at: Date.now() }, 'resolved');
    expect(screen.lines()).toMatchObject([{ key: `resolved:${alert.id}`, status: 'Resolved' }]);
    await pass(3_000);
    expect(screen.frequencies().slice(-2)).toEqual([1318.51, 1046.5]);
  });

  it('a muted screen goes on showing, and sounds again from the first slot after the mute', async () => {
    const screen = await started(screenHarness({ desktop: true, prefs: { muted_until: T0 + 90_000 } }));
    const alert = firing();
    screen.announce(alert);
    await pass(61_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.status(alert.id)).toBe('Muted on this screen');
    expect(screen.bells.map((rang) => rang.id)).toEqual([alert.id]);
    // The mute ends in the middle of slot 1, which has passed; slot 2 sounds.
    await pass(30_000);
    expect(screen.sirens()).toBe(0);
    expect(screen.status(alert.id)).toBe(`Announced at ${localTime(T0)}, made no sound here`);
    await pass(32_000);
    expect(screen.sirens()).toBe(1);
  });

  it('a mute taken back before the burst has come costs no sound', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    screen.announce(firing());
    await pass(500);
    screen.setPrefs({ muted_until: 'manual' });
    await pass(500);
    screen.setPrefs({ muted_until: null });
    await pass(1_500);
    expect(screen.sirens()).toBe(1);
  });

  it('muting cuts the siren that is playing and the line that waits for its end, or is being said', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    screen.announce(firing());
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    expect(cut(screen)).toEqual([]);
    screen.setPrefs({ muted_until: 'manual' });
    expect(cut(screen).length).toBeGreaterThan(0);
    await pass(5_000);
    expect(screen.speech.lines).toEqual([]);

    screen.setPrefs({ muted_until: null });
    screen.announce(firing());
    await pass(4_500);
    expect([screen.speech.lines.length, screen.speech.cancelled]).toEqual([1, 0]);
    screen.setPrefs({ muted_until: 'manual' });
    expect(screen.speech.cancelled).toBe(1);
  });

  it("with this screen's sound off, or a channel that has none for the severity, nothing plays and the strip says why", async () => {
    const off = await started(screenHarness({ desktop: true, prefs: { sound: false } }));
    const alert = firing();
    off.announce(alert);
    await pass(3_000);
    expect(off.frequencies()).toEqual([]);
    expect(off.status(alert.id)).toBe('Sound is off on this screen');

    const silent = await started(
      screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak: true, sounds: { critical: 'siren', high: 'none', medium: 'none', low: 'none', info: 'none' } })] }),
    );
    const high = firing({ severity: 'high' });
    silent.announce(high);
    await pass(3_000);
    expect(silent.frequencies()).toEqual([]);
    expect(silent.speech.lines).toEqual([]);
    expect(silent.status(high.id)).toBe('Nocturne screens makes no sound for high alerts');
  });

  it('a volume of 0 is silence, and is said to be', async () => {
    const screen = await started(screenHarness({ desktop: true, prefs: { volume: 0 } }));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.status(alert.id)).toBe('The volume is 0 on this screen');
    screen.setPrefs({ volume: 30 });
    await pass(MINUTE);
    expect(screen.sirens()).toBe(1);
    expect(screen.audio.volume()).toBeCloseTo(0.09);
    // Heard while the slider moves, not only from the next sound on.
    screen.setPrefs({ volume: 60 });
    expect(screen.audio.volume()).toBeCloseTo(0.36);
  });

  it('speech turned off on this screen leaves the sound', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    screen.announce(firing());
    await pass(4_500);
    expect(screen.speech.lines).toHaveLength(1);
    // The volume moved in the middle of the line leaves it alone.
    screen.setPrefs({ volume: 60 });
    expect(screen.speech.cancelled).toBe(0);
    screen.setPrefs({ speech: false });
    expect(screen.speech.cancelled).toBe(1);
    screen.announce(firing());
    await pass(5_000);
    expect(screen.sirens()).toBe(2);
    expect(screen.speech.lines).toHaveLength(1);

    // Turned off while the line waits for the siren: the siren goes on to its end.
    screen.setPrefs({ speech: true });
    screen.announce(firing());
    await pass(2_500);
    expect(screen.sirens()).toBe(3);
    screen.setPrefs({ speech: false });
    await pass(5_000);
    expect(cut(screen)).toEqual([]);
    expect(screen.speech.lines).toHaveLength(1);
  });

  it('silence here stops one alert on this screen, dismiss here takes it off the strip, and neither outlives it', async () => {
    const storage = fakeStorage();
    const screen = await started(screenHarness({ desktop: true, storage }));
    const silenced = firing();
    const other = firing();
    screen.announce(silenced);
    await pass(3_000);
    expect(screen.sirens()).toBe(1);

    screen.runtime.silence(silenced.id);
    expect(screen.lines()).toMatchObject([{ key: silenced.id, status: 'Silenced here', silenced: true }]);
    await pass(2 * MINUTE);
    expect(screen.sirens()).toBe(1);
    // Only that one: another alert still rings.
    screen.announce(other);
    await pass(3_000);
    expect(screen.sirens()).toBe(2);

    screen.runtime.dismiss(silenced.id);
    expect(screen.lines().map((line) => line.key)).toEqual([other.id]);
    expect(screen.store.getState().ringing).toBe(1);

    // A reload keeps both choices; nothing was sent to the engine.
    const reloaded = await started(screenHarness({ desktop: true, storage, firing: [silenced, other] }));
    expect(reloaded.lines().map((line) => line.key)).toEqual([other.id]);
    expect(screen.calls.map((call) => call.method)).toEqual(['alerts.list']);

    // Its end is not shown here either, and is not remembered for ever.
    const count = screen.frequencies().length;
    screen.change({ ...silenced, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    await pass(3_000);
    expect(screen.lines().map((line) => line.key)).toEqual([other.id]);
    expect(screen.frequencies().slice(count).filter((frequency) => frequency > 1000)).toEqual([]);
    screen.runtime.silence(other.id);
    expect(JSON.parse(storage.getItem(SILENCED_KEY) ?? '{}')).toEqual({ [other.id]: 'silenced' });
  });

  it('silence here cuts the siren and the line in the middle, unless another alert of the same burst still rings', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    const [one, two] = [firing(), firing()];
    for (const alert of [one, two]) screen.announce(alert);
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    screen.runtime.silence(one.id);
    expect(cut(screen)).toEqual([]);
    screen.runtime.silence(two.id);
    expect(cut(screen).length).toBeGreaterThan(0);
    await pass(5_000);
    expect(screen.speech.lines).toEqual([]);

    const [three, four] = [firing(), firing()];
    for (const alert of [three, four]) screen.announce(alert);
    await pass(4_500);
    expect(screen.speech.lines).toHaveLength(1);
    screen.runtime.silence(three.id);
    expect(screen.speech.cancelled).toBe(0);
    screen.runtime.silence(four.id);
    expect(screen.speech.cancelled).toBe(1);
  });

  it('the end of an alert silenced here is shown, and not heard', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS }));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    screen.runtime.silence(alert.id);
    const [notes, lines] = [screen.frequencies().length, screen.speech.lines.length];
    screen.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    expect(screen.lines()).toMatchObject([{ kind: 'resolved', status: 'Resolved' }]);
    await pass(3_000);
    expect(screen.frequencies()).toHaveLength(notes);
    expect(screen.speech.lines).toHaveLength(lines);
  });
});

function localTime(at: number): string {
  const date = new Date(at);
  return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;
}

describe('an answer', () => {
  it('stops the siren and the line in the middle, unless another alert of the same burst still rings', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    const answer = (alert: Alert) => screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
    const [one, two] = [firing(), firing()];
    for (const alert of [one, two]) screen.announce(alert);
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    answer(one);
    expect(cut(screen)).toEqual([]);
    answer(two);
    expect(cut(screen).length).toBeGreaterThan(0);
    expect(screen.lines()).toEqual([]);
    // The line that waited for the siren's end is for nobody any more.
    await pass(5_000);
    expect(screen.speech.lines).toEqual([]);

    const [three, four] = [firing(), firing()];
    for (const alert of [three, four]) screen.announce(alert);
    await pass(4_500);
    expect(screen.speech.lines).toHaveLength(1);
    answer(three);
    expect(screen.speech.cancelled).toBe(0);
    answer(four);
    expect(screen.speech.cancelled).toBe(1);
  });

  it('this screen has given stops it at once, though the event stream is down and says nothing of it', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const [mine, other] = [firing(), firing({ severity: 'high' })];
    for (const alert of [mine, other]) screen.announce(alert);
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    screen.runtime.acknowledged(mine.id);
    expect(screen.lines().map((line) => line.key)).toEqual([other.id]);
    await pass(3 * MINUTE);
    expect(screen.sirens()).toBe(1);
    // A change stored before the answer and heard after it does not set it ringing again.
    screen.change({ ...mine, count: 2 });
    expect(screen.lines().map((line) => line.key)).toEqual([other.id]);
    // Somebody else's, which the engine has told of by refusing ours: what it says is firing counts.
    screen.setList([]);
    screen.runtime.readAgain();
    await pass(0);
    expect(screen.lines()).toEqual([]);
  });

  it('stops the siren also when something nobody can answer came in the same moment, whose words are said to the end', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    const over = firing({ rule_name: 'High CPU' });
    const alert = firing();
    screen.change({ ...over, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    screen.announce(alert);
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    expect(screen.speech.lines).toEqual([]);
    screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
    expect(cut(screen).length).toBeGreaterThan(0);
    // The siren is over, so the line need not wait for what would have been its end.
    await pass(0);
    expect(screen.speech.lines).toEqual(['Resolved: High CPU. Critical alert: Device down.']);
    expect(screen.speech.cancelled).toBe(0);
  });

  it("cuts the alert's own line, though the repeat of another shared its sound", async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    const older = firing();
    screen.announce(older);
    // Its line is over, and its next slot falls into the burst of the newer one.
    await pass(59_000);
    const newer = firing({ rule_name: 'High CPU' });
    screen.announce(newer);
    await pass(4_500);
    expect(screen.sirens()).toBe(2);
    expect(screen.speech.lines.at(-1)).toBe('Critical alert: High CPU.');
    const cancelled = screen.speech.cancelled;
    screen.change({ ...newer, state: 'acknowledged', acked_at: Date.now() });
    expect(screen.speech.cancelled).toBe(cancelled + 1);
    expect(cut(screen)).toEqual([]);
  });

  it('given in the two seconds before the sound, in whatever way, means that there is none', async () => {
    const ways: Record<string, (screen: Harness, alert: Alert) => void> = {
      acknowledged: (screen, alert) => screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() }),
      'over, and announced as over by nobody': (screen, alert) => screen.change({ ...alert, state: 'resolved', resolved_at: Date.now() }),
      snoozed: (screen, alert) => screen.change({ ...alert, snoozed_until: Date.now() + 60 * MINUTE }),
      'silenced here': (screen, alert) => screen.runtime.silence(alert.id),
      'the screen muted': (screen) => screen.setPrefs({ muted_until: 'manual' }),
      'the channel switched off': (screen) => screen.setChannels([screenChannel('builtin.screens', { enabled: false })]),
    };
    for (const [way, answer] of Object.entries(ways)) {
      for (const desktop of [true, false]) {
        const screen = await started(screenHarness({ desktop, channels: SPEAKS }));
        const alert = firing();
        screen.announce(alert);
        // In a browser its sound waited for this click, which came as soon as the alert did.
        if (!desktop) screen.click();
        await pass(1_000);
        answer(screen, alert);
        await pass(3_000);
        expect([way, desktop, screen.frequencies(), screen.speech.lines]).toEqual([way, desktop, [], []]);
      }
    }
    // What nobody can answer, a test and the end of an alert, a mute stops all the same.
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS }));
    screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    screen.change(firing({ state: 'resolved', resolved_at: T0 }), 'resolved');
    await pass(1_000);
    screen.setPrefs({ muted_until: 'manual' });
    await pass(3_000);
    expect([screen.frequencies(), screen.speech.lines]).toEqual([[], []]);
  });

  it('given while this screen was cut off stops the sound as soon as the screen hears of it', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    screen.announce(firing());
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    screen.setList([]);
    screen.reconnect();
    await pass(0);
    expect(cut(screen).length).toBeGreaterThan(0);
  });

  it('takes the alert out of what this screen remembers, so that a wall does not carry a year of them', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const heard = () => Object.keys(JSON.parse(screen.storage.getItem(HEARD_KEY) ?? '{}'));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    expect(heard()).toEqual([alert.id]);
    screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
    const next = firing();
    screen.announce(next);
    await pass(3_000);
    expect(heard()).toEqual([next.id]);
  });

  it('is not undone by an older change that arrives after it', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    screen.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
    // A sighting the engine stored just before the acknowledgement, published just after it.
    screen.change({ ...alert, count: 2 });
    expect(screen.lines()).toEqual([]);
    await pass(2 * MINUTE);
    expect(screen.sirens()).toBe(1);
    // Nor by a list read before it.
    screen.setList([alert]);
    screen.reconnect();
    await pass(MINUTE);
    expect(screen.lines()).toEqual([]);
    expect(screen.sirens()).toBe(1);
  });
});

describe('what is said aloud', () => {
  it('is what a channel that speaks announces, once: its notice, its end, its test, and never a repeat', async () => {
    const said = async (speak: boolean) => {
      const screen = await started(screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak })] }));
      const alert = firing();
      screen.announce(alert);
      await pass(2.5 * MINUTE);
      screen.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved');
      await pass(3_000);
      expect(screen.sirens()).toBe(3);
      expect(screen.frequencies().slice(-2)).toEqual([1318.51, 1046.5]);
      screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
      await pass(4_500);
      expect(screen.sirens()).toBe(4);
      return screen.speech.lines;
    };
    expect(await said(false)).toEqual([]);
    expect(await said(true)).toEqual([
      'Critical alert: Device down.',
      'Resolved: Device down.',
      'This is a test of the screen channel Nocturne screens. No device is in trouble.',
    ]);
  });
});

describe('an alert that is seen again', () => {
  it('goes on as it was: what sounds is not cut, and what waits for a click is still owed', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(2_100);
    expect(screen.sirens()).toBe(1);
    screen.change({ ...alert, count: 2 });
    expect(cut(screen)).toEqual([]);
    expect(screen.speech.cancelled).toBe(0);

    const waiting = await started(screenHarness());
    const early = firing({ severity: 'high' });
    waiting.announce(early);
    await pass(5 * MINUTE);
    waiting.change({ ...early, count: 2 });
    expect(waiting.lines()).toMatchObject([{ heldBack: true }]);
    waiting.click();
    await pass(0);
    expect(waiting.frequencies()).toEqual([880, 880, 880]);
  });
});

describe('an alert that grows worse', () => {
  it('while its burst gathers is heard and said as what it has become', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS }));
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    await pass(1_000);
    screen.change({ ...alert, severity: 'critical', count: 2 });
    await pass(1_500);
    expect(screen.sirens()).toBe(1);
    expect(screen.frequencies()).not.toContain(880);
    await pass(2_500);
    expect(screen.speech.lines).toEqual(['Critical alert: Device down.']);
  });

  it('is on the strip as it is now, also while what this screen does about it stays the same', async () => {
    const screen = await started(screenHarness({ desktop: true, prefs: { muted_until: 'manual' } }));
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    const worse = { ...alert, severity: 'critical' as const, title: 'SW1 and what is behind it are not answering', count: 2 };
    screen.change(worse);
    expect(screen.lines()).toMatchObject([{ status: 'Muted on this screen', alert: worse }]);
    // Nothing changes: nothing is drawn again, every second.
    const { lines } = screen.store.getState();
    await pass(5_000);
    expect(screen.store.getState().lines).toBe(lines);
  });
});

describe("the strip's lines", () => {
  it('what rings comes before what has resolved, whatever their severities, and what was announced last before what started last', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const critical = firing({ severity: 'critical' });
    const high = firing({ severity: 'high' });
    // Its rule waits ten minutes before it says anything.
    const newerHigh = firing({ severity: 'high', notified_at: T0 + 1, started_at: T0 - 10 * MINUTE });
    for (const alert of [critical, high, newerHigh]) screen.announce(alert);
    expect(screen.lines().map((line) => line.key)).toEqual([critical.id, newerHigh.id, high.id]);
    screen.change({ ...critical, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    expect(screen.lines().map((line) => line.key)).toEqual([newerHigh.id, high.id, `resolved:${critical.id}`]);
    expect(screen.store.getState().ringing).toBe(2);
    await pass(11_000);
    expect(screen.lines().map((line) => line.key)).toEqual([newerHigh.id, high.id]);
  });

  it('a screen is said to have been closed only when it was', async () => {
    const yesterday = firing({ severity: 'high', notified_at: T0 - 26 * 60 * MINUTE });
    const storage = fakeStorage();
    const screen = await started(screenHarness({ desktop: true, storage, firing: [yesterday], prefs: { muted_until: T0 + 10_000 } }));
    const muted = firing({ severity: 'high' });
    screen.announce(muted);
    // On its way for minutes, over a line that is worse than slow: too late to ring, but heard of here.
    const slow = firing({ severity: 'high', notified_at: T0 - 5 * MINUTE });
    screen.announce(slow);
    await pass(20_000);
    // Seen again, which is not announced again.
    screen.change({ ...yesterday, count: 40 });
    const date = new Date(T0 - 26 * 60 * MINUTE);
    const day = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
    expect(screen.status(yesterday.id)).toBe(`Announced at ${localTime(T0 - 26 * 60 * MINUTE)} on ${day} while this screen was closed`);
    expect(screen.status(muted.id)).toBe(`Announced at ${localTime(T0)}, made no sound here`);
    expect(screen.status(slow.id)).toBe(`Announced at ${localTime(T0 - 5 * MINUTE)}, made no sound here`);
    // Loaded again, the page still knows that it was open, and muted, when the one was announced.
    screen.runtime.dispose();
    const again = await started(screenHarness({ desktop: true, storage, firing: [yesterday, muted] }));
    expect(again.status(yesterday.id)).toContain('while this screen was closed');
    expect(again.status(muted.id)).toBe(`Announced at ${localTime(T0)}, made no sound here`);
  });

  it('how long ago it rang is said in the largest unit that fits', () => {
    const [second, hour] = [1_000, 60 * MINUTE];
    expect([-5 * second, 0, 59 * second, MINUTE, 59.9 * MINUTE, hour, 47.9 * hour, 48 * hour, 80 * hour].map(agoText)).toEqual([
      'just now',
      'just now',
      'just now',
      '1 min ago',
      '59 min ago',
      '1 h ago',
      '47 h ago',
      '2 d ago',
      '3 d ago',
    ]);
  });

  it('up to three new lines are read to a screen reader one after the other, and more are counted', async () => {
    const few = await started(
      screenHarness({
        desktop: true,
        firing: [
          firing({ severity: 'medium', title: 'The fuel is low', device: null }),
          firing({ severity: 'high', title: 'The uplink is down', device: 'AS1', lab: true }),
          firing({ title: 'The core is not answering', device: 'CORE-SW1' }),
        ],
      }),
    );
    expect(few.store.getState().announcement?.text).toBe(
      'Critical alert: The core is not answering, CORE-SW1. High alert: The uplink is down, AS1 (lab). Medium alert: The fuel is low',
    );

    // All at once, when this screen learns which channels there are.
    const many = screenHarness({ desktop: true });
    many.startWithoutChannels();
    for (const title of ['The core', 'A server', 'A door']) many.announce(firing({ title: `${title} is not answering`, device: null }));
    for (let count = 0; count < 4; count += 1) many.change(firing({ state: 'resolved', resolved_at: T0 }), 'resolved');
    many.setChannels([screenChannel('builtin.screens')]);
    expect(many.store.getState().announcement?.text).toBe('Critical alert: The core is not answering. 2 more need attention. 4 more resolved');
  });

  it('a line that is there for ten seconds goes too when the clock is set back an hour meanwhile', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    screen.change(firing({ state: 'resolved', resolved_at: T0 }), 'resolved');
    expect(screen.lines()).toHaveLength(1);
    screen.setSkew(-60 * MINUTE);
    await pass(1_000);
    expect(screen.lines()).toEqual([]);
  });

  it('many new alerts are announced to a screen reader as the first and how many more', async () => {
    const many = Array.from({ length: 40 }, (_, index) => firing({ severity: 'high', title: `Uplink ${index} is down`, device: `AS${index}` }));
    const worst = firing({ severity: 'critical', title: 'Core is not answering', device: 'CORE-SW1' });
    const screen = await started(screenHarness({ desktop: true, firing: [...many, worst] }));
    expect(screen.store.getState().announcement).toMatchObject({
      text: 'Critical alert: Core is not answering, CORE-SW1. 40 more need attention',
      assertive: true,
    });
    // Nothing is announced twice.
    const { id } = screen.store.getState().announcement!;
    await pass(70_000);
    expect(screen.store.getState().announcement?.id).toBe(id);
    screen.change({ ...worst, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    expect(screen.store.getState().announcement).toMatchObject({ text: 'Resolved: Core is not answering, CORE-SW1', assertive: false });
  });
});

describe('the bell', () => {
  it('has one line for each alert that rang here, also for one first heard after a reload', async () => {
    const ringing = firing({ notified_at: T0 - 2.5 * MINUTE });
    const over = firing({ severity: 'high', notified_at: T0 - 5 * MINUTE });
    const screen = await started(screenHarness({ desktop: true, firing: [ringing, over] }));
    expect(screen.bells).toEqual([]);
    await pass(3_000);
    // It sounds, so a person coming back finds it in the bell; the one that made no sound since is not in it.
    expect(screen.bells.map((alert) => alert.id)).toEqual([ringing.id]);
    await pass(3 * MINUTE);
    expect(screen.sirens()).toBeGreaterThan(2);
    const announced = firing();
    screen.announce(announced);
    screen.change({ ...announced, count: 2 });
    await pass(3_000);
    expect(screen.bells.map((alert) => alert.id)).toEqual([ringing.id, announced.id]);
  });
});

describe('a test of a channel', () => {
  const tested = { channel_id: 'builtin.screens', name: 'Nocturne screens' };

  it('says why this screen makes no sound for it, and plays it once it may', async () => {
    const screen = await started(screenHarness());
    screen.emit('notify.screen_tested', tested);
    await pass(3_000);
    expect(screen.lines()).toMatchObject([
      { kind: 'test', status: 'Test of Nocturne screens — no device is in trouble', silence: 'No sound yet: this browser plays sound only after you click on the page.', heldBack: true },
    ]);
    expect(screen.store.getState().announcement).toMatchObject({ text: 'Test of Nocturne screens — no device is in trouble', assertive: false });
    expect(screen.frequencies()).toEqual([]);
    screen.click();
    await pass(0);
    expect(screen.sirens()).toBe(1);
    expect(screen.lines()).toMatchObject([{ kind: 'test', silence: null, heldBack: false }]);
    await pass(3_000);
    expect(screen.sirens()).toBe(1);
    // Played already, whatever the browser does with the page's audio now.
    screen.audio.made[0]?.suspendByBrowser();
    expect(screen.lines()).toMatchObject([{ kind: 'test', silence: null, heldBack: false }]);
    screen.click();
    await pass(3_000);
    expect(screen.sirens()).toBe(1);

    screen.setPrefs({ muted_until: 'manual' });
    screen.emit('notify.screen_tested', tested);
    await pass(3_000);
    expect(screen.lines()).toMatchObject([{ kind: 'test', silence: 'Muted on this screen', heldBack: false }]);
    expect(screen.sirens()).toBe(1);
    screen.runtime.dismissTest();
    expect(screen.lines()).toEqual([]);

    // A click in the moment it appears: the strip has named it before its first tone, as it does an alert.
    const quick = await started(screenHarness());
    quick.emit('notify.screen_tested', tested);
    quick.click();
    await pass(400);
    expect(quick.sirens()).toBe(0);
    await pass(2_000);
    expect(quick.sirens()).toBe(1);

    // What no click and no choice on this screen can change comes first.
    const silent = [screenChannel('builtin.screens', {}, { sounds: { critical: 'none', high: 'none', medium: 'none', low: 'none', info: 'none' } })];
    for (const [options, silence] of [
      [{ noAudio: true, prefs: { sound: false } }, 'No sound in this browser'],
      [{ channels: silent, prefs: { sound: false } }, 'Sound is off on this screen'],
      [{ channels: silent }, 'Nocturne screens has no sound for any severity'],
    ] as const) {
      const other = await started(screenHarness(options));
      other.emit('notify.screen_tested', tested);
      expect(other.lines()).toMatchObject([{ kind: 'test', silence, heldBack: false }]);
    }
  });

  it('waits for no click once there was one, though another tab was clicked after it and plays', async () => {
    const screen = await started(screenHarness());
    screen.emit('notify.screen_tested', tested);
    expect(screen.lines()).toMatchObject([{ kind: 'test', heldBack: true }]);
    vi.spyOn(screen.election, 'isSpeaker').mockReturnValue(false);
    screen.click();
    await pass(0);
    expect(screen.lines()).toMatchObject([{ kind: 'test', silence: null, heldBack: false }]);
  });

  it('is heard once when the click that turns sound on comes while its burst gathers', async () => {
    const screen = await started(screenHarness());
    screen.emit('notify.screen_tested', tested);
    expect(screen.lines()).toMatchObject([{ kind: 'test', heldBack: true }]);
    await pass(1_000);
    screen.click();
    await pass(4_000);
    expect(screen.sirens()).toBe(1);
  });

  it('asked for twice in a row is one sound, and is said once', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS }));
    screen.emit('notify.screen_tested', tested);
    await pass(500);
    screen.emit('notify.screen_tested', tested);
    await pass(4_500);
    expect([screen.sirens(), screen.speech.lines.length]).toEqual([1, 1]);
    screen.emit('notify.screen_tested', tested);
    await pass(4_500);
    expect([screen.sirens(), screen.speech.lines.length]).toEqual([2, 2]);
    // It is about no alert, and nothing remembers that one was heard.
    expect(screen.storage.getItem(HEARD_KEY)).toBeNull();
  });

  it('of a channel made a moment ago waits for the channel list', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    screen.emit('notify.screen_tested', { channel_id: 'night', name: 'Night shift' });
    expect(screen.lines()).toEqual([]);
    expect(screen.refreshes).toBe(1);
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night', { name: 'Night shift' }, { sounds: { critical: 'double', high: 'none', medium: 'none', low: 'none', info: 'none' } })]);
    expect(screen.lines()).toMatchObject([{ kind: 'test', status: 'Test of Night shift — no device is in trouble' }]);
    await pass(2_000);
    expect(screen.frequencies()).toEqual([660, 660]);
  });
});

describe('sound that waited', () => {
  it('for a click comes once, however long ago the notice was, if the alert still rings', async () => {
    const screen = await started(screenHarness({ channels: SPEAKS }));
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    await pass(5 * MINUTE);
    expect(screen.frequencies()).toEqual([]);
    screen.click();
    await pass(0);
    expect(screen.frequencies()).toEqual([880, 880, 880]);
    expect(screen.status(alert.id)).toBe('Rang here · just now');
    // It is the first this room hears of it.
    await pass(1_000);
    expect(screen.speech.lines).toEqual(['High alert: Device down.']);
    await pass(5 * MINUTE);
    expect(screen.frequencies()).toHaveLength(3);
  });

  it('and repeats goes on at its next slot', async () => {
    const screen = await started(screenHarness());
    screen.announce(firing());
    await pass(2.5 * MINUTE);
    screen.click();
    await pass(0);
    expect(screen.sirens()).toBe(1);
    await pass(29_000);
    expect(screen.sirens()).toBe(1);
    await pass(4_000);
    expect(screen.sirens()).toBe(2);

    // Clicked just as a slot begins, it is that slot's sound too, and not one of two within two seconds.
    const late = await started(screenHarness());
    late.announce(firing({ notified_at: Date.now() - 500 }));
    await pass(MINUTE - 300);
    late.click();
    await pass(3_000);
    expect(late.sirens()).toBe(1);
  });

  it('for a click is not owed any more once the alert was snoozed: the end of the snooze brings back no old notice', async () => {
    const screen = await started(screenHarness({ channels: SPEAKS }));
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    await pass(5_000);
    screen.change({ ...alert, snoozed_until: Date.now() + MINUTE });
    await pass(2 * MINUTE);
    screen.click();
    await pass(3_000);
    expect(screen.status(alert.id)).toBeDefined();
    expect([screen.frequencies(), screen.speech.lines]).toEqual([[], []]);

    // Nor is that of a channel switched off since.
    const off = await started(screenHarness());
    off.announce(firing());
    off.setChannels([screenChannel('builtin.screens', { enabled: false })]);
    off.click();
    await pass(3_000);
    expect(off.frequencies()).toEqual([]);
  });

  it('because the browser took it away while a burst was gathering has not been heard, and comes at the next click', async () => {
    const screen = await started(screenHarness());
    screen.click();
    await pass(0);
    const alert = firing();
    screen.announce(alert);
    await pass(1_000);
    (screen.audio.made[0] as unknown as { suspendByBrowser(): void }).suspendByBrowser();
    await pass(2_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.lines()).toMatchObject([{ heldBack: true, status: 'No sound yet: this browser plays sound only after you click on the page.' }]);
    screen.click();
    await pass(0);
    expect(screen.sirens()).toBe(1);
  });

  it('and is a repeat is heard, and not said: the room has been told already', async () => {
    const screen = await started(screenHarness({ channels: SPEAKS }));
    screen.click();
    await pass(0);
    screen.announce(firing());
    await pass(10_000);
    expect([screen.sirens(), screen.speech.lines]).toEqual([1, ['Critical alert: Device down.']]);
    (screen.audio.made[0] as unknown as { suspendByBrowser(): void }).suspendByBrowser();
    await pass(1.5 * MINUTE);
    expect(screen.sirens()).toBe(1);
    screen.click();
    await pass(10_000);
    expect([screen.sirens(), screen.speech.lines]).toEqual([2, ['Critical alert: Device down.']]);
  });
});

describe('what goes wrong around it', () => {
  for (const [name, storage] of [
    ['refuses to keep anything', fullStorage()],
    ['offers no storage at all', null],
  ] as const) {
    it(`in a browser that ${name}, each slot still sounds once and silence here still holds`, async () => {
      const screen = await started(screenHarness({ desktop: true, storage }));
      const alert = firing();
      screen.announce(alert);
      await pass(50_000);
      expect(screen.sirens()).toBe(1);
      expect(screen.status(alert.id)).toBe('Rang here 1 of 10 times · just now');
      await pass(MINUTE);
      expect(screen.sirens()).toBe(2);
      screen.runtime.silence(alert.id);
      await pass(2 * MINUTE);
      expect(screen.sirens()).toBe(2);
      expect(screen.lines()).toMatchObject([{ silenced: true }]);
    });
  }

  // Alerts are not raised on the minute. The last two are why each slot is
  // looked at by its own age: it began a moment before the minute's one tick.
  for (const second of [17, 58.6, 59.9]) {
    it(`in a hidden tab whose timers run once a minute, every slot of an alert raised at second ${second} still sounds`, async () => {
      const screen = await started(screenHarness({ desktop: true }));
      await pass(second * 1_000);
      timersOnceAMinute();
      const alert = firing();
      screen.announce(alert);
      await pass(3_000);
      expect(screen.sirens()).toBe(1);
      // The minute after the notice's own, and each one after that.
      await pass(119_900 - 3_000 - second * 1_000);
      for (let ring = 2; ring <= 10; ring += 1) {
        expect(screen.sirens()).toBe(ring - 1);
        await pass(MINUTE);
        expect(screen.sirens()).toBe(ring);
      }
      await pass(5 * MINUTE);
      expect(screen.sirens()).toBe(10);
      expect(screen.status(alert.id)).toBe("Sound stopped after the channel's 10 rings; still firing, not acknowledged");
    });
  }

  it('in such a tab, a repeat that falls due while a notice gathers its burst joins it: one sound for both', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    timersOnceAMinute();
    await pass(59_800);
    screen.announce(firing());
    await pass(59_700);
    expect(screen.sirens()).toBe(1);
    screen.announce(firing());
    // The first one's slot 1 begins 0.3 s after that notice, and the minute's one tick comes 0.2 s later still.
    await pass(4_000);
    expect(screen.sirens()).toBe(2);
    expect(screen.lines().map((line) => line.status)).toEqual(['Rang here 1 of 10 times · just now', 'Rang here 2 of 10 times · just now']);
  });

  it('a list of alerts that cannot be read is asked for again until it can', async () => {
    const alert = firing({ notified_at: T0 - MINUTE });
    const screen = screenHarness({ desktop: true });
    screen.setList(null);
    await started(screen);
    expect(screen.calls).toHaveLength(1);
    // What events say in the meantime stands.
    const event = firing();
    screen.announce(event);
    expect(screen.lines().map((line) => line.key)).toEqual([event.id]);
    await pass(RETRY_MIN_MS);
    expect(screen.calls).toHaveLength(2);
    screen.setList([alert, event]);
    await pass(2 * RETRY_MIN_MS);
    expect(screen.calls).toHaveLength(3);
    expect(screen.lines().map((line) => line.key)).toEqual([event.id, alert.id]);
    // It answered: nothing is asked for any more.
    await pass(10 * MINUTE);
    expect(screen.calls).toHaveLength(3);
  });

  it('a list that cannot be read for long is asked for less and less often, once a minute at last', async () => {
    const screen = screenHarness({ desktop: true });
    screen.setList(null);
    await started(screen);
    const asked: number[] = [];
    for (let second = 1; second <= 300; second += 1) {
      const before = screen.calls.length;
      await pass(1_000);
      if (screen.calls.length > before) asked.push(second);
    }
    expect(asked).toEqual([2, 6, 14, 30, 62, 122, 182, 242]);
    // It answers, and the next time it does not it is asked again as soon as at first.
    screen.setList([]);
    await pass(MINUTE);
    screen.setList(null);
    screen.reconnect();
    await pass(0);
    const before = screen.calls.length;
    await pass(RETRY_MIN_MS);
    expect(screen.calls.length).toBe(before + 1);
  });

  it('of two answers on their way the one to the newer question counts, whichever comes first', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const [before, since] = [firing(), firing()];
    screen.setList([before], 5_000);
    screen.reconnect();
    screen.setList([since]);
    screen.reconnect();
    await pass(0);
    expect(screen.lines().map((line) => line.key)).toEqual([since.id]);
    await pass(10_000);
    expect(screen.lines().map((line) => line.key)).toEqual([since.id]);
  });

  it('a list that could not be read, and has been read since, is not asked for again', async () => {
    const screen = screenHarness({ desktop: true });
    screen.setList(null);
    await started(screen);
    screen.setList([]);
    screen.reconnect();
    await pass(MINUTE);
    expect(screen.calls).toHaveLength(2);
    // Refused only after the next question has gone out: that one's answer counts.
    screen.setList(null);
    screen.reconnect();
    screen.setList([]);
    screen.reconnect();
    await pass(MINUTE);
    expect(screen.calls).toHaveLength(4);
  });

  it('after a break in the connection, what was answered meanwhile is gone and what was announced meanwhile is there', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const answered = firing();
    screen.announce(answered);
    await pass(3_000);
    expect(screen.sirens()).toBe(1);

    // While the socket was down: that one was acknowledged, two others went out.
    const fresh = firing({ severity: 'high', notified_at: T0 + 30_000 });
    const old = firing({ severity: 'medium', notified_at: T0 - 10 * MINUTE });
    await pass(57_500);
    expect(screen.sirens()).toBe(1);
    screen.setList([fresh, old]);
    screen.reconnect();
    await pass(0);
    expect(screen.lines().map((line) => line.key)).toEqual([fresh.id, old.id]);
    expect(screen.status(old.id)).toBe(`Announced at ${localTime(T0 - 10 * MINUTE)} while this screen was closed`);
    await pass(5 * MINUTE);
    // Slot 1 of the acknowledged one was in the burst when the list came: it did not sound.
    expect(screen.sirens()).toBe(1);
    expect(screen.frequencies().filter((frequency) => frequency === 880)).toHaveLength(3);

    // One that sounds just then and still rings is not cut for it.
    const loud = firing();
    screen.announce(loud);
    await pass(2_100);
    expect(screen.sirens()).toBe(2);
    const ends = screen.audio.notes.map((note) => note.until);
    screen.setList([loud]);
    screen.reconnect();
    await pass(0);
    expect(screen.audio.notes.map((note) => note.until)).toEqual(ends);

    // The server says it dropped events: the same.
    screen.setList([]);
    screen.emit('events.lagged', { missed: 3 });
    await pass(0);
    expect(screen.lines()).toEqual([]);
  });

  it('what is remembered of alerts that ended while no screen was open goes when one opens', async () => {
    const storage = fakeStorage();
    const alert = firing();
    const heard = { of: T0, slot: 0, rang: 1, at: T0 };
    storage.setItem(HEARD_KEY, JSON.stringify({ [alert.id]: heard, ended: heard }));
    storage.setItem(SILENCED_KEY, JSON.stringify({ [alert.id]: 'silenced', ended: 'dismissed' }));
    await started(screenHarness({ desktop: true, storage, firing: [alert] }));
    expect(JSON.parse(storage.getItem(HEARD_KEY) ?? '{}')).toEqual({ [alert.id]: heard });
    expect(JSON.parse(storage.getItem(SILENCED_KEY) ?? '{}')).toEqual({ [alert.id]: 'silenced' });
  });

  it("a person's own sound is read as soon as sound runs, and again when another is chosen: before an alert needs it", async () => {
    const own_sound = { name: 'gong.ogg', bytes: 48_000, duration_ms: 900, severities: ['critical' as const] };
    const ownSound = vi.fn(async () => null as AudioBuffer | null);
    const screen = await started(screenHarness({ ownSound }));
    screen.click();
    await pass(0);
    screen.setPrefs({ volume: 40 });
    expect(ownSound).not.toHaveBeenCalled();
    screen.setPrefs({ own_sound });
    expect(ownSound).toHaveBeenCalledTimes(1);
    screen.setPrefs({ volume: 50 });
    expect(ownSound).toHaveBeenCalledTimes(1);

    // Chosen the day before: nothing to read it with until somebody has clicked.
    const next = await started(screenHarness({ ownSound, prefs: { own_sound } }));
    next.setPrefs({ own_sound: { ...own_sound, name: 'bell.ogg' } });
    expect(ownSound).toHaveBeenCalledTimes(1);
    // One that cannot be read is no reason for anything else to stop.
    ownSound.mockRejectedValueOnce(new Error('blocked'));
    next.click();
    await pass(0);
    expect(ownSound).toHaveBeenCalledTimes(2);
  });

  it("a clock minutes ahead until the first event does not use up an alert's slots", async () => {
    const alert = firing({ notified_at: T0 - 20_000 });
    const screen = await started(screenHarness({ desktop: true, skewMs: 5 * MINUTE, firing: [alert] }));
    await pass(2_000);
    // By its own clock this was slot 5.
    expect(screen.sirens()).toBe(1);
    expect(JSON.parse(screen.storage.getItem(HEARD_KEY) ?? '{}')[alert.id]).toMatchObject({ slot: 5 });
    screen.emit('devices.state', {});
    await pass(2 * MINUTE);
    // Slots 1 and 2, at their own moments.
    expect(screen.sirens()).toBe(3);
    expect(JSON.parse(screen.storage.getItem(HEARD_KEY) ?? '{}')[alert.id]).toMatchObject({ slot: 2 });
  });

  it('a tab that does not know engine time yet leaves alone what another tab recorded', async () => {
    const storage = fakeStorage();
    const alert = firing({ notified_at: T0 - 5 * MINUTE });
    storage.setItem(HEARD_KEY, JSON.stringify({ [alert.id]: { of: alert.notified_at, slot: 5, rang: 6, at: T0 } }));
    // This computer's clock is five minutes behind, and no event has said so yet: to this tab it is slot 0.
    const election = createElection({ desktop: false, locks: undefined, BroadcastChannel: undefined, id: 'b', now: () => Date.now() });
    await started(screenHarness({ desktop: true, storage, skewMs: -5 * MINUTE, firing: [alert], election }));
    await pass(3_000);
    expect(JSON.parse(storage.getItem(HEARD_KEY) ?? '{}')[alert.id]).toEqual({ of: alert.notified_at, slot: 5, rang: 6, at: T0 });
  });

  it('a clock an hour behind, until the first event tells it, does not take every open alert for a new one', async () => {
    const open = () => [firing({ notified_at: T0 - 50 * MINUTE }), firing({ notified_at: T0 - 20 * MINUTE, severity: 'high' })];
    const screen = await started(screenHarness({ desktop: true, skewMs: -60 * MINUTE, firing: open() }));
    await pass(5_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.lines()).toHaveLength(2);
    // Nor in a browser, where a click would bring out what had waited for it.
    const browser = await started(screenHarness({ skewMs: -60 * MINUTE, firing: open() }));
    await pass(1_000);
    browser.emit('monitor.polled', {});
    browser.click();
    await pass(5_000);
    expect(browser.frequencies()).toEqual([]);

    // One announced half a minute ago sounds as soon as the time is known, and one that comes as an event at once.
    const late = firing({ notified_at: Date.now() - 30_000 });
    const fresh = await started(screenHarness({ desktop: true, skewMs: -60 * MINUTE, firing: [late] }));
    await pass(1_000);
    fresh.emit('monitor.polled', {});
    // The next look, and a burst's two seconds.
    await pass(3_000);
    expect(fresh.sirens()).toBe(1);
    fresh.announce(firing({ severity: 'high' }));
    await pass(2_000);
    expect(fresh.frequencies().slice(-3)).toEqual([880, 880, 880]);
  });

  it('a clock set back an hour while an alert rings neither rings what is old nor the slot that has sounded', async () => {
    const ringing = firing({ notified_at: T0 - 10_000 });
    const old = firing({ notified_at: T0 - 50 * MINUTE });
    const screen = await started(screenHarness({ desktop: true, firing: [old, ringing] }));
    screen.emit('monitor.polled', {});
    await pass(MINUTE);
    expect(screen.sirens()).toBe(2);
    screen.setSkew(-60 * MINUTE);
    await pass(5_000);
    expect(screen.sirens()).toBe(2);
    expect(screen.status(ringing.id)).toMatch(/^Rang here 2 of 10 times/);
    screen.emit('monitor.polled', {});
    await pass(5_000);
    expect(screen.sirens()).toBe(2);
    // Slots 2 and 3 at their own moments.
    await pass(2 * MINUTE);
    expect(screen.sirens()).toBe(4);
  });

  it('a laptop that wakes asks what still rings before anything from before its sleep sounds again', async () => {
    const asleep = async (ms: number) => {
      vi.setSystemTime(Date.now() + ms);
      await pass(1_000);
    };
    const night = async () => {
      const screen = await started(screenHarness({ desktop: true }));
      const alert = firing();
      screen.announce(alert);
      await pass(5_000);
      expect(screen.sirens()).toBe(1);
      return { screen, alert };
    };
    // A colleague had acknowledged it meanwhile.
    const answered = await night();
    answered.screen.setList([], 3_000);
    await asleep(4 * MINUTE);
    await pass(10_000);
    expect(answered.screen.sirens()).toBe(1);
    expect(answered.screen.lines()).toEqual([]);

    // Also when the lid closed in the two seconds before the sound, and its slot is not over yet.
    const closed = await started(screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { repeat_every_s: 600 })] }));
    closed.announce(firing());
    await pass(1_500);
    closed.setList([], 5_000);
    vi.setSystemTime(Date.now() + 90_500);
    await pass(10_000);
    expect(closed.sirens()).toBe(0);

    // One announced as it wakes, before this screen has looked at anything, is not held up by the question.
    const waking = await night();
    waking.screen.setList([], 8_000);
    await pass(500);
    vi.setSystemTime(Date.now() + 4 * MINUTE);
    waking.screen.announce(firing({ severity: 'high' }));
    await pass(3_000);
    expect(waking.screen.sirens()).toBe(1);
    expect(waking.screen.frequencies().slice(-3)).toEqual([880, 880, 880]);

    // Nobody had: it goes on once that is known, whatever else has sounded meanwhile.
    const still = await night();
    still.screen.setList([still.alert], 3_000);
    await asleep(4 * MINUTE);
    still.screen.announce(firing({ severity: 'high' }));
    await pass(2_000);
    expect(still.screen.sirens()).toBe(1);
    expect(still.screen.frequencies().slice(-3)).toEqual([880, 880, 880]);
    await pass(3_500);
    expect(still.screen.sirens()).toBe(2);

    // The engine does not answer: what was known stands, after a moment.
    const alone = await night();
    alone.screen.setList(null);
    await asleep(4 * MINUTE);
    await pass(5_000);
    expect(alone.screen.sirens()).toBe(1);
    await pass(10_000);
    expect(alone.screen.sirens()).toBe(2);
  });

  it('a clock that is set while the screen is open silences no alert: not this screen\'s, not the engine\'s', async () => {
    const ahead = await started(screenHarness({ desktop: true }));
    ahead.emit('devices.state', {});
    await pass(MINUTE);
    // This computer's clock was five minutes behind; its time server puts it right.
    ahead.setSkew(5 * MINUTE);
    ahead.announce(firing({ severity: 'high' }));
    await pass(2_000);
    expect(ahead.frequencies()).toEqual([880, 880, 880]);

    const back = await started(screenHarness({ desktop: true }));
    back.emit('devices.state', {});
    await pass(MINUTE);
    // The engine's was five minutes ahead.
    back.setSkew(5 * MINUTE);
    vi.setSystemTime(Date.now() - 5 * MINUTE);
    back.announce(firing({ severity: 'high' }));
    await pass(2_000);
    expect(back.frequencies()).toEqual([880, 880, 880]);
  });

  it('a notice that is the first event of all is judged by the time it brings, whoever else hears it first', async () => {
    const screen = screenHarness({ desktop: true, skewMs: 5 * MINUTE });
    // The page behind the strip has been listening for longer.
    screen.hub.subscribe('alerts.changed', () => {});
    await started(screen);
    screen.announce(firing({ severity: 'high' }));
    await pass(2_000);
    expect(screen.frequencies()).toEqual([880, 880, 880]);
  });

  it('a notice on a channel this screen has not read yet is decided once it has', async () => {
    const notified: string[] = [];
    const notifier = { firing: (alert: { id: string }) => void notified.push(alert.id), over: () => {}, test: () => {}, settings: () => {}, dispose: () => {} };
    const screen = screenHarness({ desktop: true, notifier });
    screen.startWithoutChannels();
    const early = firing();
    screen.announce(early);
    await pass(500);
    expect(screen.lines()).toEqual([]);
    expect(screen.bells).toEqual([]);
    screen.setChannels([screenChannel('builtin.screens')]);
    expect(screen.lines().map((line) => line.key)).toEqual([early.id]);
    expect(screen.bells.map((alert) => alert.id)).toEqual([early.id]);
    expect(notified).toEqual([early.id]);

    // A channel made a moment ago: the list is asked for once, and the notice waits for it.
    const night = firing({ screens: ['night'] });
    screen.announce(night);
    screen.change({ ...night, count: 2 });
    expect(screen.refreshes).toBe(1);
    expect(screen.bells).toHaveLength(1);
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night')]);
    expect(notified).toEqual([early.id, night.id]);
    expect(screen.bells.map((alert) => alert.id)).toEqual([early.id, night.id]);

    // One answered before its channel was known is nobody's to be told of any more.
    const brief = firing({ screens: ['brief'] });
    screen.announce(brief);
    screen.change({ ...brief, state: 'acknowledged', acked_at: Date.now() });
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night'), screenChannel('brief')]);
    expect(notified).toHaveLength(2);
    expect(screen.bells).toHaveLength(2);

    // One deleted since is asked for once and then known to be gone, however often its alert changes.
    const orphan = firing({ screens: ['deleted', 'builtin.screens'] });
    screen.announce(orphan);
    expect(screen.refreshes).toBe(3);
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night')]);
    for (let count = 2; count < 9; count += 1) screen.change({ ...orphan, count });
    expect(screen.refreshes).toBe(3);
    expect(screen.lines().map((line) => line.key)).toContain(orphan.id);
    // Decided once, however often the list is read after that…
    expect(notified).toEqual([early.id, night.id, orphan.id]);
    // …also when there was nothing to do about it: a channel switched on a moment later tells no old news.
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night', { enabled: false })]);
    screen.announce(firing({ screens: ['night'] }));
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night')]);
    expect(notified).toHaveLength(3);

    // One found in the list of what is firing, and not announced here, names a channel as new.
    screen.setList([firing({ screens: ['late'] })]);
    screen.reconnect();
    // The channels may have changed unheard, and are read again whatever the list says.
    expect(screen.refreshes).toBe(4);
    await pass(0);
    expect(screen.refreshes).toBe(5);

    // A list that takes longer than the news is worth: the alert is on the strip, and nobody is told of it as if it were new.
    const slow = firing({ screens: ['slow'] });
    screen.announce(slow);
    await pass(11_000);
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('slow')]);
    expect(screen.lines().map((line) => line.key)).toContain(slow.id);
    expect(notified).toHaveLength(3);
  });

  it('a channel made while the page was loading is asked for too', async () => {
    const screen = screenHarness({ desktop: true, firing: [firing({ screens: ['night'] })] });
    screen.startWithoutChannels();
    await pass(0);
    // The list of alerts was read after the channel was made, and that of the channels before.
    expect(screen.refreshes).toBe(0);
    screen.setChannels([screenChannel('builtin.screens')]);
    expect(screen.refreshes).toBe(1);
    screen.setChannels([screenChannel('builtin.screens'), screenChannel('night')]);
    expect([screen.refreshes, screen.lines().length]).toEqual([1, 1]);
  });

  it('without Web Audio the strip still names the alert, and says that this browser has no sound', async () => {
    const screen = await started(screenHarness({ noAudio: true }));
    const alert = firing();
    screen.announce(alert);
    screen.click();
    await pass(3_000);
    expect(screen.lines()).toMatchObject([{ key: alert.id, status: 'No sound in this browser', heldBack: false }]);
    expect(screen.bells).toHaveLength(1);
  });

  it('in the desktop application a strip that cannot play speaks of the window, and of no browser', async () => {
    for (const [options, status] of [
      [{ noAudio: true }, 'No sound in this window'],
      [{ allowed: false }, 'No sound yet: this window plays sound only after you click in it.'],
    ] as const) {
      const screen = await started(screenHarness({ desktop: true, ...options }));
      const alert = firing();
      screen.announce(alert);
      await pass(3_000);
      expect(screen.lines()).toMatchObject([{ key: alert.id, status }]);
      screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
      await pass(0);
      expect(screen.lines().find((line) => line.kind === 'test')).toMatchObject({ silence: status });
    }
  });

  it('a tab nobody clicked says that sound waits for a click only while no other tab plays', async () => {
    const locks = fakeLocks();
    const storage = fakeStorage();
    const tab = (id: string) =>
      screenHarness({ storage, election: createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }) });
    const clicked = await started(tab('clicked'));
    const untouched = await started(tab('untouched'));
    clicked.click();
    await pass(0);
    for (const screen of [clicked, untouched]) screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    await pass(100);
    expect(untouched.lines()).toMatchObject([{ kind: 'test', silence: null, heldBack: false }]);
    await pass(MINUTE);
    expect([clicked.frequencies().length > 0, untouched.frequencies().length]).toEqual([true, 0]);
    expect(untouched.lines()).toEqual([]);
    const before = clicked.sirens();
    const alert = firing();
    for (const screen of [clicked, untouched]) screen.announce(alert);
    await pass(100);
    expect(untouched.lines()).toMatchObject([{ status: 'Ringing', heldBack: false }]);
    await pass(1_900);
    expect([clicked.sirens() - before, untouched.sirens()]).toEqual([1, 0]);
    // The other tab is closed: what it played has been heard, and the next one does wait for a click here.
    clicked.runtime.dispose();
    await pass(1_000);
    expect(untouched.lines()).toMatchObject([{ status: 'Rang here 1 of 10 times · just now', heldBack: false }]);
    await pass(MINUTE);
    expect(untouched.lines()).toMatchObject([{ status: 'No sound yet: this browser plays sound only after you click on the page.', heldBack: true }]);
    untouched.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    await pass(100);
    expect(untouched.lines()[0]).toMatchObject({ kind: 'test', heldBack: true });
  });

  // After the first test this tab has only just asked who plays; at the second it knows from the start.
  it.each([1, 2])('a test that another tab has played is not played again by the first click on this one: %i', async (tests) => {
    const locks = fakeLocks();
    const tab = (id: string) =>
      screenHarness({ election: createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }) });
    const clicked = await started(tab('clicked'));
    const untouched = await started(tab('untouched'));
    clicked.click();
    await pass(0);
    for (let test = 1; test <= tests; test += 1) {
      for (const screen of [clicked, untouched]) screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
      await pass(3_000);
      expect(clicked.sirens()).toBe(test);
    }
    untouched.click();
    await pass(3_000);
    expect(untouched.lines()).toMatchObject([{ kind: 'test' }]);
    expect(untouched.frequencies()).toEqual([]);
  });

  it('the other tabs are asked who plays only while a sound waits for a click on this one', async () => {
    const screen = await started(screenHarness());
    const asked = vi.spyOn(screen.election, 'playsElsewhere');
    // On the strip, looked at every second, and without a sound of its own.
    screen.announce(firing({ severity: 'info' }));
    await pass(5_000);
    expect(asked).not.toHaveBeenCalled();
    screen.announce(firing());
    await pass(1_000);
    expect(asked).toHaveBeenCalled();
    // Clicked, but another tab was clicked last: that one plays, and there is nothing to ask.
    vi.spyOn(screen.election, 'isSpeaker').mockReturnValue(false);
    screen.click();
    await pass(0);
    asked.mockClear();
    await pass(5_000);
    expect(asked).not.toHaveBeenCalled();
  });

  it('a tab that is not the one to play is silent: when the end is told, when its turn passes while a burst gathers, and when it was clicked too', async () => {
    let turn = true;
    const election = { ...createElection({ desktop: true, locks: undefined, BroadcastChannel: undefined, id: 'b', now: () => 0 }), isSpeaker: () => turn, speakerExists: async () => true };
    const screen = await started(screenHarness({ election }));
    screen.announce(firing());
    expect(screen.lines()).toMatchObject([{ heldBack: true }]);
    turn = false;
    screen.click();
    await pass(3_000);
    // It asks for no click any more: it got one, and another tab was clicked last.
    expect(screen.lines()).toMatchObject([{ heldBack: false, status: 'Ringing' }]);

    turn = true;
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    await pass(1_000);
    turn = false;
    await pass(2_000);
    screen.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    await pass(3_000);
    expect(screen.frequencies()).toEqual([]);
    // What the other tab has played is for that one to say.
    expect(screen.storage.getItem(HEARD_KEY)).toBeNull();
  });

  it('what one tab played reaches the others through the storage they share', async () => {
    const storage = fakeStorage();
    const window = new EventTarget();
    const silent = { ...createElection({ desktop: true, locks: undefined, BroadcastChannel: undefined, id: 'b', now: () => 0 }), isSpeaker: () => false, speakerExists: async () => true };
    const other = await started(screenHarness({ storage, window, election: silent }));
    other.click();
    const alert = firing();
    other.announce(alert);
    await pass(3_000);
    expect(other.status(alert.id)).toBe('Ringing');
    storage.setItem(HEARD_KEY, JSON.stringify({ [alert.id]: { of: alert.notified_at, slot: 0, rang: 1, at: Date.now() } }));
    window.dispatchEvent(Object.assign(new Event('storage'), { key: HEARD_KEY }));
    expect(other.status(alert.id)).toBe('Rang here 1 of 10 times · just now');
    expect(other.frequencies()).toEqual([]);
    // And so does everything having been cleared, silences too.
    other.runtime.silence(alert.id);
    expect(other.lines()).toMatchObject([{ silenced: true }]);
    storage.clear();
    window.dispatchEvent(Object.assign(new Event('storage'), { key: null }));
    expect(other.lines()).toMatchObject([{ silenced: false }]);

    // Two that hold themselves for the one to play, as tabs may for a moment without locks: one sound.
    const both = await started(screenHarness({ desktop: true, storage }));
    const next = firing();
    both.announce(next);
    await pass(1_000);
    storage.setItem(HEARD_KEY, JSON.stringify({ [next.id]: { of: next.notified_at, slot: 0, rang: 1, at: Date.now() } }));
    await pass(3_000);
    expect(both.frequencies()).toEqual([]);
  });

  it('silence here in one tab ends the sound another tab is in the middle of', async () => {
    const storage = fakeStorage();
    const window = new EventTarget();
    const gong = { duration: 12 } as AudioBuffer;
    const own_sound = { name: 'gong.ogg', bytes: 48_000, duration_ms: 12_000, severities: ['critical' as const] };
    const playing = await started(screenHarness({ desktop: true, storage, window, channels: SPEAKS, endlessSpeech: true, prefs: { own_sound }, ownSound: async () => gong }));
    const pressed = await started(screenHarness({ storage }));
    const alert = firing();
    const other = firing();
    for (const screen of [playing, pressed]) for (const each of [alert, other]) screen.announce(each);
    await pass(5_500);
    expect(playing.audio.buffers).toMatchObject([{ until: null }]);
    const press = (id: string) => {
      pressed.runtime.silence(id);
      window.dispatchEvent(Object.assign(new Event('storage'), { key: SILENCED_KEY }));
    };
    press(alert.id);
    // It was for two alerts, and one of them still rings.
    expect(playing.audio.buffers).toMatchObject([{ until: null }]);
    press(other.id);
    expect(playing.audio.buffers[0]?.until).not.toBeNull();
    expect(playing.speech.cancelled).toBe(1);
  });

  it('five hundred alerts at once are remembered in one write', async () => {
    const storage = fakeStorage();
    const many = Array.from({ length: 500 }, () => firing({ notified_at: T0 - 1_000 }));
    const written = vi.spyOn(storage, 'setItem');
    const screen = await started(screenHarness({ desktop: true, storage, firing: many }));
    await pass(3_000);
    expect(screen.sirens()).toBe(1);
    expect(screen.store.getState().ringing).toBe(500);
    expect(Object.keys(JSON.parse(storage.getItem(HEARD_KEY) ?? '{}'))).toHaveLength(500);
    // Every write wakes every other tab of this browser.
    expect(written).toHaveBeenCalledTimes(1);
  });
});

describe('when it is closed', () => {
  it('nothing goes on: no sound, no line, no timer, and nothing it would still hear', async () => {
    const screen = await started(screenHarness({ desktop: true, channels: SPEAKS, endlessSpeech: true }));
    screen.announce(firing());
    await pass(4_500);
    expect(screen.speech.lines).toHaveLength(1);
    // Another siren, in the middle, whose line waits for its end behind that one; and a burst that gathers.
    screen.announce(firing());
    await pass(2_500);
    screen.announce(firing());
    screen.runtime.dispose();
    expect(cut(screen).length).toBeGreaterThan(0);
    expect(screen.speech.cancelled).toBe(1);
    expect(screen.store.getState()).toEqual({ lines: [], ringing: 0, dropped: 0, announcement: null, firing: new Set() });
    expect(vi.getTimerCount()).toBe(0);
    screen.announce(firing());
    screen.reconnect();
    await pass(MINUTE);
    expect([screen.sirens(), screen.speech.lines.length]).toEqual([2, 1]);
    expect(screen.lines()).toEqual([]);

    const waiting = screenHarness({ desktop: true });
    waiting.setList(null);
    await started(waiting);
    // The page's audio has had its moment to start; what is left is the list to be asked for again.
    await pass(SETTLE_MS);
    expect(vi.getTimerCount()).toBeGreaterThan(0);
    waiting.runtime.dispose();
    expect(vi.getTimerCount()).toBe(0);

    // A click on the page takes no other tab's turn any more.
    const left = await started(screenHarness());
    const clicked = vi.spyOn(left.election, 'clicked');
    left.click();
    expect(clicked).toHaveBeenCalledTimes(1);
    left.runtime.dispose();
    left.click();
    expect(clicked).toHaveBeenCalledTimes(1);

    // The list was on its way: neither its answer nor its failure starts anything.
    const asking = await started(screenHarness({ desktop: true }));
    asking.setList([firing({ screens: ['night'] })], 1_000);
    asking.reconnect();
    const asked = asking.refreshes;
    asking.runtime.dispose();
    await pass(2_000);
    expect(asking.refreshes).toBe(asked);
    const failing = await started(screenHarness({ desktop: true }));
    await pass(SETTLE_MS);
    failing.setList(null);
    failing.reconnect();
    failing.runtime.dispose();
    await pass(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('while it asks whether another tab plays, the answer changes nothing any more', async () => {
    const notifier = { firing: vi.fn(), over: vi.fn(), test: vi.fn(), settings: vi.fn(), dispose: vi.fn() };
    const screen = await started(screenHarness({ notifier }));
    const answers: (() => void)[] = [];
    const later = (there: boolean) => () => new Promise<boolean>((resolve) => answers.push(() => resolve(there)));
    vi.spyOn(screen.election, 'isSpeaker').mockReturnValue(false);
    const asked = [
      vi.spyOn(screen.election, 'playsElsewhere').mockImplementation(later(true)),
      vi.spyOn(screen.election, 'speakerExists').mockImplementation(later(false)),
    ];
    screen.announce(firing());
    screen.runtime.dispose();
    for (const question of asked) expect(question).toHaveBeenCalled();
    for (const answer of answers) answer();
    await pass(0);
    expect(screen.lines()).toEqual([]);
    expect(notifier.firing).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('monitoring switched off for the whole installation', () => {
  it('nobody can say that a rule’s alert still holds, so it is not repeated, and what other features raised goes on ringing', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const down = firing();
    screen.announce(down);
    await pass(2_000);
    expect(screen.sirens()).toBe(1);
    screen.runtime.setMonitored(false, null);
    await pass(5 * MINUTE);
    expect(screen.sirens(), 'no repeat').toBe(1);
    expect(screen.status(down.id), 'still on the strip, and not said to have rung more often').toBe('Rang here 1 of 10 times · 5 min ago');
    await pass(15 * MINUTE);
    expect(screen.status(down.id), 'nor to have stopped after rings that nobody heard').toBe('Rang here 1 of 10 times · 20 min ago');

    // Its notice was true when it went out — one the engine still owed, say — and sounds once.
    const owed = firing();
    screen.announce(owed);
    await pass(2_000);
    expect(screen.sirens()).toBe(2);
    await pass(2 * MINUTE);
    expect(screen.sirens()).toBe(2);

    const raised = firing({ rule_id: null, rule_name: 'detections' });
    screen.announce(raised);
    await pass(2_000 + MINUTE);
    expect(screen.sirens(), 'its notice and a repeat').toBe(4);
  });

  it('on again, an alert is silent until it has been looked at, and what still holds then rings from the start as a new one does', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const [down, other, taken] = [firing(), firing(), firing()];
    for (const alert of [down, other, taken]) screen.announce(alert);
    await pass(2_000 + 2 * MINUTE);
    expect(screen.sirens()).toBe(3);
    screen.change({ ...taken, state: 'acknowledged', acked_at: Date.now() });
    screen.runtime.setMonitored(false, null);
    await pass(5 * MINUTE);
    const onAgain = Date.now();
    screen.runtime.setMonitored(true, onAgain);
    // The devices are asked one after the other, and a service behind one once an hour.
    await pass(2 * MINUTE);
    expect(screen.sirens(), 'not at the switch').toBe(3);
    await pass(10 * MINUTE);
    expect(screen.status(down.id), 'its slots are over, and nobody knows whether it still holds').toBe('Rang here 3 of 10 times · 17 min ago');

    // The engine found them, and announces them from this moment.
    const spoken = screen.store.getState().announcement?.id;
    for (const alert of [down, other]) screen.announce({ ...alert, notified_at: Date.now(), last_seen_at: Date.now(), count: 9 });
    expect(screen.status(down.id)).toBe('Ringing');
    expect(screen.store.getState().announcement?.id, 'it is named again').not.toBe(spoken);
    await pass(2_000);
    expect(screen.sirens(), 'both in one sound').toBe(4);
    expect(screen.bells.map(({ id }) => id)).toEqual([down.id, other.id, taken.id, down.id, other.id]);
    expect(screen.status(down.id)).toBe('Rang here 1 of 10 times · just now');
    await pass(9 * MINUTE);
    expect(screen.sirens()).toBe(13);
    expect(screen.status(down.id)).toBe("Sound stopped after the channel's 10 rings; still firing, not acknowledged");
    await pass(5 * MINUTE);
    expect(screen.sirens()).toBe(13);
  });

  it('a screen that was away while it was announced again finds it in the list, and rings', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(20 * MINUTE);
    expect(screen.sirens()).toBe(10);
    screen.setList([{ ...alert, notified_at: Date.now() - 2.5 * MINUTE }]);
    screen.runtime.setMonitored(true, Date.now() - 3 * MINUTE);
    screen.reconnect();
    await pass(2_000);
    expect(screen.sirens(), 'the slot it is in').toBe(11);
    expect(screen.status(alert.id)).toBe('Rang here 1 of 10 times · just now');
  });

  it('what a person silenced here stays silent when it is announced again', async () => {
    const shown: string[] = [];
    const notifier = { firing: (alert: { id: string }) => void shown.push(alert.id), over: () => {}, test: () => {}, settings: () => {}, dispose: () => {} };
    const screen = await started(screenHarness({ desktop: true, notifier }));
    const alert = firing();
    screen.announce(alert);
    await pass(3_000);
    expect(shown).toEqual([alert.id]);
    screen.runtime.silence(alert.id);
    await pass(5 * MINUTE);
    screen.announce({ ...alert, notified_at: Date.now() });
    await pass(3 * MINUTE);
    expect(screen.sirens()).toBe(1);
    expect(screen.status(alert.id)).toBe('Silenced here');
    expect(shown).toEqual([alert.id]);
  });

  it('a sound is said to have stopped only after the rings there were', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(2_000 + MINUTE);
    screen.setPrefs({ sound: false });
    await pass(12 * MINUTE);
    screen.setPrefs({ sound: true });
    await pass(1_000);
    expect(screen.sirens()).toBe(2);
    expect(screen.status(alert.id)).toBe("Sound stopped after 2 of the channel's 10 rings here; still firing, not acknowledged");
  });

  it('a repeat that was gathering as the switch was pressed is not played, a notice that waited for a click is', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    const alert = firing();
    screen.announce(alert);
    await pass(MINUTE + 500);
    expect(screen.sirens()).toBe(1);
    screen.runtime.setMonitored(false, null);
    await pass(MINUTE);
    expect(screen.sirens()).toBe(1);

    const waiting = await started(screenHarness());
    waiting.announce(firing());
    await pass(90_000);
    waiting.runtime.setMonitored(false, null);
    await pass(10_000);
    waiting.click();
    await pass(3_000);
    expect(waiting.sirens()).toBe(1);
  });
});

describe('a burst of alerts stays cheap', () => {
  /** Announces `count` alerts, one every 5 ms, and answers how often everything was looked at. */
  async function looks(count: number): Promise<number> {
    const storage = fakeStorage();
    let read = 0;
    const counting = new Proxy(storage, {
      get: (target, property) => {
        if (property !== 'getItem') return Reflect.get(target, property) as unknown;
        // Once for each look, and once for each burst that plays.
        return (key: string) => {
          if (key === HEARD_KEY) read += 1;
          return target.getItem(key);
        };
      },
    });
    const screen = await started(screenHarness({ desktop: true, storage: counting }));
    await pass(SETTLE_MS);
    read = 0;
    for (let index = 0; index < count; index += 1) {
      screen.announce(firing({ severity: 'high' }));
      await pass(5);
    }
    await pass(GATHER_MS);
    expect(screen.lines(), 'every one of them is on the strip').toHaveLength(count);
    expect(screen.store.getState().firing.size).toBe(count);
    screen.runtime.dispose();
    return read;
  }

  it('two thousand one after the other ask for no more looks for each than four hundred do', { timeout: 60_000 }, async () => {
    const few = await looks(400);
    const many = await looks(2_000);
    expect(few).toBeLessThan(400 / 2);
    expect(many / 2_000).toBeLessThanOrEqual(few / 400);
  });

  it('with many ringing, an answer still silences at once and a lone notice is not kept waiting', async () => {
    const screen = await started(screenHarness({ desktop: true }));
    screen.setList(Array.from({ length: LOOKED_AT_ONCE + 10 }, (_, index) => firing({ severity: 'low', title: `low ${index}` })));
    screen.reconnect();
    // Their own sound is over, and this is between two of the looks it takes every second.
    await pass(9_500);
    const siren = firing();
    screen.announce(siren);
    expect(screen.lines()[0]?.key, 'looked at as it came').toBe(siren.id);
    await pass(2_500);
    expect(screen.sirens()).toBe(1);
    expect(cut(screen)).toEqual([]);
    // Two changes in one moment: the second is the one that waits.
    screen.announce(firing({ severity: 'low' }));
    screen.change({ ...siren, state: 'acknowledged', acked_at: Date.now() });
    expect(cut(screen), 'its siren stops in that moment').not.toEqual([]);
    await pass(GATHER_MS);
    expect(screen.lines().some((line) => line.key === siren.id)).toBe(false);
    await pass(MINUTE);
    expect(screen.sirens(), 'and does not come back').toBe(1);
    // This computer's clock is put back an hour: nothing waits until it has caught up.
    vi.setSystemTime(Date.now() - 60 * MINUTE);
    const after = firing();
    screen.announce(after);
    expect(screen.lines()[0]?.key).toBe(after.id);
  });
});

/**
 * A tab Chromium has hidden for five minutes: a timer set by another timer is
 * looked at once a minute, any other once a second.
 */
function timersOnceAMinute(): void {
  const set = globalThis.setTimeout;
  let inTimer = 0;
  const run = (callback: () => void) => {
    inTimer += 1;
    try {
      callback();
    } finally {
      inTimer -= 1;
    }
  };
  const until = (ms: number, every: number) => Math.ceil((Date.now() + ms) / every) * every - Date.now();
  const stopped = new Set<object>();
  vi.stubGlobal('setTimeout', (callback: () => void, ms = 0) => set(() => run(callback), until(ms, inTimer > 0 ? MINUTE : 1_000)));
  vi.stubGlobal('setInterval', (callback: () => void, ms: number) => {
    const handle = {};
    const arm = () =>
      set(
        () => {
          if (stopped.has(handle)) return;
          arm();
          run(callback);
        },
        until(ms, MINUTE),
      );
    arm();
    return handle;
  });
  vi.stubGlobal('clearInterval', (handle: object | undefined) => void (handle && stopped.add(handle)));
}
