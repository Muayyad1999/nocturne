/**
 * Places (`nocturne-places`): where the record and the network disagree.
 * See `./door` for the words used here.
 *
 * Nothing of a list is stored. What somebody puts right is gone with the next
 * question; `review.changed {place_ids}` says when to ask it.
 */
import type { Basis, Op, Ref } from './door';

export type ReviewWord = 'site_differs' | 'device_gone' | 'same_name' | 'site_without_building';

/** `review.summary` `{}` → how much waits. Findings and proposals apart. */
export interface ReviewSummary {
  findings: number;
  /** Always 0 until cables are compared with what neighbours say. */
  proposals: number;
  /** Findings by the word of their kind; one without any is missing. */
  words: Partial<Record<ReviewWord, number>>;
}

/** `review.list` {@link ReviewParams} → `Rows<Finding>`. */
export interface ReviewParams {
  words?: ReviewWord[];
  proposals?: boolean;
  /** A place, by its ref or a typed name. */
  in?: string;
  /** `open` if missing. */
  state?: 'open' | 'resting';
  limit?: number;
  cursor?: string;
}

/** One way to put it right. Its number in the list is the `story` taken. */
export interface ReviewOffer {
  label: string;
  /** What it would write: show it with `dry_run`. */
  ops: Op[];
}

export interface Finding {
  /** The same as long as both sides say the same. */
  key: string;
  word: ReviewWord;
  /** One sentence. */
  text: string;
  port?: Ref;
  /** At most twenty; `more` says how many there are besides. */
  refs: { ref: Ref; name: string }[];
  more?: number;
  /** What the record says, and what the others show. */
  written?: { text: string; basis?: Basis };
  seen?: { text: string; basis?: Basis };
  /** Which of the two is probably right, said and never acted on. */
  leans?: 'written' | 'seen' | 'cannot_tell';
  /** No longer than since then. */
  since: number;
  /** "since 3 Dec; on and off six times". */
  story?: string;
  /** Empty where only a person can put it right: then there is nothing to take. */
  offers: ReviewOffer[];
  /** With `state: 'resting'`: who decided what. */
  rests?: { do: 'keep' | 'ignore'; why?: string; until?: number; by: string; at: number };
}

/**
 * `review.settle` {@link SettleParams} → `Applied`. More than twenty are shown
 * first: with `dry_run`, then with the `hash` of that answer.
 */
export interface SettleParams {
  keys: string[];
  do: 'take' | 'keep' | 'ignore';
  /** The number of the offer taken, the first if missing. */
  story?: number;
  /** Needed with `ignore`. */
  why?: string;
  /** Only with `ignore`: 30 days if missing, a year at most. */
  until?: number;
  dry_run?: boolean;
  hash?: string;
}
