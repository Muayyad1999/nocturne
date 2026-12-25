/**
 * "The lab Campus has this address too. [Look there]"
 *
 * An answer is about one network. When another one has the same thing, the
 * panel says which it answered for and offers to ask the other, so that nobody
 * walks to a cupboard because of a simulated switch port.
 */

import { useEffect, useRef } from 'react';
import { Button } from '@/design/Button';
import { LabPill } from '@/design/StatusPill';
import type { InNetwork, Node } from '@/api/types/topology';
import styles from './Elsewhere.module.css';
import { hasToSay, networkName, sameNetwork, type AnswerFrom } from './network';

export interface ElsewhereProps {
  /** Whose the answer is, or `null` while there is none to speak of. */
  answer: AnswerFrom | null;
  /** What the other network has: "this address", "both ends". */
  what: string;
  /** Whether the network that was asked has it: only then has another it *too*. */
  found: boolean;
  /** What is drawn beside the answer; see `hasToSay`. */
  nodes: readonly Node[];
  /** Ask the same question in another network. */
  onLook: (network: InNetwork) => void;
}

/** `the lab Campus` at the beginning of a sentence. */
function sentenceStart(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}

export function Elsewhere({ answer, what, found, nodes, onLook }: ElsewhereProps) {
  const here = useRef<HTMLParagraphElement>(null);
  const lookedIn = useRef<InNetwork | undefined>(undefined);

  // The button that was pressed goes with the answer it stood under, and the
  // focus would go with it, to the top of the page. Whoever pressed it goes on
  // from the sentence that says whose the new answer is, and has it read out.
  useEffect(() => {
    if (!answer || lookedIn.current === undefined) return;
    if (!sameNetwork(answer.network, lookedIn.current)) return;
    lookedIn.current = undefined;
    // Who has gone on to something else in the meantime stays there.
    if (document.activeElement === document.body) here.current?.focus();
  });

  if (!answer) return null;
  const { network, alsoIn } = answer;
  if (alsoIn.length === 0 && !hasToSay(network, nodes)) return null;
  return (
    <section className={styles.elsewhere} aria-label="Which network this is about">
      <p ref={here} className={styles.here} tabIndex={-1}>
        {network && <LabPill />}
        This is about {networkName(network)}.
      </p>
      {alsoIn.length > 0 && (
        <ul>
          {alsoIn.map((other) => (
            <li key={other?.lab_id ?? 'real'}>
              <span>
                {sentenceStart(networkName(other))} has {what}
                {found && ' too'}.
              </span>
              <Button
                size="sm"
                aria-label={`Look there, in ${networkName(other)}`}
                onClick={() => {
                  lookedIn.current = other;
                  onLook(other);
                }}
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
