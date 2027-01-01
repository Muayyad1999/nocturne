/**
 * Places (`nocturne-places`): where the record and the network disagree.
 * See `./door` for the words used here.
 *
 * A proposal: no engine answers these methods yet, and whoever builds them may
 * change what stands here together with the page.
 */
import type { Basis, Op, Ref } from './door';

/** `review.summary` → how much waits. Findings and proposals are counted apart. */
export interface ReviewSummary {
  findings: number;
  proposals: number;
  /** Findings by the word of their kind. */
  words: Record<string, number>;
}

/** `review.list` {@link ReviewParams} → `Rows<Finding>`. */
export interface ReviewParams {
  words?: string[];
  proposals?: boolean;
  in?: Ref;
  state?: 'open' | 'resting';
  limit?: number;
  cursor?: string;
}

export interface Finding {
  key: string;
  word: string;
  /** One sentence. */
  text: string;
  port?: Ref;
  refs: { ref: Ref; name: string }[];
  /** What the record says, and what the network shows. */
  written?: { text: string; basis?: Basis };
  seen?: { text: string; basis?: Basis };
  /** Which of the two is probably right, said and never acted on. */
  leans?: 'written' | 'seen' | 'cannot_tell';
  since: number;
  /** "since 3 Dec; on and off six times". */
  story?: string;
  offers: { label: string; op?: Op }[];
}

/** `review.settle` {@link SettleParams} → `Applied`. */
export interface SettleParams {
  keys: string[];
  do: 'take' | 'keep' | 'ignore';
  story?: number;
  why?: string;
  until?: number;
}
