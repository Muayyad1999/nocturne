/**
 * One tab plays. Several screens of one browser are several runtimes sharing
 * one stand-in for Web Locks (or a `BroadcastChannel`) and one
 * `localStorage`, as the tabs of a browser profile share them.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { browserElection, createElection, electFrom, SPEAKER_LOCK, type Election } from './election';
import { fakeBroadcast, fakeLocks, fakeStorage } from './fakes.fixture';
import { SETTLE_MS } from './gate';
import { firing, screenChannel, screenHarness, T0 } from './harness.fixture';

const EVERY_HALF_MINUTE = [screenChannel('builtin.screens', {}, { repeat_every_s: 30 })];

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function tabsWithLocks() {
  const locks = fakeLocks();
  const storage = fakeStorage();
  const tab = (id: string, allowed = true) =>
    screenHarness({
      allowed,
      storage,
      channels: EVERY_HALF_MINUTE,
      election: createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }),
    });
  return { locks, storage, tab };
}

describe('one tab plays', () => {
  it('only the tab holding the lock plays and the tab clicked last takes over', async () => {
    const { locks, tab } = tabsWithLocks();
    const one = tab('one');
    const two = tab('two');
    one.start();
    two.start();
    one.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(one.election.isSpeaker()).toBe(true);
    two.click();
    await vi.advanceTimersByTimeAsync(0);
    expect([one.election.isSpeaker(), two.election.isSpeaker()]).toEqual([false, true]);
    expect(locks.holders.size).toBe(1);

    const alert = firing({ notified_at: T0 });
    for (const screen of [one, two]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect([one.sirens(), two.sirens()]).toEqual([0, 1]);
    // Every tab shows the strip.
    expect(one.lines().map((line) => line.key)).toEqual([alert.id]);
    expect(two.lines().map((line) => line.key)).toEqual([alert.id]);

    // The person goes back to the first tab: it plays the next slot.
    one.click();
    await vi.advanceTimersByTimeAsync(0);
    expect([one.election.isSpeaker(), two.election.isSpeaker()]).toEqual([true, false]);
    await vi.advanceTimersByTimeAsync(30_000);
    expect([one.sirens(), two.sirens()]).toEqual([1, 1]);
  });

  it('a tab whose sound cannot play does not ask for the lock', async () => {
    const { locks, tab } = tabsWithLocks();
    const request = vi.spyOn(locks.manager, 'request');
    const silent = tab('silent', false);
    silent.start();
    silent.click();
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);
    expect(silent.gate.snapshot().state).toBe('waiting');
    expect(request).not.toHaveBeenCalled();

    // A tab that can play takes the lock, and plays.
    const able = tab('able');
    able.start();
    able.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(request).toHaveBeenCalledTimes(1);
    expect(able.election.isSpeaker()).toBe(true);
    expect((await locks.manager.query()).held?.map((lock) => lock.name)).toEqual([SPEAKER_LOCK]);
    const alert = firing();
    for (const screen of [silent, able]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect([silent.sirens(), able.sirens()]).toEqual([0, 1]);
  });

  it('the click that turns sound on is heard at once, not at the next look', async () => {
    const { tab } = tabsWithLocks();
    const screen = tab('one');
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.announce(firing());
    await vi.advanceTimersByTimeAsync(5_000);
    screen.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(screen.sirens()).toBe(1);
  });

  it('of three tabs the one clicked plays, and not the one that has waited longest', async () => {
    const locks = fakeLocks();
    const tabs = ['one', 'two', 'three'].map((id) =>
      createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }),
    );
    /** What each tab was last told: whether it is the one. */
    const told: boolean[] = [];
    for (const [index, tab] of tabs.entries()) tab.subscribe(() => (told[index] = tab.isSpeaker()));
    for (const tab of tabs) tab.setCanPlay(true);
    for (const clicked of [2, 1, 0, 2, 0, 1]) {
      await vi.advanceTimersByTimeAsync(0);
      tabs[clicked]?.clicked();
      await vi.advanceTimersByTimeAsync(0);
      expect(tabs.map((tab) => tab.isSpeaker())).toEqual(tabs.map((_, index) => index === clicked));
      expect(told[clicked]).toBe(true);
      expect(told.filter(Boolean)).toHaveLength(1);
    }
  });

  it('a click before the sound runs takes the lock over once it does, and counts once', async () => {
    const locks = fakeLocks();
    const elect = (id: string) => createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() });
    const [one, two] = [elect('one'), elect('two')];
    two.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    one.clicked();
    await vi.advanceTimersByTimeAsync(0);
    expect([one.isSpeaker(), two.isSpeaker()]).toEqual([false, true]);
    // Both say who has the role: nothing waits for a click on the one that has it.
    expect([await one.speakerExists(), await two.speakerExists()]).toEqual([true, true]);
    expect([await one.playsElsewhere(), await two.playsElsewhere()]).toEqual([true, false]);
    one.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    expect([one.isSpeaker(), two.isSpeaker()]).toEqual([true, false]);

    // The other is clicked, and this one's sound goes and comes back by itself: it waits its turn.
    two.clicked();
    await vi.advanceTimersByTimeAsync(0);
    one.setCanPlay(false);
    one.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    expect([one.isSpeaker(), two.isSpeaker()]).toEqual([false, true]);
  });

  it('what is told only once is heard from the tab clicked last, also when that was a moment after it was told', async () => {
    const { tab } = tabsWithLocks();
    const [one, two, untouched] = [tab('one'), tab('two'), tab('untouched')];
    const tabs = [one, two, untouched];
    for (const screen of tabs) screen.start();
    for (const screen of [two, one]) {
      screen.click();
      await vi.advanceTimersByTimeAsync(0);
    }
    /** Which tabs are heard when one is clicked a second after all of them were told. */
    const heardFrom = async (clicked: typeof one, tell: (screen: typeof one) => void) => {
      const before = tabs.map((screen) => screen.frequencies().length);
      for (const screen of tabs) tell(screen);
      await vi.advanceTimersByTimeAsync(1_000);
      clicked.click();
      await vi.advanceTimersByTimeAsync(4_000);
      return tabs.map((screen, index) => screen.frequencies().length - (before[index] ?? 0));
    };
    const over = firing({ state: 'resolved', resolved_at: Date.now() });
    const end = (screen: typeof one) => screen.change(over, 'resolved');
    const test = (screen: typeof one) => screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    expect(await heardFrom(two, end)).toEqual([0, 2, 0]);
    const tested = await heardFrom(one, test);
    expect(tested).toEqual([tested[0], 0, 0]);
    expect(tested[0]).toBeGreaterThan(0);
    // Gone back to while the test is still on the strip, it plays nothing again.
    const before = tabs.map((screen) => screen.frequencies().length);
    for (const screen of [two, one]) {
      screen.click();
      await vi.advanceTimersByTimeAsync(500);
    }
    await vi.advanceTimersByTimeAsync(3_000);
    expect(one.lines()).toMatchObject([{ kind: 'test' }]);
    expect(tabs.map((screen) => screen.frequencies().length)).toEqual(before);
    // One nobody had clicked before, too: its own click turns its sound on.
    expect(await heardFrom(untouched, test)).toEqual([0, 0, tested[0]]);
  });

  it('a tab leaves nothing behind: not a request for each click, and not the lock when it can no longer play', async () => {
    const locks = fakeLocks();
    const elect = (id: string) => createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() });
    const [one, two] = [elect('one'), elect('two')];
    for (const election of [one, two]) election.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    // A person who goes from one to the other all day.
    for (let click = 0; click < 50; click += 1) {
      (click % 2 ? one : two).clicked();
      await vi.advanceTimersByTimeAsync(0);
    }
    expect([one.isSpeaker(), two.isSpeaker()]).toEqual([true, false]);
    expect(locks.waiting(SPEAKER_LOCK)).toBe(1);
    // The one that waits stops waiting when its sound goes, and not only when its turn comes.
    two.setCanPlay(false);
    expect(locks.waiting(SPEAKER_LOCK)).toBe(0);
    two.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    // Clicked again where it plays already: nothing changes.
    const lost = vi.fn();
    one.subscribe(lost);
    one.clicked();
    await vi.advanceTimersByTimeAsync(0);
    expect(lost).not.toHaveBeenCalled();

    // The browser takes its sound away: the other one plays.
    one.setCanPlay(false);
    expect(lost).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(0);
    expect([one.isSpeaker(), two.isSpeaker()]).toEqual([false, true]);
    // Its sound comes and goes while the lock is on its way to it: it does not keep it.
    two.dispose();
    await vi.advanceTimersByTimeAsync(0);
    expect(locks.holders.size).toBe(0);
    one.setCanPlay(true);
    one.setCanPlay(false);
    await vi.advanceTimersByTimeAsync(0);
    expect([one.isSpeaker(), locks.holders.size, locks.waiting(SPEAKER_LOCK)]).toEqual([false, 0, 0]);
  });

  it('the desktop application asks nobody, though its page has locks and channels too', async () => {
    const { manager } = fakeLocks();
    const request = vi.spyOn(manager, 'request');
    const election = createElection({ desktop: true, locks: manager, BroadcastChannel: fakeBroadcast(), id: 'window', now: () => Date.now() });
    expect([election.mode, election.isSpeaker()]).toEqual(['desktop', true]);
    election.setCanPlay(true);
    election.clicked();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(request).not.toHaveBeenCalled();
  });

  it('without locks the tab clicked last among those that can play plays', async () => {
    expect(electFrom([{ id: 'b', canPlay: true, clickedAt: 0 }, { id: 'a', canPlay: true, clickedAt: 0 }])).toBe('a');
    expect(electFrom([{ id: 'a', canPlay: true, clickedAt: 5 }, { id: 'b', canPlay: true, clickedAt: 9 }, { id: 'c', canPlay: false, clickedAt: 12 }])).toBe('b');
    expect(electFrom([{ id: 'b', canPlay: false, clickedAt: 9 }, { id: 'a', canPlay: false, clickedAt: 0 }])).toBe('b');

    // Plain HTTP: no Web Locks, a heartbeat over a BroadcastChannel instead.
    const Channel = fakeBroadcast();
    const storage = fakeStorage();
    const tab = (id: string, allowed: boolean) =>
      screenHarness({
        allowed,
        storage,
        election: createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id, now: () => Date.now() }),
      });
    const a = tab('a', true);
    const b = tab('b', true);
    const c = tab('c', false);
    for (const screen of [a, b, c]) screen.start();
    expect(a.election.mode).toBe('broadcast');
    a.click();
    await vi.advanceTimersByTimeAsync(1_000);
    b.click();
    await vi.advanceTimersByTimeAsync(1_000);
    // Clicked last, but its sound cannot play.
    c.click();
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 1_000);
    expect([a, b, c].map((screen) => screen.election.isSpeaker())).toEqual([false, true, false]);

    const alert = firing();
    for (const screen of [a, b, c]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect([a.sirens(), b.sirens(), c.sirens()]).toEqual([0, 1, 0]);

    // The tab that played goes away; after its heartbeat is missed, the other one that can play takes over.
    b.runtime.dispose();
    await vi.advanceTimersByTimeAsync(4_000);
    expect(a.election.isSpeaker()).toBe(true);
  });

  it('without locks the tab clicked last plays also after the clock was set back an hour', async () => {
    const Channel = fakeBroadcast();
    const [a, b] = ['a', 'b'].map((id) => createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id, now: () => Date.now() }));
    for (const tab of [a!, b!]) tab.setCanPlay(true);
    b!.clicked();
    vi.setSystemTime(T0 - 3_600_000);
    a!.clicked();
    expect([a!.isSpeaker(), b!.isSpeaker()]).toEqual([true, false]);
    b!.clicked();
    expect([a!.isSpeaker(), b!.isSpeaker()]).toEqual([false, true]);
    for (const tab of [a!, b!]) tab.dispose();
  });

  it('a tab that takes over does not replay what another tab played', async () => {
    const { tab } = tabsWithLocks();
    const one = tab('one');
    const two = tab('two');
    one.start();
    two.start();
    one.click();
    await vi.advanceTimersByTimeAsync(0);
    const alert = firing({ notified_at: T0 });
    for (const screen of [one, two]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect([one.sirens(), two.sirens()]).toEqual([1, 0]);

    // The second tab is clicked and takes over in the middle of slot 0, which the first already played.
    two.click();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(two.election.isSpeaker()).toBe(true);
    expect([one.sirens(), two.sirens()]).toEqual([1, 0]);
    expect(two.lines()[0]?.status).toBe('Rang here 1 of 10 times · just now');
    // Slot 1 is the new speaker's.
    await vi.advanceTimersByTimeAsync(30_000);
    expect([one.sirens(), two.sirens()]).toEqual([1, 1]);
  });

  it('where the browser refuses its locks to the page, the tabs elect without them', async () => {
    // Site data blocked: the API is there, and every request is refused at once.
    const request = vi.fn(async () => {
      throw new DOMException('Access to the Locks API is denied in this context.', 'SecurityError');
    });
    const locks = { request, query: async () => ({ held: [], pending: [] }) } as unknown as LockManager;
    const Channel = fakeBroadcast();
    const tab = (id: string, BroadcastChannelApi: typeof BroadcastChannel | undefined) =>
      createElection({ desktop: false, locks, BroadcastChannel: BroadcastChannelApi, id, now: () => Date.now() });
    const changes = vi.fn();
    const a = tab('a', Channel);
    const b = tab('b', Channel);
    a.subscribe(changes);
    for (const election of [a, b]) election.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(request).toHaveBeenCalledTimes(2);
    expect([a.mode, b.mode]).toEqual(['broadcast', 'broadcast']);
    expect([a.isSpeaker(), b.isSpeaker()]).toEqual([true, false]);
    // What each could play was known before the browser refused, and is not lost.
    expect([await a.playsElsewhere(), await b.playsElsewhere()]).toEqual([false, true]);
    expect(changes).toHaveBeenCalled();
    b.clicked();
    expect([a.isSpeaker(), b.isSpeaker()]).toEqual([false, true]);

    // And without a channel either, or with one that is refused as well, every tab plays.
    class Refused {
      constructor() {
        throw new DOMException('denied', 'SecurityError');
      }
    }
    for (const Api of [undefined, Refused as unknown as typeof BroadcastChannel]) {
      const alone = tab('c', Api);
      alone.setCanPlay(true);
      await vi.advanceTimersByTimeAsync(0);
      expect([alone.mode, alone.isSpeaker()]).toEqual(['every_tab', true]);
    }
  });

  it('a page elects with what its browser has, and tells the other tabs when it is closed', async () => {
    const locks = fakeLocks();
    vi.stubGlobal('window', new EventTarget());
    vi.stubGlobal('navigator', { locks: locks.manager });
    const secure = browserElection(false);
    secure.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(0);
    expect([secure.mode, secure.isSpeaker(), locks.holders.has(SPEAKER_LOCK)]).toEqual(['locks', true, true]);
    secure.dispose();

    // Over plain HTTP a page has no locks, and is given no id for the asking.
    vi.stubGlobal('navigator', {});
    vi.stubGlobal('crypto', {});
    const Channel = fakeBroadcast();
    vi.stubGlobal('BroadcastChannel', Channel);
    const pages = [browserElection(false), browserElection(false)];
    for (const page of pages) page.setCanPlay(true);
    expect(pages.map((page) => page.mode)).toEqual(['broadcast', 'broadcast']);
    expect(pages.filter((page) => page.isSpeaker())).toHaveLength(1);
    pages[1]?.dispose();
    const staying = createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id: 'staying', now: () => Date.now() });
    staying.setCanPlay(true);
    expect([pages[0]?.isSpeaker(), staying.isSpeaker()]).toEqual([true, false]);
    window.dispatchEvent(new Event('pagehide'));
    expect(staying.isSpeaker()).toBe(true);
    for (const page of [pages[0], staying]) page?.dispose();
  });

  it('two hidden tabs whose timers run once a minute know each other, and only one is the speaker throughout', async () => {
    const set = globalThis.setInterval;
    vi.stubGlobal('setInterval', (callback: () => void) => set(callback, 60_000));
    const Channel = fakeBroadcast({ later: true });
    const speakers = (): string[] => tabs.filter((tab) => tab.election.isSpeaker()).map((tab) => tab.id);
    const seen: string[][] = [];
    const tabs: { id: string; election: Election }[] = ['a', 'b', 'c'].map((id) => {
      const election = createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id, now: () => Date.now() });
      election.subscribe(() => seen.push(speakers()));
      return { id, election };
    });
    for (const { election } of tabs) election.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(10);
    tabs[2]?.election.clicked();
    await vi.advanceTimersByTimeAsync(0);
    expect(speakers()).toEqual(['c']);
    // One just opened knows at once that another tab plays, and asks for no click.
    const opened = createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id: 'opened', now: () => Date.now() });
    await vi.advanceTimersByTimeAsync(10);
    expect([opened.isSpeaker(), await opened.playsElsewhere()]).toEqual([false, true]);
    opened.dispose();
    seen.length = 0;
    for (let minute = 0; minute < 5; minute += 1) await vi.advanceTimersByTimeAsync(60_000);
    expect(speakers()).toEqual(['c']);
    // Not for a moment did another one take itself for the speaker.
    expect(seen).toEqual([]);
    vi.unstubAllGlobals();
  });

  it('a hidden tab that plays is known to the tab in front, though its own timer runs once a minute', async () => {
    const set = globalThis.setInterval;
    const Channel = fakeBroadcast();
    const tab = (id: string) => createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id, now: () => Date.now() });
    vi.stubGlobal('setInterval', (callback: () => void) => set(callback, 60_000));
    const hidden = tab('hidden');
    vi.unstubAllGlobals();
    const front = tab('front');
    for (const election of [hidden, front]) election.setCanPlay(true);
    await vi.advanceTimersByTimeAsync(10);
    hidden.clicked();
    // By its own heartbeat alone it would be taken for gone within seconds, and both would play.
    const changed = vi.fn();
    front.subscribe(changed);
    await vi.advanceTimersByTimeAsync(5 * 60_000);
    expect([hidden.isSpeaker(), front.isSpeaker()]).toEqual([true, false]);
    expect(changed).not.toHaveBeenCalled();
    for (const election of [hidden, front]) election.dispose();
  });

  it('a tab that is closed tells the others, and one that vanished is found out by its silence', async () => {
    const Channel = fakeBroadcast();
    let leave: () => void = () => {};
    const tab = (id: string, onLeave?: (callback: () => void) => () => void) =>
      createElection({ desktop: false, locks: undefined, BroadcastChannel: Channel, id, now: () => Date.now(), onLeave });
    const staying = tab('b');
    const closed = tab('a', (callback) => {
      leave = callback;
      return () => {};
    });
    for (const election of [staying, closed]) election.setCanPlay(true);
    expect([staying.isSpeaker(), closed.isSpeaker()]).toEqual([false, true]);
    const told = vi.fn();
    staying.subscribe(told);
    leave();
    expect(staying.isSpeaker()).toBe(true);
    expect(told).toHaveBeenCalledTimes(1);
    closed.dispose();

    // A crash says nothing.
    const crashed = new Channel('nocturne.screen');
    crashed.postMessage({ id: '0', canPlay: true, clickedAt: Date.now() });
    expect(staying.isSpeaker()).toBe(false);
    // Busy for some seconds is not gone.
    await vi.advanceTimersByTimeAsync(3_400);
    expect(staying.isSpeaker()).toBe(false);
    await vi.advanceTimersByTimeAsync(2_600);
    expect(staying.isSpeaker()).toBe(true);
    staying.dispose();
  });
});
