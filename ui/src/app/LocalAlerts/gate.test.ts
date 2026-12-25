/**
 * The sound gate, with a stand-in for the browser's `AudioContext`, its user
 * activation and its autoplay policy: Node has none of them, and what matters
 * is exactly when a context is made — a context made before a click is what
 * makes Chromium log the warning the end-to-end suite fails on.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeAudio } from './fakes.fixture';
import { createGate, SETTLE_MS, type GateApis } from './gate';
import { firing, screenHarness, T0 } from './harness.fixture';

function setup(options: {
  allowed: boolean;
  activation?: { hasBeenActive: boolean; isActive: boolean } | undefined;
  policy?: string;
}) {
  const audio = fakeAudio({ allowed: options.allowed });
  const target = new EventTarget();
  const activation = 'activation' in options ? options.activation : { hasBeenActive: false, isActive: false };
  const apis: GateApis = {
    AudioContext: audio.Context,
    userActivation: activation,
    getAutoplayPolicy: options.policy === undefined ? undefined : () => options.policy as string,
    target,
  };
  return { audio, target, activation, gate: createGate(apis) };
}

/** A press the browser counts as the person using the page. */
function click(target: EventTarget, activation: { hasBeenActive: boolean; isActive: boolean } | undefined) {
  if (activation) {
    activation.hasBeenActive = true;
    activation.isActive = true;
  }
  target.dispatchEvent(new Event('pointerdown'));
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe('the sound gate', () => {
  it('no audio context is made before a click in a browser', async () => {
    const { audio, target, activation, gate } = setup({ allowed: true });
    gate.start({ desktop: false, withoutClick: false });
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);
    expect(audio.made).toHaveLength(0);
    expect(gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });

    // Escape is not an activation: trying then would earn the warning.
    target.dispatchEvent(new Event('keydown'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(audio.made).toHaveLength(0);
    expect(gate.output(70)).toBeNull();

    click(target, activation);
    await vi.advanceTimersByTimeAsync(0);
    expect(audio.made).toHaveLength(1);
    expect(gate.snapshot()).toEqual({ state: 'running', reason: null });
    expect(gate.output(70)).not.toBeNull();

    // A page the person already used (a screen mounted after a click) needs no second one.
    const used = setup({ allowed: true, activation: { hasBeenActive: true, isActive: false } });
    used.gate.start({ desktop: false, withoutClick: false });
    await vi.advanceTimersByTimeAsync(0);
    expect(used.audio.made).toHaveLength(1);
    expect(used.gate.snapshot().state).toBe('running');
  });

  it('a suspended audio context shows waits for a click and plays nothing', async () => {
    const { audio, target, activation, gate } = setup({ allowed: false });
    gate.start({ desktop: false, withoutClick: false });
    click(target, activation);
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(audio.made).toHaveLength(1);
    expect((audio.made[0] as unknown as AudioContext | undefined)?.state).toBe('suspended');
    expect(gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });
    expect(gate.output(70)).toBeNull();

    // When the browser does let it run, the screen follows at once.
    const context = audio.made[0] as unknown as { run(): void } | undefined;
    context?.run();
    expect(gate.snapshot().state).toBe('running');

    // A refused utterance counts the same as a context that will not run.
    gate.refused();
    expect(gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });
    click(target, activation);
    await vi.advanceTimersByTimeAsync(0);
    expect(gate.snapshot().state).toBe('running');
  });

  it('playing without a click is tried only when this screen asks and the policy does not say no', async () => {
    const notAsked = setup({ allowed: true, policy: 'allowed' });
    notAsked.gate.start({ desktop: false, withoutClick: false });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(notAsked.audio.made).toHaveLength(0);

    const refusedInAdvance = setup({ allowed: true, policy: 'disallowed' });
    refusedInAdvance.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(refusedInAdvance.audio.made).toHaveLength(0);
    expect(refusedInAdvance.gate.snapshot()).toEqual({ state: 'waiting', reason: 'policy' });

    const allowedByPolicy = setup({ allowed: true, policy: 'allowed' });
    allowedByPolicy.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(0);
    expect(allowedByPolicy.audio.made).toHaveLength(1);
    expect(allowedByPolicy.gate.snapshot().state).toBe('running');

    // Chromium cannot say in advance: the context is made, and if it does not
    // run the screen says this browser does not allow sound before a click.
    const chromium = setup({ allowed: false });
    chromium.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(chromium.audio.made).toHaveLength(1);
    expect(chromium.gate.snapshot()).toEqual({ state: 'waiting', reason: 'policy' });
  });

  it('turn on sound here plays the held back sound once if still ringing', async () => {
    vi.setSystemTime(T0);
    const screen = screenHarness();
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    const ringing = firing({ severity: 'critical' });
    const answered = firing({ severity: 'high' });
    screen.announce(ringing);
    screen.announce(answered);
    await vi.advanceTimersByTimeAsync(5_000);

    // Nothing was made and nothing played; the strip says why and offers the way out.
    expect(screen.audio.made).toHaveLength(0);
    expect(screen.lines().map((line) => [line.key, line.heldBack, line.status])).toEqual([
      [ringing.id, true, 'No sound yet: this browser plays sound only after you click on the page.'],
      [answered.id, true, 'No sound yet: this browser plays sound only after you click on the page.'],
    ]);

    // Somebody else acknowledges one of them meanwhile.
    screen.change({ ...answered, state: 'acknowledged', acked_at: Date.now() });
    screen.click();
    await vi.advanceTimersByTimeAsync(0);
    // The one still ringing sounds, once; the answered one does not.
    expect(screen.sirens()).toBe(1);
    expect(screen.frequencies()).not.toContain(880);
    expect(screen.lines().map((line) => [line.key, line.heldBack, line.status])).toEqual([
      [ringing.id, false, 'Rang here 1 of 10 times · just now'],
    ]);
    screen.click();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(screen.sirens()).toBe(1);
  });

  it('in the desktop the audio context is made at start', async () => {
    const desktop = setup({ allowed: true, activation: undefined });
    desktop.gate.start({ desktop: true, withoutClick: false });
    expect(desktop.audio.made).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(0);
    expect(desktop.gate.snapshot().state).toBe('running');

    // A WebView that does not run it anyway shows the same as a browser.
    const stubborn = setup({ allowed: false, activation: undefined });
    stubborn.gate.start({ desktop: true, withoutClick: false });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(stubborn.gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });

    const noAudio = createGate({ AudioContext: undefined, userActivation: undefined, getAutoplayPolicy: undefined, target: new EventTarget() });
    noAudio.start({ desktop: true, withoutClick: false });
    expect(noAudio.snapshot()).toEqual({ state: 'unavailable', reason: null });
  });

  it('a browser that cannot give the page an audio context now is asked again at the next click', async () => {
    const audio = fakeAudio({ allowed: true });
    let refusals = 2;
    const Limited = function () {
      refusals -= 1;
      if (refusals >= 0) throw new DOMException('The number of hardware contexts is at its maximum.', 'NotSupportedError');
      return new audio.Context();
    } as unknown as new () => AudioContext;
    const target = new EventTarget();
    const gate = createGate({ AudioContext: Limited, userActivation: undefined, getAutoplayPolicy: undefined, target });
    gate.start({ desktop: false, withoutClick: false });
    // "Turn on sound here" is answered, not thrown at.
    await expect(gate.unlock()).resolves.toBe('waiting');
    for (const expected of ['waiting', 'running']) {
      target.dispatchEvent(new Event('pointerdown'));
      await vi.advanceTimersByTimeAsync(0);
      expect(gate.snapshot().state).toBe(expected);
    }
  });
});
