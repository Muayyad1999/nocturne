/** The words of the status bar's sound item, as the specification gives them. What a click on it does is in `LocalAlerts.test.tsx`. */

import { describe, expect, it } from 'vitest';
import { soundItem, type SoundItemInput } from './statusItem';

/** The item in one state, without its icon, which every state has: the words are never a colour's alone. */
function item(patch: Partial<SoundItemInput>) {
  const shown = soundItem({ state: 'on', desktop: false, connected: true, reason: null, prefs: { muted_until: null }, quiet: [], monitoringOff: null, ...patch });
  if (!shown) return null;
  const { icon, ...words } = shown;
  expect(icon, words.label).toBeDefined();
  return words;
}

describe("the sound item's words", () => {
  it('say what sound does here now, and nothing where no channel is listened to', () => {
    const at = new Date(2026, 11, 5, 14, 30).getTime();
    const morning = new Date(2026, 11, 5, 7, 0).getTime();
    expect(item({ state: 'no_channel' })).toBeNull();
    const on = 'Alerts on the screen channels this screen listens to make sound here.';
    expect(item({})).toEqual({ label: 'Sound on', detail: on });
    // Sound that works is no cover for a network nobody looks at; a mute is the nearer reason for silence.
    const monitoringOff = 'Monitoring is switched off: nothing here has been looked at since 14:02';
    expect(item({ monitoringOff })).toEqual({
      label: 'Sound on, monitoring off',
      tone: 'warn',
      detail: `${monitoringOff}. Only what logs, detections, scripts and other features raise makes sound here.`,
    });
    expect(item({ state: 'muted', monitoringOff })?.label).toBe('Muted');
    const muted = 'Sound and speech are off on this screen. The strip, the signs and system notifications go on.';
    expect(item({ state: 'muted', prefs: { muted_until: at } })).toEqual({ label: 'Muted until 14:30', detail: muted });
    expect(item({ state: 'muted', prefs: { muted_until: 'manual' } })).toEqual({ label: 'Muted', detail: muted });
    expect(item({ state: 'off_here' })).toEqual({
      label: 'Sound off here',
      detail: "This screen's settings turn its sound off, or its volume is 0. Alerts are still shown.",
    });
    expect(item({ state: 'unavailable' })).toEqual({
      label: 'No sound in this browser',
      detail: 'This browser cannot play sound from a page. Alerts are shown either way.',
    });

    const click = 'This browser lets a page play sound only after you click or press a key on it. Alerts are shown either way.';
    expect(item({ state: 'waiting_for_click', reason: 'click' })).toEqual({ label: 'Sound waits for a click', tone: 'warn', detail: click });
    expect(item({ state: 'waiting_for_click', reason: 'policy' })).toEqual({
      label: 'Sound waits for a click: this browser does not allow sound before a click here',
      tone: 'warn',
      detail: click,
    });

    // The desktop application is no browser to the person in front of it.
    expect(item({ state: 'unavailable', desktop: true })).toEqual({
      label: 'No sound in this window',
      detail: 'This computer’s web view cannot play sound. Alerts are shown either way.',
    });
    expect(item({ state: 'waiting_for_click', reason: 'click', desktop: true })).toEqual({
      label: 'Sound waits for a click',
      tone: 'warn',
      detail: 'This window can play sound only after you click or press a key in it. Alerts are shown either way.',
    });

    // Every channel is quiet: until the first of them ends. One of two is: sound is on, and the detail names it.
    const quiet = [
      { name: 'Nocturne screens', until: morning + 3_600_000 },
      { name: 'Night shift', until: morning },
    ];
    expect(item({ state: 'quiet_hours', quiet })).toEqual({
      label: 'Quiet hours until 07:00',
      detail: 'In their quiet hours: Nocturne screens, Night shift. Alerts are still shown.',
    });
    expect(item({ quiet: quiet.slice(1) })).toEqual({ label: 'Sound on', detail: `${on} In their quiet hours: Night shift.` });
    // Read in the very moment the last of them ends.
    expect(item({ state: 'quiet_hours' })?.label).toBe('Quiet hours');
  });

  it('do not say that sound is on, or off, while no alert can arrive', () => {
    const states = ['on', 'waiting_for_click', 'muted', 'quiet_hours', 'off_here', 'unavailable'] as const;
    for (const state of states) {
      expect(item({ state, connected: false }), state).toEqual({
        label: 'No alerts: not connected',
        tone: 'warn',
        detail:
          'This screen has no connection to Nocturne, so no new alert can be seen or heard here. It keeps trying, and shows what needs attention once it is back.',
      });
    }
    // A screen that listens to nothing misses nothing.
    expect(item({ state: 'no_channel', connected: false })).toBeNull();
  });
});
