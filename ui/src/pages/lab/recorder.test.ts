/** The recording against an engine that answers, is late, and is turned off by somebody else. */

import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PacketEvent, PacketPage } from '@/api/types/lab';
import { RpcError } from '@/api/errors';
import { createRecorder, record, type RecorderStore } from './recorder';

const engine = vi.hoisted(() => ({
  calls: [] as string[],
  listeners: new Map<string, Set<(event: unknown) => void>>(),
  answer: (_method: string, _params: Record<string, unknown>): unknown => undefined,
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: Record<string, unknown>) => {
    engine.calls.push(
      method === 'labs.capture' ? `capture ${String(params['on'])}` : `packets after ${String(params['after_seq'])}`,
    );
    return engine.answer(method, params);
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const say = (topic: string, payload: object) =>
  engine.listeners.get(topic)?.forEach((handler) => handler({ topic, payload }));

const event = (seq: number): PacketEvent => ({
  seq,
  pdu: 1,
  time: 0,
  kind: 'created',
  at: 1,
  protocol: 'ICMP',
  summary: '',
  layers: [],
  decision: '',
  interface: '',
  parent: 0,
});
const run = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_value, index) => event(from + index));

/** What the lab has kept. */
let kept: PacketEvent[];
let capturing: boolean;
let store: RecorderStore;

function page(after: number | undefined, limit: number): PacketPage {
  const events = kept.filter((one) => after === undefined || one.seq > after).slice(0, limit);
  return {
    events,
    next_seq: events.at(-1)?.seq ?? after ?? 0,
    capacity: 20_000,
    forgotten: 0,
    capture: capturing,
    traces: [],
  };
}

const batch = (events: PacketEvent[]) =>
  say('labs.packets', { lab_id: 'campus', events, next_seq: events.at(-1)?.seq, forgotten: 0 });
const seqs = () => store.getState().recording.events.map((one) => one.seq);
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  engine.calls.length = 0;
  engine.listeners.clear();
  kept = [];
  capturing = false;
  store = createRecorder();
  engine.answer = (method, params) => {
    if (method === 'labs.capture') {
      capturing = params['on'] === true;
      return { capture: capturing };
    }
    return page(params['after_seq'] as number | undefined, params['limit'] as number);
  };
});

describe('the recording of a lab', () => {
  it('reads what there is, page after page, and then what comes', async () => {
    kept = run(1, 12_000);
    record('campus', store);
    expect(store.getState().state.name).toBe('starting');
    await settled();
    expect(engine.calls).toEqual([
      'capture true',
      'packets after undefined',
      'packets after 5000',
      'packets after 10000',
    ]);
    expect(store.getState().state.name).toBe('on');
    batch(run(12_001, 12_003));
    expect(seqs()).toHaveLength(12_003);
    expect(engine.calls).toHaveLength(4);
  });

  it('asks for what it missed instead of closing the hole', async () => {
    kept = run(1, 3);
    record('campus', store);
    await settled();
    kept = run(1, 9);
    batch(run(8, 9));
    await settled();
    expect(seqs()).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
  });

  it('is not disturbed by another lab', async () => {
    record('campus', store);
    await settled();
    say('labs.packets', { lab_id: 'other', events: run(1, 3), next_seq: 3, forgotten: 0 });
    say('labs.trace_done', { lab_id: 'other', trace_id: 1, ok: true, summary: '' });
    expect(seqs()).toEqual([]);
    expect(store.getState().recording.ends.size).toBe(0);
  });

  it('says so when somebody turns it off, and keeps what it has', async () => {
    kept = run(1, 3);
    record('campus', store);
    await settled();
    capturing = false;
    say('labs.changed', { lab_id: 'campus', reason: 'updated' });
    await settled();
    expect(store.getState().state.name).toBe('ended');
    expect(seqs()).toEqual([1, 2, 3]);
    // And when it goes on.
    capturing = true;
    say('labs.changed', { lab_id: 'campus', reason: 'updated' });
    await settled();
    expect(store.getState().state.name).toBe('on');
  });

  it('is turned off when nobody looks, and not before it was turned on', async () => {
    let slow: () => void = () => undefined;
    const answer = engine.answer;
    engine.answer = (method, params) =>
      method === 'labs.capture' && params['on'] === true
        ? new Promise((resolve) => {
            slow = () => resolve(answer(method, params));
          })
        : answer(method, params);
    const stop = record('campus', store);
    await settled();
    stop();
    await settled();
    expect(engine.calls).toEqual(['capture true']);
    slow();
    await settled();
    expect(engine.calls).toEqual(['capture true', 'capture false']);
    expect(capturing).toBe(false);
    expect(store.getState().state.name).toBe('off');
  });

  it('says why it cannot be read', async () => {
    engine.answer = () => {
      throw new RpcError('unavailable', 'the lab is being reset');
    };
    record('campus', store);
    await settled();
    expect(store.getState().state).toMatchObject({
      name: 'failed',
      error: { message: 'the lab is being reset' },
    });
  });
});
