// @vitest-environment happy-dom
/**
 * The strip, the acknowledgement dialog and the live regions, rendered, over
 * a running screen whose engine, audio and timers are stand-ins. What is
 * asserted is what a person sees and what is sent: the alert named before
 * the first tone, nothing acknowledged without asking, no press honoured on a
 * line that just changed, and what a screen reader is told.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { rpcQueryKey } from '@/api/hooks';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Alert } from '@/api/types/monitor';
import { useToasts } from '@/design/Toast/toasts';
import { AckDialog, useAckTarget } from './AckDialog';
import { readSilenced } from './memory';
import { firing, screenHarness, T0, type Harness, type HarnessOptions } from './harness.fixture';
import { LiveRegions } from './LiveRegions';
import { DEFAULT_PREFS, getThisScreen, setThisScreen } from './prefs';
import { useStrip } from './runtime';
import { Strip } from './Strip';

const engine = vi.hoisted(() => ({
  calls: [] as { method: string; params: unknown }[],
  /** What each method answers; anything else answers `{}`. An `Error` is refused with. */
  answers: {} as Record<string, unknown>,
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (answer instanceof Error) throw answer;
    return answer ?? {};
  },
  subscribe: () => () => {},
}));

let root: Root | null = null;
let host: HTMLElement | null = null;
let screen: Harness | null = null;
let queries = createQueryClient();

const strip = () => document.querySelector<HTMLElement>('section[aria-label="Alerts that need attention"]');
const list = () => document.querySelector<HTMLElement>('[role="dialog"][aria-label="Ringing on this screen"]');
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"][aria-modal="true"]');

let address = '';
function Address() {
  const { pathname, search } = useLocation();
  address = pathname + search;
  return null;
}

function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll('button')].find((candidate) => candidate.textContent?.trim() === name);
  if (!found) throw new Error(`no button "${name}" in: ${within instanceof HTMLElement ? within.textContent : 'the page'}`);
  return found;
}

async function startScreen(options: HarnessOptions = { desktop: true }, off: string | null = null): Promise<Harness> {
  const started = screenHarness({ ...options, store: useStrip });
  screen = started;
  started.start();
  await act(() => vi.advanceTimersByTimeAsync(0));
  queries = createQueryClient();
  act(() =>
    root?.render(
      <QueryClientProvider client={queries}>
        <MemoryRouter>
          <Strip runtime={started.runtime} monitoringOff={off} />
          <AckDialog runtime={started.runtime} />
          <LiveRegions />
          <Address />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  return started;
}

async function announce(alert: Alert, wait = 0): Promise<void> {
  act(() => screen?.announce(alert));
  await act(() => vi.advanceTimersByTimeAsync(wait));
}

function type(field: HTMLTextAreaElement | HTMLInputElement, text: string): void {
  const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')?.set;
  act(() => {
    setter?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  vi.setSystemTime(T0);
  engine.calls = [];
  engine.answers = {};
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  setThisScreen({ ...DEFAULT_PREFS });
  screen?.runtime.dispose();
  screen = null;
  useAckTarget.setState({ alert: null });
  useToasts.setState({ toasts: [] });
  localStorage.clear();
  host?.remove();
  for (const node of [...document.body.childNodes]) node.remove();
  vi.useRealTimers();
});

describe('the strip', () => {
  it('the strip names the alert before the first tone', async () => {
    const started = await startScreen();
    expect(strip()).toBeNull();
    let seenAtFirstTone: string | null = null;
    started.audio.watchNotes(() => {
      seenAtFirstTone ??= strip()?.textContent ?? '';
    });

    await announce(firing({ title: 'Core switch is not answering', device: 'CORE-SW1', lab: true }), 2_000);
    expect(started.sirens()).toBe(1);
    expect(seenAtFirstTone).toContain('Core switch is not answering');
    expect(seenAtFirstTone).toContain('CORE-SW1');
    expect(seenAtFirstTone).toContain('Critical');
    expect(seenAtFirstTone).toContain('LAB');
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times · just now');
  });

  it('acknowledging from the strip asks first and sends the note', async () => {
    await startScreen();
    const alert = firing({ title: 'Core switch is not answering' });
    await announce(alert, 1_000);

    act(() => button('Acknowledge…', strip()!).click());
    expect(dialog()?.textContent).toContain('Core switch is not answering');
    expect(dialog()?.textContent).toContain('Every screen stops ringing for it, and everybody can see that somebody has it.');
    expect(engine.calls).toEqual([]);

    // Escape and Cancel acknowledge nothing.
    act(() => void document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    expect(dialog()).toBeNull();
    act(() => button('Acknowledge…', strip()!).click());
    act(() => button('Cancel', dialog()!).click());
    expect(dialog()).toBeNull();
    expect(engine.calls).toEqual([]);

    act(() => button('Acknowledge…', strip()!).click());
    type(dialog()!.querySelector('textarea')!, '  on it, replacing the PSU  ');
    await act(async () => {
      button('Acknowledge', dialog()!).click();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(engine.calls).toEqual([{ method: 'alerts.ack', params: { id: alert.id, note: 'on it, replacing the PSU', seen: null } }]);
    expect(dialog()).toBeNull();
    expect(useToasts.getState().toasts).toMatchObject([{ title: 'Acknowledged' }]);

    // No note is no note, not an empty one.
    const other = firing();
    await announce(other, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    type(dialog()!.querySelector('textarea')!, '  ');
    await act(async () => {
      button('Acknowledge', dialog()!).click();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(engine.calls[1]).toEqual({ method: 'alerts.ack', params: { id: other.id, seen: null } });
  });

  it('while its own answer is on the way the dialog stays as it is, and one that comes late touches nothing opened since', async () => {
    const started = await startScreen();
    const summary = rpcQueryKey('alerts.summary');
    queries.setQueryData(summary, { open: 1 });
    /** Presses Acknowledge for `alert`, whose answer comes when what this returns is called. */
    const answers = async (alert: Alert): Promise<() => Promise<void>> => {
      let arrive = () => {};
      engine.answers['alerts.ack'] = new Promise((resolve) => (arrive = () => resolve({})));
      await announce(alert, 1_000);
      act(() => button('Acknowledge…', strip()!).click());
      // A double click sends it once.
      for (let press = 0; press < 2; press += 1) {
        act(() => button('Acknowledge', dialog()!).click());
        await act(() => vi.advanceTimersByTimeAsync(80));
      }
      // The engine has said it to every screen before it answers the one that asked.
      act(() => started.change({ ...alert, state: 'acknowledged', acked_at: Date.now() }));
      expect(dialog()?.textContent).toContain('Acknowledge this alert?');
      return () =>
        act(async () => {
          arrive();
          await vi.advanceTimersByTimeAsync(0);
        });
    };
    const first = await answers(firing());
    expect(engine.calls.map(({ method }) => method)).toEqual(['alerts.ack']);
    expect(queries.getQueryState(summary)?.isInvalidated).toBe(false);
    await first();
    expect(dialog()).toBeNull();
    expect(queries.getQueryState(summary)?.isInvalidated).toBe(true);

    const late = await answers(firing());
    act(() => button('Cancel', dialog()!).click());
    await announce(firing({ title: 'Uplink errors' }), 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    await late();
    expect(dialog()?.textContent).toContain('Uplink errors');
    expect(button('Acknowledge', dialog()!).disabled).toBe(false);
  });

  it('an acknowledgement silences this screen as soon as the engine has answered, though the event stream says nothing', async () => {
    const started = await startScreen();
    /** Announces an alert, lets its siren begin and presses Acknowledge; the caller says what the engine answers. */
    const press = async (answer: unknown) => {
      engine.answers['alerts.ack'] = answer;
      await announce(firing(), 2_500);
      act(() => button('Acknowledge…', strip()!).click());
      await act(async () => {
        button('Acknowledge', dialog()!).click();
        await vi.advanceTimersByTimeAsync(0);
      });
    };
    await press({});
    expect([strip(), dialog()]).toEqual([null, null]);
    await act(() => vi.advanceTimersByTimeAsync(3 * 60_000));
    expect(started.sirens()).toBe(1);

    // Also when the dialog was closed before the answer came.
    let arrive = () => {};
    await press(new Promise((resolve) => (arrive = () => resolve({}))));
    act(() => button('Cancel', dialog()!).click());
    expect(strip()).not.toBeNull();
    await act(async () => {
      arrive();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(strip()).toBeNull();

    // And when it is over already: the engine refuses, and what is firing is read again.
    engine.answers['alerts.get'] = { state: 'resolved' };
    await press(new RpcError('conflict', 'that alert has already resolved; there is nothing to acknowledge', undefined));
    expect(strip()).toBeNull();
    expect(dialog()?.textContent).toContain('This alert has just resolved, so there is nothing to acknowledge.');
    expect(dialog()?.querySelector('[role="alert"]')).toBeNull();
  });

  it('an acknowledgement that fails after its dialog was closed is not lost without a word', async () => {
    await startScreen();
    const refusal = async (error: RpcError) => {
      let refuse = () => {};
      engine.answers['alerts.ack'] = new Promise((_, reject) => (refuse = () => reject(error)));
      await announce(firing({ title: 'Core switch is not answering' }), 1_000);
      act(() => button('Acknowledge…', strip()!).click());
      act(() => button('Acknowledge', dialog()!).click());
      act(() => button('Cancel', dialog()!).click());
      await act(async () => {
        refuse();
        await vi.advanceTimersByTimeAsync(0);
      });
      return useToasts.getState().toasts.map(({ tone, title, description }) => [tone, title, description]);
    };
    // Somebody else was first, or it is over: nobody has to do anything, and the strip lets go of it.
    expect(await refusal(new RpcError('conflict', 'that alert has already resolved', undefined))).toEqual([]);
    expect(strip()).toBeNull();
    expect(await refusal(new RpcError('unavailable', 'Nocturne cannot be reached', undefined))).toEqual([
      ['error', 'Not acknowledged: Core switch is not answering', 'Nocturne cannot be reached'],
    ]);
    expect(strip()).not.toBeNull();
  });

  it('a press in the half second after the line changed does nothing', async () => {
    const started = await startScreen();
    const first = firing({ severity: 'high', title: 'Uplink errors' });
    await announce(first, 1_000);
    expect(strip()?.textContent).toContain('Uplink errors');

    // A worse alert takes the line just as the person presses where the old one was.
    const worse = firing({ severity: 'critical', title: 'Core switch is not answering' });
    await announce(worse);
    expect(strip()?.textContent).toContain('Core switch is not answering');
    act(() => button('Silence here', strip()!).click());
    act(() => button('Acknowledge…', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({});
    expect(useAckTarget.getState().alert).toBeNull();

    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [worse.id]: 'silenced' });
    // The line now offers to take it off this screen, after its own half second.
    await act(() => vi.advanceTimersByTimeAsync(600));
    expect(button('Dismiss here', strip()!)).toBeTruthy();
  });

  it('nor does one on buttons that something beside the line has just pushed aside', async () => {
    const started = await startScreen();
    const core = firing({ severity: 'critical', title: 'Core switch is not answering' });
    await announce(core, 1_000);
    // The line stays what it was, and a button comes after it.
    await announce(firing({ severity: 'high' }));
    expect(strip()?.textContent).toContain('1 more needs attention');
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({});
    await act(() => vi.advanceTimersByTimeAsync(3_000));
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [core.id]: 'silenced' });

    // Twelve sounds in a minute are the most, and those two were one: the next is counted there instead.
    for (let index = 0; index < 11; index += 1) await announce(firing({ severity: 'high' }), 3_000);
    await announce(firing({ severity: 'high' }), 1_900);
    expect(strip()?.textContent).not.toContain('made no sound');
    await act(() => vi.advanceTimersByTimeAsync(200));
    expect(strip()?.textContent).toContain('1 alert made no sound: too many at once');
    // Where the window is narrow the alert's name needs the room of the reason, which is the tooltip then.
    expect(strip()?.querySelector('[title="1 alert made no sound: too many at once"] > span')?.textContent).toBe(': too many at once');
    act(() => button('Dismiss here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [core.id]: 'silenced' });
    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('Dismiss here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [core.id]: 'dismissed' });
  });

  it("critical lines are announced assertively with the strip's words and never the detail", async () => {
    await startScreen();
    const assertive = () => document.querySelector('[aria-live="assertive"]');
    const polite = () => document.querySelector('[aria-live="polite"]');
    // Rendered once, empty, before anything rings; no role a page's error search would find.
    expect(assertive()?.textContent).toBe('');
    expect(polite()?.textContent).toBe('');
    for (const region of [assertive(), polite()]) {
      expect(region?.getAttribute('role')).toBeNull();
      expect(region?.getAttribute('aria-atomic')).toBe('true');
      // Heard, and not seen a second time below the page.
      expect(region?.className).toBe('visually-hidden');
    }

    await announce(
      firing({
        severity: 'critical',
        title: 'Core switch is not answering',
        device: 'CORE-SW1',
        detail: 'DETAIL-MARK: no reply from 10.9.9.9',
        instance: 'INSTANCE-MARK',
      }),
    );
    expect(assertive()?.textContent).toBe('Critical alert: Core switch is not answering, CORE-SW1');
    expect(polite()?.textContent).toBe('');
    expect(document.body.textContent).not.toContain('DETAIL-MARK');
    expect(document.body.textContent).not.toContain('INSTANCE-MARK');
    expect(document.querySelectorAll('[role="alert"]')).toHaveLength(0);

    await announce(firing({ severity: 'medium', title: 'Fan speed high', device: 'AS1' }));
    expect(polite()?.textContent).toBe('Medium alert: Fan speed high, AS1');
    expect(assertive()?.textContent).toBe('');

    // The next alert in the same words is said as well: a screen reader reads what is new in the page.
    const said = polite()?.firstChild;
    await announce(firing({ severity: 'medium', title: 'Fan speed high', device: 'AS1' }));
    expect(polite()?.textContent).toBe('Medium alert: Fan speed high, AS1');
    expect(polite()?.firstChild).not.toBe(said);
    await announce(firing({ severity: 'high', title: 'Uplink errors', device: null }));
    expect(assertive()?.textContent).toBe('High alert: Uplink errors');
  });

  it('what was announced is not left behind for a screen reader to find when it is long over', async () => {
    const started = await startScreen();
    const said = () => [...document.querySelectorAll('[aria-live]')].map((region) => region.textContent).join('');
    const alert = firing({ title: 'Core switch is not answering', device: null });
    await announce(alert, 5_000);
    expect(said()).toBe('Critical alert: Core switch is not answering');
    await act(() => vi.advanceTimersByTimeAsync(6_000));
    expect(said()).toBe('');
    // The next is said for as long as the first was.
    act(() => started.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved'));
    await act(() => vi.advanceTimersByTimeAsync(5_000));
    expect(said()).toBe('Resolved: Core switch is not answering');
  });

  it("every button of the strip says which alert it is for, and the dialog's first field does", async () => {
    await startScreen();
    await announce(firing({ title: 'Core switch is not answering', device: 'CORE-SW1' }), 1_000);
    const describes = (element: Element | null) =>
      (element?.getAttribute('aria-describedby') ?? '').split(' ').map((id) => document.getElementById(id)?.textContent).join(' ');
    for (const name of ['Acknowledge…', 'Silence here', 'Open']) {
      expect(describes(button(name, strip()!)), name).toContain('CriticalCore switch is not answeringCORE-SW1');
    }
    act(() => button('Acknowledge…', strip()!).click());
    // The focus opens on the note, so that is all a screen reader says by itself.
    expect(describes(dialog()!.querySelector('textarea'))).toContain('CriticalCore switch is not answeringCORE-SW1');
  });

  it('a name in Arabic keeps its own direction, so that a narrow window cuts its end and not its beginning', async () => {
    await startScreen();
    const names = { title: 'الجهاز لا يستجيب', device: 'محول المبنى الرئيسي' };
    await announce(firing(names), 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    for (const place of [strip()!, dialog()!]) {
      const own = [...place.querySelectorAll('[dir="auto"]')].map((element) => element.textContent);
      expect(own).toEqual([names.title, names.device]);
    }
  });

  it('says how bad it is with an icon and a word, never with a colour alone', async () => {
    await startScreen();
    const marks: Element[] = [];
    for (const severity of ['info', 'low', 'medium', 'high', 'critical'] as const) {
      await announce(firing({ severity }), 100);
      marks.push(strip()!.querySelector('[data-tone]')!.cloneNode(true) as Element);
    }
    expect(marks.map((mark) => mark.textContent)).toEqual(['Info', 'Low', 'Medium', 'High', 'Critical']);
    const [info, low, medium, high, critical] = marks.map((mark) => mark.querySelector('svg')?.innerHTML);
    expect([low, medium]).toEqual([info, high]);
    expect(new Set([undefined, info, high, critical]).size).toBe(4);
  });

  it('marks a simulated device as one and a real one not, and keeps in reach the words a narrow window cuts', async () => {
    await startScreen();
    await announce(firing({ severity: 'high', title: 'Uplink errors on the far side', device: 'AS1' }));
    expect(strip()?.textContent).not.toContain('LAB');
    for (const words of ['Uplink errors on the far side', 'AS1', 'Ringing']) {
      expect(strip()?.querySelector(`[title="${words}"]`)?.textContent).toBe(words);
    }
    await announce(firing({ title: 'Core switch is not answering', device: 'R1', lab: true }));
    expect(strip()?.querySelector('[data-lab]')?.textContent).toBe('CriticalCore switch is not answeringR1LABRinging');
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    act(() => button('Acknowledge…', strip()!).click());
    expect(dialog()?.textContent).toContain('CriticalCore switch is not answeringR1LAB');
  });

  it('a press that began on another line does nothing, however long it was held', async () => {
    const started = await startScreen();
    await announce(firing({ severity: 'high', title: 'Uplink errors' }), 1_000);
    const press = (target: Element) => target.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    const release = (target: Element, detail = 1) => target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail }));

    act(() => void press(button('Silence here', strip()!)));
    const worse = firing({ severity: 'critical', title: 'Core switch is not answering' });
    await announce(worse, 2_000);
    // The same button is another alert's now, and has been for two seconds.
    act(() => void release(button('Silence here', strip()!)));
    expect(readSilenced(started.storage)).toEqual({});
    act(() => {
      press(button('Silence here', strip()!));
      release(button('Silence here', strip()!));
    });
    expect(readSilenced(started.storage)).toEqual({ [worse.id]: 'silenced' });

    // One let go beside the button is over: the next, from the keyboard, counts for the alert it is on.
    act(() => void press(button('Dismiss here', strip()!)));
    const worst = firing({ severity: 'critical', title: 'The core has lost its power' });
    await announce(worst, 1_000);
    act(() => void release(button('Silence here', strip()!), 0));
    expect(readSilenced(started.storage)).toEqual({ [worse.id]: 'silenced', [worst.id]: 'silenced' });
    // And so does a click with no press before it, as some assistive software makes one.
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    act(() => {
      press(button('Dismiss here', strip()!));
      release(button('Dismiss here', strip()!));
    });
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    act(() => void release(button('Dismiss here', strip()!)));
    expect(readSilenced(started.storage)).toEqual({ [worse.id]: 'dismissed', [worst.id]: 'dismissed' });
  });

  it('an alert storm takes away neither Mute here nor the list, only the buttons of the line that changed', async () => {
    const started = await startScreen();
    await announce(firing({ severity: 'high', title: 'Uplink errors' }), 1_000);
    // One every fifth of a second, each on the line in place of the last.
    const another = () => announce(firing({ severity: 'critical' }), 200);
    await another();
    act(() => button('Mute here', strip()!).click());
    await another();
    const choice = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent === 'For 15 minutes');
    act(() => choice?.click());
    expect(getThisScreen().muted_until).toBe(Date.now() + 15 * 60_000);
    await another();
    act(() => button('3 more need attention', strip()!).click());
    expect(list()?.querySelectorAll('li')).toHaveLength(4);
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({});
  });

  it('Mute here lasts as long as it says, and offers the way back', async () => {
    await startScreen();
    await announce(firing(), 1_000);
    // Where the window is narrow a quiet button shows its icon alone, and its words are its tooltip.
    expect(button('Mute here', strip()!).title).toBe('Mute here');
    const items = () => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    const choose = (label: string) => {
      act(() => button('Mute here', strip()!).click());
      const menu = document.querySelector('[role="menu"]');
      expect(menu?.getAttribute('aria-label')).toBe('Mute this screen');
      expect(menu?.textContent).toContain('Sound and speech on this screen only');
      const choice = items().find((item) => item.textContent === label);
      expect(items().some((item) => item.textContent === 'Unmute this screen')).toBe(getThisScreen().muted_until !== null);
      if (!choice) throw new Error(`"${label}" is not among: ${items().map((item) => item.textContent).join(', ')}`);
      act(() => choice.click());
    };
    for (const [label, minutes] of [
      ['For 15 minutes', 15],
      ['For an hour', 60],
      ['For four hours', 240],
    ] as const) {
      choose(label);
      expect(getThisScreen().muted_until).toBe(Date.now() + minutes * 60_000);
      choose('Unmute this screen');
      expect(getThisScreen().muted_until).toBeNull();
    }
    choose('Until unmuted');
    expect(getThisScreen().muted_until).toBe('manual');
  });

  it('in the list, a press counts on a row that stayed where it was and not on one that has just moved', async () => {
    const started = await startScreen();
    const core = firing({ severity: 'critical', title: 'Core switch is not answering' });
    const fan = firing({ severity: 'medium', title: 'Fan speed high' });
    for (const alert of [core, fan]) await announce(alert, 1_000);
    act(() => button('1 more needs attention', strip()!).click());
    const row = (title: string) => [...list()!.querySelectorAll('li')].find((item) => item.textContent?.includes(title))!;
    await act(() => vi.advanceTimersByTimeAsync(600));
    await announce(firing({ severity: 'high', title: 'Uplink errors' }));
    act(() => button('Silence here', row('Fan speed high')).click());
    act(() => button('Silence here', row('Core switch')).click());
    expect(readSilenced(started.storage)).toEqual({ [core.id]: 'silenced' });
    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('Silence here', row('Fan speed high')).click());
    expect(readSilenced(started.storage)).toEqual({ [core.id]: 'silenced', [fan.id]: 'silenced' });
  });

  it("this computer's clock set back does not keep the presses away", async () => {
    const started = await startScreen();
    const alert = firing();
    await announce(alert, 1_000);
    vi.setSystemTime(Date.now() - 3_600_000);
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [alert.id]: 'silenced' });
  });

  it('counts only what still needs attention, and lists every alert with its own actions', async () => {
    const started = await startScreen();
    const core = firing({ severity: 'critical', title: 'Core switch is not answering' });
    const uplink = firing({ severity: 'high', title: 'Uplink errors' });
    const fan = firing({ severity: 'high', title: 'Fan speed high' });
    await announce(core);
    expect(strip()?.textContent).not.toContain('more need');
    await announce(uplink);
    expect(button('1 more needs attention', strip()!)).toBeTruthy();
    await announce(fan, 1_000);
    act(() => started.change({ ...uplink, state: 'resolved', resolved_at: Date.now() }, 'resolved'));
    // Resolved is not something that needs attention, though it is in the list for its ten seconds.
    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('1 more needs attention', strip()!).click());
    const rows = () => [...(list()?.querySelectorAll('li') ?? [])];
    expect(rows().map((row) => row.textContent)).toEqual([
      expect.stringContaining('Core switch is not answering'),
      expect.stringContaining('Fan speed high'),
      expect.stringContaining('Uplink errors'),
    ]);
    expect(rows()[2]?.querySelector('[id] > [data-tone="ok"]')?.textContent).toBe('Resolved');
    expect(rows().map((row) => row.getAttribute('data-tone'))).toEqual(['crit', 'crit', 'ok']);
    expect(rows().map((row) => [...row.querySelectorAll('button')].map((found) => found.textContent))).toEqual([
      ['Acknowledge…', 'Silence here', 'Open'],
      ['Acknowledge…', 'Silence here', 'Open'],
      ['Open'],
    ]);
    /** Each button says which alert it is for. */
    const eachSaysWhich = () => {
      for (const row of rows()) {
        const said = [...row.querySelectorAll('button')].map((found) => found.getAttribute('aria-describedby') ?? '');
        expect(said.map((id) => row.contains(document.getElementById(id)))).toEqual(said.map(() => true));
      }
      expect(document.getElementById(button('Open', rows()[1]!).getAttribute('aria-describedby') ?? '')?.textContent).toContain('Fan speed high');
    };
    eachSaysWhich();
    act(() => button('Silence here', rows()[1]!).click());
    expect(readSilenced(started.storage)).toEqual({ [fan.id]: 'silenced' });
    expect(button('Dismiss here', rows()[1]!)).toBeTruthy();
    eachSaysWhich();

    // Open closes the list and shows the alert where it lives.
    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('Open', rows()[1]!).click());
    expect(list()).toBeNull();
    expect(address).toBe(`/monitoring/alerts?alert=${fan.id}`);

    // With one alert left and one just over, the button says that.
    act(() => started.change({ ...fan, state: 'resolved', resolved_at: Date.now() }));
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(strip()?.textContent).toContain('1 resolved');
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    expect(strip()?.textContent).not.toContain('resolved');
    expect(strip()?.textContent).toContain('Core switch is not answering');

    // Two that are over are not said to ring.
    const last = firing({ severity: 'high', title: 'Fan speed high' });
    await announce(last);
    for (const alert of [core, last]) act(() => started.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved'));
    act(() => button('1 resolved', strip()!).click());
    expect(list()).toBeNull();
    expect(document.querySelector('[role="dialog"] h2')?.textContent).toBe('Resolved a moment ago');
  });

  it('the dialog says that somebody else answered, and does not answer over them', async () => {
    const started = await startScreen();
    const alert = firing({ title: 'Core switch is not answering' });
    await announce(alert, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    type(dialog()!.querySelector('textarea')!, 'half a no');
    // Another alert, and its end, change nothing for the one that is being answered.
    const other = firing();
    await announce(other, 1_000);
    act(() => started.change({ ...other, state: 'resolved', resolved_at: Date.now() }));
    expect(button('Acknowledge', dialog()!).disabled).toBe(false);
    expect(dialog()?.textContent).not.toContain('Already answered');
    const answered = { ...alert, state: 'acknowledged' as const, acked_at: Date.now(), ack_note: 'replacing the PSU' };
    engine.answers['alerts.get'] = answered;
    await act(async () => {
      started.change(answered);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(dialog()?.textContent).toContain('Core switch is not answering');
    expect(dialog()?.textContent).toContain('Somebody acknowledged this just now: “replacing the PSU”.');
    expect(dialog()?.textContent).toContain('Already answered');
    expect(dialog()?.textContent).not.toContain('Every screen stops ringing');
    expect(engine.calls).toEqual([{ method: 'alerts.get', params: { id: alert.id } }]);
    expect(() => button('Acknowledge', dialog()!)).toThrow();
    await act(() => vi.advanceTimersByTimeAsync(500));
    act(() => [...dialog()!.querySelectorAll('button')].find((found) => found.textContent === 'Close')?.click());
    expect(dialog()).toBeNull();
    expect(engine.calls.filter((call) => call.method === 'alerts.ack')).toEqual([]);
    // The next one starts with an empty note, and says what the field is.
    const next = firing();
    await announce(next, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    expect(dialog()?.querySelector('textarea')?.value).toBe('');
    expect(dialog()?.querySelector('textarea')?.labels?.[0]?.textContent).toBe('Note');

    // It resolves; and once more, while the engine cannot say which of the two it was.
    const ends = async (alert: Alert, answer: unknown) => {
      engine.answers['alerts.get'] = answer;
      await act(async () => {
        started.change({ ...alert, state: 'resolved', resolved_at: Date.now() }, 'resolved');
        await vi.advanceTimersByTimeAsync(0);
      });
      return dialog()?.querySelector('[role="status"]')?.textContent;
    };
    expect(await ends(next, { ...next, state: 'resolved' })).toBe('This alert has just resolved, so there is nothing to acknowledge.');
    act(() => button('Close', dialog()!).click());
    const last = firing();
    await announce(last, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    expect(await ends(last, new Error('the engine is busy'))).toBe(
      'This alert has just been acknowledged or has resolved, so there is nothing to acknowledge.',
    );
  });

  it('what is typed when somebody else answers goes nowhere, not to the page and not to a button', async () => {
    const started = await startScreen();
    const alert = firing();
    await announce(alert, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    act(() => dialog()!.querySelector('textarea')!.focus());
    await act(async () => {
      started.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(document.activeElement).toBe(dialog()!.querySelector('[role="status"]'));
  });

  it('an answer that came second is told whose was first, when and with what note, and not that something failed', async () => {
    const refusedWith = async (details: unknown) => {
      engine.answers['alerts.ack'] = new RpcError('conflict', 'the alert is acknowledged already', details);
      const alert = firing();
      // The engine lists it as firing only where its refusal says nothing of an answer.
      screen!.setList(details === undefined ? [alert] : []);
      await announce(alert, 1_000);
      act(() => button('Acknowledge…', strip()!).click());
      await act(async () => {
        button('Acknowledge', dialog()!).click();
        await vi.advanceTimersByTimeAsync(0);
      });
      return dialog()!;
    };
    const at = new Date(2026, 11, 4, 14, 30).getTime();
    vi.setSystemTime(at + 20_000);
    await startScreen();
    const close = async () => {
      await act(() => vi.advanceTimersByTimeAsync(500));
      act(() => button('Close', dialog()!.querySelector('footer')!).click());
    };

    expect((await refusedWith({ by: 'Sara', at, note: 'replacing the PSU' })).querySelector('[role="status"]')?.textContent).toBe(
      'Sara acknowledged this 21 seconds ago: “replacing the PSU”.',
    );
    expect(dialog()!.textContent).toContain('Already answered');
    expect(dialog()!.textContent).not.toContain('the alert is acknowledged already');
    expect(dialog()!.querySelector('[role="alert"]')).toBeNull();
    expect(() => button('Acknowledge', dialog()!)).toThrow();
    expect(useToasts.getState().toasts).toEqual([]);
    await close();
    expect(dialog()).toBeNull();

    // Nobody's name, no note, and a page that was left open since the day before.
    const yesterday = new Date(2026, 11, 3, 23, 5).getTime();
    expect((await refusedWith({ by: null, at: yesterday, note: ' ' })).querySelector('[role="status"]')?.textContent).toBe(
      'Somebody acknowledged this at 23:05 on 2026-12-03.',
    );
    await close();

    // A conflict that does not say who was first is a refusal like any other.
    expect((await refusedWith(undefined)).querySelector('[role="alert"]')?.textContent).toBe('the alert is acknowledged already');
    expect(button('Acknowledge', dialog()!)).toBeTruthy();
  });

  it('two people take one alert: the second is told about the first, keeps what was typed, and puts it on top or leaves it', async () => {
    await startScreen();
    const alert = firing({ title: 'Core switch is not answering' });
    const at = Date.now();
    await announce(alert, 3_000);
    act(() => button('Acknowledge…', strip()!).click());
    type(dialog()!.querySelector('textarea')!, 'in the closet now');
    type(dialog()!.querySelector('input')!, ' Omar ');
    const press = (name: string) =>
      act(async () => {
        button(name, dialog()!).click();
        await vi.advanceTimersByTimeAsync(0);
      });
    const sent = () => engine.calls.filter(({ method }) => method === 'alerts.ack').map(({ params }) => params);
    const says = () => dialog()?.querySelector('[role="status"]')?.textContent;
    const mine = { id: alert.id, note: 'in the closet now', author: 'Omar' };

    engine.answers['alerts.get'] = { ...alert, state: 'acknowledged', acked_at: at, acked_by: 'Sara', ack_note: 'on my way' };
    engine.answers['alerts.ack'] = new RpcError('conflict', 'Sara has already acknowledged that alert', { by: 'Sara', at, note: 'on my way' });
    screen!.setList([]);
    await press('Acknowledge');
    expect(sent()).toEqual([{ ...mine, seen: null }]);
    expect(says()).toBe('Sara acknowledged this 3 seconds ago: “on my way”.');
    expect(strip(), 'it rings here no more').toBeNull();
    expect(dialog()?.querySelector('textarea')?.value).toBe('in the closet now');
    // The second press of a double click was not meant for what has just appeared there.
    await press('Put mine on top');
    expect(sent()).toHaveLength(1);
    await press('Close');
    expect(says(), 'nor may it take the sentence away unread').toContain('Sara acknowledged this');
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    expect(says()).toBe('Sara acknowledged this 5 seconds ago: “on my way”.');

    // A third was quicker again, and is named as well: nobody's goes without a word.
    const third = { by: 'Lina', at: Date.now() - 1_000, note: null };
    engine.answers['alerts.ack'] = new RpcError('conflict', 'Lina has already acknowledged that alert', third);
    await press('Put mine on top');
    expect(sent()[1]).toEqual({ ...mine, seen: { at } });
    expect(says()).toBe('Lina acknowledged this 1 second ago.');

    // Whoever pressed again had read Sara's name, not Lina's.
    await press('Put mine on top');
    expect(sent()).toHaveLength(2);
    engine.answers['alerts.ack'] = {};
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    await press('Put mine on top');
    expect(sent()[2]).toEqual({ ...mine, seen: { at: third.at } });
    expect(dialog()).toBeNull();

    // The name is remembered for the next alert, the note is not.
    await announce(firing(), 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    expect(dialog()?.querySelector('input')?.value).toBe(' Omar ');
    expect(dialog()?.querySelector('textarea')?.value).toBe('');
  });

  it('a third person who takes it while the second is reading is named in place of the first, and not answered over unread', async () => {
    await startScreen();
    const alert = firing();
    await announce(alert, 3_000);
    act(() => button('Acknowledge…', strip()!).click());
    const press = (name: string) =>
      act(async () => {
        button(name, dialog()!).click();
        await vi.advanceTimersByTimeAsync(0);
      });
    const says = () => dialog()?.querySelector('[role="status"]')?.textContent;
    const at = Date.now() - 2_000;
    engine.answers['alerts.get'] = { ...alert, state: 'acknowledged', acked_at: at, acked_by: 'Sara', ack_note: null };
    engine.answers['alerts.ack'] = new RpcError('conflict', 'taken', { by: 'Sara', at, note: null });
    await press('Acknowledge');
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    expect(says()).toBe('Sara acknowledged this 4 seconds ago.');

    const lina = Date.now();
    engine.answers['alerts.get'] = { ...alert, state: 'acknowledged', acked_at: lina, acked_by: 'Lina', ack_note: 'at the rack' };
    await act(async () => {
      void queries.invalidateQueries({ queryKey: rpcQueryKey('alerts.get', { id: alert.id }) });
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(says()).toBe('Lina acknowledged this just now: “at the rack”.');
    const sent = () => engine.calls.filter(({ method }) => method === 'alerts.ack').map(({ params }) => params);
    await press('Put mine on top');
    expect(sent()).toHaveLength(1);
    await act(() => vi.advanceTimersByTimeAsync(500));
    await press('Put mine on top');
    expect(sent()[1]).toMatchObject({ seen: { at: lina } });
  });

  it('what failed while it was put on top is said beside whose stands', async () => {
    await startScreen();
    await announce(firing(), 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    const press = (name: string) =>
      act(async () => {
        button(name, dialog()!).click();
        await vi.advanceTimersByTimeAsync(600);
      });
    engine.answers['alerts.ack'] = new RpcError('conflict', 'taken', { by: 'Sara', at: Date.now(), note: null });
    await press('Acknowledge');
    expect(dialog()?.querySelector('[role="alert"]')).toBeNull();
    engine.answers['alerts.ack'] = new RpcError('unavailable', 'Nocturne cannot be reached', undefined);
    await press('Put mine on top');
    expect(dialog()?.querySelector('[role="alert"]')?.textContent).toBe('Nocturne cannot be reached');
    expect(dialog()?.querySelector('[role="status"]')?.textContent).toContain('Sara acknowledged this');
  });

  it('while monitoring is switched off the strip says since when nobody looked, of what only monitoring can tell', async () => {
    const off = 'Monitoring is switched off: nothing here has been looked at since 14:02';
    await startScreen({ desktop: true }, off);
    const raised = firing({ severity: 'critical', title: 'Somebody is trying passwords', rule_id: null, rule_name: 'detections' });
    await announce(raised, 3_000);
    expect(strip()?.textContent).not.toContain(off);
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times');
    await announce(firing({ severity: 'high', title: 'Too many wrong passwords', rule_id: null, rule_name: 'detections' }), 3_000);
    act(() => button('1 more needs attention', strip()!).click());
    expect(list()?.textContent, 'neither of them waits for monitoring').not.toContain(off);
    act(() => button('1 more needs attention', strip()!).click());
    await announce(firing({ severity: 'critical', title: 'Core switch is not answering' }), 3_000);
    expect(strip()?.textContent).toContain(`Core switch is not answering`);
    expect(strip()?.textContent).toContain(off);
    act(() => button('2 more need attention', strip()!).click());
    expect(list()?.textContent?.split(off), 'once, not on each line').toHaveLength(2);
  });

  it('the dialog shows why the engine refused, and stays', async () => {
    const started = await startScreen();
    const alert = firing();
    await announce(alert, 1_000);
    act(() => button('Acknowledge…', strip()!).click());
    engine.answers['alerts.ack'] = new Error('the disk is full');
    await act(async () => {
      button('Acknowledge', dialog()!).click();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(dialog()?.querySelector('[role="alert"]')?.textContent).toBe('the disk is full');
    expect(button('Acknowledge', dialog()!)).toBeTruthy();
    // Said there, and not a second time in a corner; and not of the next alert.
    expect(useToasts.getState().toasts).toEqual([]);
    act(() => button('Cancel', dialog()!).click());
    act(() => button('Acknowledge…', strip()!).click());
    expect(dialog()?.querySelector('[role="alert"]')).toBeNull();
    // Nor beside what somebody else has done about it since.
    await act(async () => {
      button('Acknowledge', dialog()!).click();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(dialog()?.querySelector('[role="alert"]')).not.toBeNull();
    await act(async () => {
      started.change({ ...alert, state: 'acknowledged', acked_at: Date.now() });
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(dialog()?.textContent).toContain('Already answered');
    expect(dialog()?.querySelector('[role="alert"]')).toBeNull();
  });

  it('says why a test makes no sound here, and how many alerts made none', async () => {
    const started = await startScreen({ desktop: false });
    act(() => started.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' }));
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(strip()?.textContent).toContain('Test of Nocturne screens — no device is in trouble');
    expect(strip()?.getAttribute('data-tone')).toBe('info');
    expect(strip()?.querySelector('[data-tone="info"]')?.textContent).toBe('Test');
    expect([...strip()!.querySelectorAll('button')].map((found) => found.textContent)).toEqual(['Turn on sound here', 'Dismiss', 'Mute here']);
    expect(strip()?.textContent).toContain('No sound yet: this browser plays sound only after you click on the page.');
    expect(button('Turn on sound here', strip()!)).toBeTruthy();
    act(() => button('Dismiss', strip()!).click());
    expect(strip()).toBeNull();

    act(() => started.click());
    for (let index = 0; index < 14; index += 1) await announce(firing({ severity: 'high' }), 3_000);
    expect(strip()?.textContent).toContain('2 alerts made no sound: too many at once');
    expect(() => button('Turn on sound here', strip()!)).toThrow();
  });

  it('offers to turn sound on once, however many alerts wait for it', async () => {
    await startScreen({ desktop: false });
    for (const title of ['Uplink errors', 'Fan speed high']) await announce(firing({ title }), 1_000);
    act(() => button('1 more needs attention', strip()!).click());
    expect(list()?.querySelectorAll('li')).toHaveLength(2);
    const offers = [...document.querySelectorAll('button')].filter((found) => found.textContent === 'Turn on sound here');
    expect(offers).toEqual([button('Turn on sound here', strip()!)]);
  });

  // Rendering 230 rows takes a second or two of a processor, and a machine that builds something else has less to give.
  it('a network that loses its core is listed a hundred alerts at a time, all of them within reach', { timeout: 30_000 }, async () => {
    const started = await startScreen();
    started.setList(Array.from({ length: 230 }, (_, index) => firing({ severity: 'high', title: `Access switch ${index}` })));
    act(() => started.reconnect());
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    act(() => button('229 more need attention', strip()!).click());
    const rows = () => list()!.querySelectorAll('li [aria-describedby]').length / 3;
    expect(rows()).toBe(100);
    act(() => button('Show 100 more of 130', list()!).click());
    act(() => button('Show 30 more of 30', list()!).click());
    expect(rows()).toBe(230);
    expect(list()!.textContent).not.toContain('Show');
    // Or all of them where alerts live, which closes the list.
    act(() => [...list()!.querySelectorAll('a')].find((link) => link.textContent === 'Open Monitoring → Alerts')!.click());
    expect([list(), address]).toEqual([null, '/monitoring/alerts']);
  });
});
