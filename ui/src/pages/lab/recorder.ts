/**
 * The recording of one lab while *Follow packets* is on.
 *
 * It is a store beside React: ten batches a second arrive, and only the list
 * and the packet on the canvas look at it, not the whole editor.
 *
 * Order matters here. Turning the recording on and off are two calls that can
 * overtake each other on the way, and the page asks for both within a moment
 * when somebody leaves and comes back: they stand in line, per lab. And a
 * batch that does not carry on where the recording ends (this page was not
 * listening, the connection was down) is not put behind the hole: what is
 * missing is asked for first.
 */

import { useEffect, useState } from 'react';
import { createStore, type StoreApi } from 'zustand';
import { rpc, subscribe } from '@/api/client';
import { toRpcError, type RpcError } from '@/api/errors';
import type {
  LabsChangedEvent,
  LabsPacketsEvent,
  LabsTraceDoneEvent,
  PacketEvent,
  PacketPage,
} from '@/api/types/lab';
import { carriesOn, NOTHING_RECORDED, recorded, withEnds, type Recording } from './packets';

/** As much as `labs.packets` hands out at once. */
const PAGE = 5_000;

export type RecorderState =
  /** The lab does not run, or the packets are not being followed. */
  | { name: 'off' }
  | { name: 'starting' }
  | { name: 'on' }
  /** Somebody turned it off elsewhere; what was recorded until then is still here. */
  | { name: 'ended' }
  | { name: 'failed'; error: RpcError };

export interface Recorder {
  state: RecorderState;
  recording: Recording;
  /** The event being looked at. It stays when the list has let go of it. */
  current: PacketEvent | null;
  playing: boolean;
  /** One of {@link PLAY_SPEEDS}. */
  speed: number;
}

export type RecorderStore = StoreApi<Recorder>;

export function createRecorder(): RecorderStore {
  return createStore<Recorder>(() => ({
    state: { name: 'off' },
    recording: NOTHING_RECORDED,
    current: null,
    playing: false,
    speed: 1,
  }));
}

/** One line per lab for turning the recording on and off. */
const inLine = new Map<string, Promise<unknown>>();

function capture(labId: string, on: boolean): Promise<unknown> {
  const before = inLine.get(labId) ?? Promise.resolve();
  const turn = before.then(
    () => rpc('labs.capture', { lab_id: labId, on }),
    () => rpc('labs.capture', { lab_id: labId, on }),
  );
  inLine.set(labId, turn);
  return turn;
}

/** Records lab `labId` into `store` until the returned function is called. */
export function record(labId: string, store: RecorderStore): () => void {
  let over = false;
  let filling = false;
  let again = false;

  store.setState({ state: { name: 'starting' }, recording: NOTHING_RECORDED, current: null, playing: false });

  const change = (next: (recording: Recording) => Recording) =>
    store.setState(({ recording }) => ({ recording: next(recording) }));
  const failed = (error: unknown) => {
    if (over) return;
    store.setState({ playing: false, state: { name: 'failed', error: toRpcError(error) } });
  };

  /** Everything after the last event known, page by page. */
  const fill = async () => {
    if (filling) {
      again = true;
      return;
    }
    filling = true;
    try {
      do {
        again = false;
        for (;;) {
          const { last } = store.getState().recording;
          const page = await rpc<PacketPage>('labs.packets', {
            lab_id: labId,
            limit: PAGE,
            ...(last === null ? {} : { after_seq: last }),
          });
          if (over) return;
          change((recording) => withEnds(recorded(recording, page.events, page), page.traces));
          if (!page.capture) {
            store.setState({ state: { name: 'ended' } });
            return;
          }
          if (page.events.length < PAGE) break;
        }
      } while (again);
      store.setState({ state: { name: 'on' } });
    } catch (error) {
      failed(error);
    } finally {
      filling = false;
    }
  };

  const listening = [
    subscribe<LabsPacketsEvent>('labs.packets', ({ payload }) => {
      if (payload.lab_id !== labId) return;
      const { state, recording } = store.getState();
      // Before the first page there is nothing to carry on from. With the
      // recording off a packet that was sent from here is still followed.
      if (!filling && state.name !== 'on' && state.name !== 'ended') return;
      if (filling || !carriesOn(recording, payload.events)) void fill();
      else change((known) => recorded(known, payload.events, payload));
    }),
    subscribe<LabsTraceDoneEvent>('labs.trace_done', ({ payload }) => {
      if (payload.lab_id === labId) change((recording) => withEnds(recording, [payload]));
    }),
    // Said when somebody turns the recording on or off, among other things.
    subscribe<LabsChangedEvent>('labs.changed', ({ payload }) => {
      const { name } = store.getState().state;
      if (payload.lab_id !== labId || payload.reason !== 'updated') return;
      if (name === 'on' || name === 'ended') void fill();
    }),
  ];

  capture(labId, true).then(() => (over ? undefined : fill()), failed);

  return () => {
    over = true;
    for (const stop of listening) stop();
    // A lab that has stopped meanwhile records nothing any more, which is
    // what was wanted.
    capture(labId, false).catch(() => undefined);
    store.setState({
      state: { name: 'off' },
      recording: NOTHING_RECORDED,
      current: null,
      playing: false,
    });
  };
}

/**
 * The recorder of this page: it runs while `on`, and begins again when the
 * lab was started anew or `again` is called.
 */
export function useRecorder(labId: string, on: boolean): { store: RecorderStore; again: () => void } {
  const [store] = useState(createRecorder);
  const [run, setRun] = useState(0);

  useEffect(() => (on ? record(labId, store) : undefined), [labId, on, run, store]);

  // A lab that was stopped and started before this page noticed has a new
  // simulator with nothing recorded, and its numbers begin again. One that
  // was being reset refused, and can be asked now.
  useEffect(() => {
    if (!on) return;
    return subscribe<LabsChangedEvent>('labs.changed', ({ payload }) => {
      if (payload.lab_id !== labId) return;
      const refused = store.getState().state.name === 'failed' && payload.reason === 'topology';
      if (payload.reason === 'started' || refused) setRun((count) => count + 1);
    });
  }, [labId, on, store]);

  return { store, again: () => setRun((count) => count + 1) };
}
