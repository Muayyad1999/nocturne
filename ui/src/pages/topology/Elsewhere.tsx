/**
 * "The lab Campus has this address too. [Look there]"
 *
 * An answer is about one network. When another one has the same thing, the
 * panel says which it answered for and offers to ask the other, so that nobody
 * walks to a cupboard because of a simulated switch port.
 */

import { Button } from '@/design/Button';
import { LabPill } from '@/design/StatusPill';
import type { InNetwork } from '@/api/types/topology';
import styles from './Elsewhere.module.css';
import { networkName, type AnswerFrom } from './network';

export interface ElsewhereProps extends AnswerFrom {
  /** What the other network has as well: "this address", "both ends". */
  what: string;
  /** There is more than one network on the map, so an answer of a lab says so. */
  several: boolean;
  /** Ask the same question in another network. */
  onLook: (network: InNetwork) => void;
}

/** `the lab Campus` at the beginning of a sentence. */
function sentenceStart(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}

export function Elsewhere({ network, alsoIn, what, several, onLook }: ElsewhereProps) {
  if (alsoIn.length === 0 && !(several && network)) return null;
  return (
    <section className={styles.elsewhere} aria-label="Which network this is about">
      <p className={styles.here}>
        {network && <LabPill />}
        This is about {networkName(network)}.
      </p>
      {alsoIn.length > 0 && (
        <ul>
          {alsoIn.map((other) => (
            <li key={other?.lab_id ?? 'real'}>
              <span>
                {sentenceStart(networkName(other))} has {what} too.
              </span>
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Look there, in ${networkName(other)}`}
                onClick={() => onLook(other)}
              >
                Look there
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
