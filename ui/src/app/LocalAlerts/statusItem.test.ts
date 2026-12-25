/** The words of the status bar's sound item, as the specification gives them. What a click on it does is in `LocalAlerts.test.tsx`. */

import { describe, expect, it } from 'vitest';
import { soundItem, type SoundItemInput } from './statusItem';

const item = (patch: Partial<SoundItemInput>) => soundItem({ state: 'on', reason: null, prefs: { muted_until: null }, quiet: [], ...patch });

describe("the sound item's words", () => {
  it('say what sound does here now, and nothing where no channel is listened to', () => {
    const at = new Date(2026, 11, 5, 14, 30).getTime();
    const morning = new Date(2026, 11, 5, 7, 0).getTime();
    expect(item({ state: 'no_channel' })).toBeNull();
    expect(item({})?.label).toBe('Sound on');
    expect(item({ state: 'muted', prefs: { muted_until: at } })?.label).toBe('Muted until 14:30');
    expect(item({ state: 'muted', prefs: { muted_until: 'manual' } })?.label).toBe('Muted');
    expect(item({ state: 'off_here' })?.label).toBe('Sound off here');
    expect(item({ state: 'unavailable' })?.label).toBe('No sound in this browser');

    expect(item({ state: 'waiting_for_click', reason: 'click' })).toMatchObject({
      label: 'Sound waits for a click',
      tone: 'warn',
      detail: 'This browser lets a page play sound only after you click or press a key on it. Alerts are shown either way.',
    });
    expect(item({ state: 'waiting_for_click', reason: 'policy' })?.label).toBe(
      'Sound waits for a click: this browser does not allow sound before a click here',
    );

    // Every channel is quiet: until the first of them ends. One of two is: sound is on, and the detail names it.
    const quiet = [
      { name: 'Nocturne screens', until: morning + 3_600_000 },
      { name: 'Night shift', until: morning },
    ];
    expect(item({ state: 'quiet_hours', quiet })).toMatchObject({
      label: 'Quiet hours until 07:00',
      detail: 'In their quiet hours: Nocturne screens, Night shift. Alerts are still shown.',
    });
    expect(item({ quiet: quiet.slice(1) })).toMatchObject({
      label: 'Sound on',
      detail: 'Alerts on the screen channels this screen listens to make sound here. In their quiet hours: Night shift.',
    });
  });
});
