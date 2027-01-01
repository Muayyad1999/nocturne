import { create } from 'zustand';
import type { ConnectionState, TransportKind } from './transport';

interface Connection {
  /** State of the link to the engine. */
  state: ConnectionState;
  /** Which transport is in use; null until one has been chosen. */
  transport: TransportKind | null;
  /** When that state began, in milliseconds since the epoch; null until the first connection is opened. */
  since: number | null;
  /**
   * Whether a connection that dies without a word is noticed within seconds.
   * False with a server from before it sent signs of life, null where the
   * question does not arise (the desktop application).
   */
  watched: boolean | null;
}

/** The connection to the engine, for anything that shows or reacts to it. */
export const useConnection = create<Connection>(() => ({
  state: 'connecting',
  transport: null,
  since: null,
  watched: null,
}));
