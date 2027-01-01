/**
 * The sound gate, with a stand-in for the browser's `AudioContext`, its user
 * activation and its autoplay policy: Node has none of them, and what matters
 * is exactly when a context is made — a context made before a click is what
 * makes Chromium log the warning the end-to-end suite fails on.
 */

import { Window } from 'happy-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeAudio } from './fakes.fixture';
import { browserGateApis, createGate, SETTLE_MS, type GateApis, type GateSnapshot } from './gate';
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
  return { audio, apis, target, activation, gate: createGate(apis) };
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
    // One output for every sound, so that the volume is heard to change in the middle of one.
    const output = gate.output(70);
    expect(output?.gain.gain.value).toBeCloseTo(0.49);
    expect(gate.output(20)).toBe(output);
    expect(output?.gain.gain.value).toBeCloseTo(0.04);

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
    const context = audio.made[0] as unknown as { run(): void; suspendByBrowser(): void } | undefined;
    context?.run();
    expect(gate.snapshot().state).toBe('running');

    // Taken away (another program has the audio device), it waits again, and
    // a key that is no activation does not make it welcome.
    context?.suspendByBrowser();
    expect(gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });
    if (activation) activation.isActive = false;
    target.dispatchEvent(new Event('keydown'));
    await vi.advanceTimersByTimeAsync(0);
    expect(gate.snapshot().state).toBe('waiting');
    context?.run();
    expect(gate.snapshot().state).toBe('running');

    // And taken away once more.
    context?.suspendByBrowser();
    expect(gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });
    expect(gate.output(70)).toBeNull();
  });

  it('listeners hear of a change once, and of nothing else', async () => {
    const { audio, target, activation, gate } = setup({ allowed: false });
    const said: string[] = [];
    const stop = gate.subscribe(() => said.push(gate.snapshot().state));
    gate.start({ desktop: false, withoutClick: false });
    for (let press = 0; press < 3; press += 1) {
      click(target, activation);
      await vi.advanceTimersByTimeAsync(SETTLE_MS);
    }
    expect(said).toEqual([]);
    const context = audio.made[0] as unknown as { run(): void; suspendByBrowser(): void } | undefined;
    context?.run();
    // Running, it no longer listens: a click is not asked about again.
    const asked = vi.spyOn(audio.Context.prototype as AudioContext, 'resume');
    click(target, activation);
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect([said, asked.mock.calls.length]).toEqual([['running'], 0]);
    stop();
    context?.suspendByBrowser();
    expect(said).toEqual(['running']);
  });

  it('a click that a control keeps to itself turns sound on all the same', async () => {
    const { document, Event: PageEvent } = new Window();
    const audio = fakeAudio({ allowed: true });
    const gate = createGate({
      AudioContext: audio.Context,
      userActivation: undefined,
      getAutoplayPolicy: undefined,
      target: document as unknown as EventTarget,
    });
    gate.start({ desktop: false, withoutClick: false });
    const button = document.createElement('button');
    document.body.append(button);
    button.addEventListener('click', (event) => event.stopPropagation());
    button.dispatchEvent(new PageEvent('click', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(0);
    expect(gate.snapshot().state).toBe('running');

    // The alerts' part of the page mounted again finds the audio it has, also
    // in a browser that does not say whether somebody has used the page.
    gate.start({ desktop: false, withoutClick: false });
    expect(gate.snapshot()).toEqual({ state: 'running', reason: null });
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
    const said: GateSnapshot[] = [];
    allowedByPolicy.gate.subscribe(() => said.push(allowedByPolicy.gate.snapshot()));
    allowedByPolicy.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(allowedByPolicy.audio.made).toHaveLength(1);
    // It takes a moment to start, and is not called refused in the meantime.
    expect(said).toEqual([{ state: 'running', reason: null }]);

    // Chromium cannot say in advance: the context is made, and if it does not
    // run the screen says this browser does not allow sound before a click.
    const chromium = setup({ allowed: false });
    chromium.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(chromium.audio.made).toHaveLength(1);
    expect(chromium.gate.snapshot()).toEqual({ state: 'waiting', reason: 'policy' });
  });

  it('that the browser refused sound when the page was loaded is known until it is loaded again, and is no claim about a slow one', async () => {
    const asked = async (options: Parameters<typeof setup>[0], withoutClick = true) => {
      const page = setup(options);
      page.gate.start({ desktop: false, withoutClick });
      await vi.advanceTimersByTimeAsync(SETTLE_MS);
      return page;
    };
    expect((await asked({ allowed: false }, false)).gate.refusedAtLoad()).toBe(false);
    expect((await asked({ allowed: true })).gate.refusedAtLoad()).toBe(false);
    expect((await asked({ allowed: false, policy: 'disallowed' })).gate.refusedAtLoad()).toBe(true);

    // Refused until the click, which lets sound in and would be needed again after the next load.
    const refused = await asked({ allowed: false });
    expect(refused.gate.refusedAtLoad()).toBe(true);
    click(refused.target, refused.activation);
    (refused.audio.made[0] as unknown as { run(): void }).run();
    expect([refused.gate.snapshot().state, refused.gate.refusedAtLoad()]).toEqual(['running', true]);

    // Started by itself after all, only later than it was given.
    const slow = await asked({ allowed: false });
    expect(slow.gate.refusedAtLoad()).toBe(true);
    (slow.audio.made[0] as unknown as { run(): void }).run();
    expect([slow.gate.snapshot().state, slow.gate.refusedAtLoad()]).toEqual(['running', false]);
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

    // One that runs the moment it is made has no change of state to report.
    const instant = setup({ allowed: false, activation: undefined });
    const Running = class extends (instant.audio.Context as unknown as new () => EventTarget & { state: string }) {
      override state = 'running';
    };
    const prompt = createGate({ ...instant.apis, AudioContext: Running as unknown as new () => AudioContext });
    prompt.start({ desktop: true, withoutClick: false });
    await vi.advanceTimersByTimeAsync(0);
    expect(prompt.snapshot()).toEqual({ state: 'running', reason: null });

    const noAudio = createGate({ AudioContext: undefined, userActivation: undefined, getAutoplayPolicy: undefined, target: new EventTarget() });
    noAudio.start({ desktop: true, withoutClick: false });
    expect(noAudio.snapshot()).toEqual({ state: 'unavailable', reason: null });
  });

  it('reads what this browser has to say, and does without what it has not', () => {
    const Context = fakeAudio({ allowed: true }).Context;
    const navigator = {
      userActivation: { hasBeenActive: true, isActive: false },
      // As the browser's own: it answers only when asked as `navigator`'s.
      getAutoplayPolicy(this: unknown, type: string) {
        if (this !== navigator) throw new TypeError('Illegal invocation');
        return `${type} is disallowed`;
      },
    };
    const document = new EventTarget();
    vi.stubGlobal('AudioContext', Context);
    vi.stubGlobal('document', document);
    vi.stubGlobal('navigator', navigator);
    const firefox = browserGateApis();
    expect(firefox).toMatchObject({ AudioContext: Context, userActivation: { hasBeenActive: true }, target: document });
    expect(firefox.getAutoplayPolicy?.('audiocontext')).toBe('audiocontext is disallowed');
    vi.stubGlobal('navigator', {});
    expect(browserGateApis()).toMatchObject({ userActivation: undefined, getAutoplayPolicy: undefined });
    vi.unstubAllGlobals();
  });

  it('a browser that cannot give the page an audio context now is asked again at the next click', async () => {
    /** A browser that refuses the first context it is asked for. */
    const busy = () => {
      const audio = fakeAudio({ allowed: true });
      let refused = false;
      const Limited = function () {
        if (refused) return new audio.Context();
        refused = true;
        throw new DOMException('The number of hardware contexts is at its maximum.', 'NotSupportedError');
      } as unknown as new () => AudioContext;
      const target = new EventTarget();
      const gate = createGate({ AudioContext: Limited, userActivation: undefined, getAutoplayPolicy: undefined, target });
      return {
        gate,
        async afterAClick() {
          target.dispatchEvent(new Event('pointerdown'));
          await vi.advanceTimersByTimeAsync(0);
          return gate.snapshot().state;
        },
      };
    };
    // Asked for before a click, as this screen may ask, and in vain: the click is heard all the same.
    const early = busy();
    early.gate.start({ desktop: false, withoutClick: true });
    await vi.advanceTimersByTimeAsync(0);
    expect(early.gate.snapshot()).toEqual({ state: 'waiting', reason: 'click' });
    await expect(early.afterAClick()).resolves.toBe('running');
    // "Turn on sound here" is answered, not thrown at.
    const pressed = busy();
    await expect(pressed.gate.unlock()).resolves.toBe('waiting');
    await expect(pressed.afterAClick()).resolves.toBe('running');
  });
});
