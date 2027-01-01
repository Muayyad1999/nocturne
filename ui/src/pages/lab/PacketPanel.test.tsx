// @vitest-environment happy-dom
/**
 * The list of packets in the hands of a person: choosing, stepping, playing,
 * and twenty thousand lines of it. What is recorded is made up here;
 * `tests/lab-packets.spec.ts` follows real ones.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LabView, NodeView, PacketEvent } from '@/api/types/lab';
import { formatCount } from '@/lib/format';
import { PacketPanel } from './PacketPanel';
import { EVERYTHING, recorded, STEP_MS, withEnds, type PacketFilter } from './packets';
import { createRecorder, type RecorderStore } from './recorder';

const node = (id: number, name: string) =>
  ({ id, name, powered: true, interfaces: [], mgmt_ip: null }) as unknown as NodeView;

const LAB = {
  id: 'campus',
  name: 'Campus',
  running: true,
  speed: 1,
  snapshot: { nodes: [node(1, 'PC1'), node(2, 'SW1')], links: [], notes: [] },
} as unknown as LabView;

const event = (seq: number, more: Partial<PacketEvent> = {}): PacketEvent => ({
  seq,
  pdu: seq,
  time: seq * 1000,
  kind: 'forwarded',
  at: 2,
  protocol: 'ICMP',
  summary: `packet ${seq}`,
  layers: [{ layer: 3, title: 'IPv4', lines: ['TTL 64'] }],
  decision: `SW1 sends ${seq} on`,
  interface: 'Gi0/1',
  parent: 0,
  ...more,
});

let host: HTMLElement;
let root: Root;
let store: RecorderStore;
let filter: PacketFilter;

function show() {
  act(() =>
    root.render(
      <PacketPanel
        lab={LAB}
        store={store}
        filter={filter}
        onFilter={(next) => {
          filter = next;
          show();
        }}
        onAgain={() => undefined}
        onStart={() => undefined}
        starting={false}
        device={null}
        onSendFrom={() => undefined}
        onSendTo={() => undefined}
        onClose={() => undefined}
      />,
    ),
  );
}

const have = (events: PacketEvent[], forgotten = 0) =>
  act(() => store.setState(({ recording }) => ({ recording: recorded(recording, events, { forgotten }) })));
const lines = () => [...host.querySelectorAll('[role="option"]')];
const chosen = () => store.getState().current?.seq ?? null;
const button = (name: string) => {
  const found = [...host.querySelectorAll('button')].find(
    (one) => (one.getAttribute('aria-label') ?? one.textContent) === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
};
const press = (key: string, on: Element = document.body) =>
  act(() => on.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })));

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
  // Nothing has a size here, and a list without one shows no line.
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(240);
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(400);
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  store = createRecorder();
  store.setState({ state: { name: 'on' } });
  filter = EVERYTHING;
  show();
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('the list of packets', () => {
  it('has twenty thousand lines and draws the few that are seen', () => {
    have(Array.from({ length: 20_000 }, (_value, index) => event(index + 1)), 350);
    expect(lines().length).toBeGreaterThan(5);
    expect(lines().length).toBeLessThan(80);
    const many = formatCount(20_000);
    expect(host.textContent).toContain(`${many} events`);
    expect(host.textContent).toContain(`Only the last ${many} are kept; 350 older ones are gone`);
  });

  it('shows the chosen one layer by layer, with what the device decided', () => {
    have([event(1), event(2, { kind: 'dropped', decision: 'access list 101 denies it' })]);
    act(() => (lines()[1] as HTMLElement).click());
    expect(host.textContent).toContain('Dropped at SW1');
    expect(host.textContent).toContain('access list 101 denies it');
    expect(host.textContent).toContain('TTL 64');
    expect(lines()[1]?.getAttribute('aria-selected')).toBe('true');
  });

  it('says that an event was at a device that is not in the lab any more', () => {
    have([event(1, { at: 77 })]);
    act(() => (lines()[0] as HTMLElement).click());
    expect(host.textContent).toContain('a device that is gone');
  });
});

describe('the keys', () => {
  beforeEach(() => have([event(1), event(2, { protocol: 'ARP' }), event(3)]));

  it('step through what the list shows, and stop at its ends', () => {
    press('ArrowRight');
    expect(chosen()).toBe(1);
    act(() => show());
    filter = { ...EVERYTHING, protocol: 'ICMP' };
    show();
    press('ArrowRight');
    expect(chosen()).toBe(3);
    press('ArrowRight');
    expect(chosen()).toBe(3);
    press('ArrowLeft');
    expect(chosen()).toBe(1);
  });

  it('are left alone where something else has a use for them', () => {
    press('ArrowRight', host.querySelector('select')!);
    press(' ', button('Only dropped'));
    const input = host.appendChild(document.createElement('input'));
    press('ArrowRight', input);
    const drawer = document.body.appendChild(document.createElement('div'));
    drawer.setAttribute('role', 'dialog');
    press('ArrowRight');
    drawer.remove();
    expect(chosen()).toBeNull();
    expect(store.getState().playing).toBe(false);
    press('ArrowRight', button('Only dropped'));
    expect(chosen()).toBe(1);
  });

  it('play and pause with Space, one event after the other at the chosen speed', () => {
    act(() => store.setState({ speed: 2 }));
    press(' ');
    expect(chosen()).toBe(1);
    act(() => void vi.advanceTimersByTime(STEP_MS / 2));
    expect(chosen()).toBe(2);
    press(' ');
    act(() => void vi.advanceTimersByTime(STEP_MS * 5));
    expect(chosen()).toBe(2);
    expect(store.getState().playing).toBe(false);
  });
});

describe('playing', () => {
  it('waits at the end of what is still being recorded, and goes on with what comes', () => {
    have([event(1)]);
    press(' ');
    act(() => void vi.advanceTimersByTime(STEP_MS * 3));
    expect(store.getState().playing).toBe(true);
    have([event(2)]);
    act(() => void vi.advanceTimersByTime(STEP_MS));
    expect(chosen()).toBe(2);
  });

  it('is over with a test packet that has ended, and begins again from its start', () => {
    have([event(1, { trace: 4 }), event(2), event(3, { trace: 4, kind: 'delivered' })]);
    act(() =>
      store.setState(({ recording }) => ({
        recording: withEnds(recording, [{ trace_id: 4, ok: true, summary: 'it was delivered' }]),
      })),
    );
    filter = { ...EVERYTHING, trace: 4 };
    show();
    expect(host.textContent).toContain('It arrived');
    press(' ');
    act(() => void vi.advanceTimersByTime(STEP_MS * 3));
    expect(chosen()).toBe(3);
    expect(store.getState().playing).toBe(false);
    press(' ');
    expect(chosen()).toBe(1);
  });
});
