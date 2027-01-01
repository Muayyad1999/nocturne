/** What stands in the way of a step, each with the ways out it offers. */

import { CircleAlert, CircleHelp, Info } from 'lucide-react';
import type { Candidate, Level, Op, Problem } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Name } from '../shared/Way';
import styles from './Problems.module.css';

const ICONS = { stop: CircleAlert, reason: CircleHelp, look: Info } as const satisfies Record<Level, unknown>;

export interface ProblemListProps {
  problems: readonly Problem[];
  /** One of the names offered was meant. */
  onMeant?: (said: string, candidate: Candidate, problem: Problem) => void;
  /** A way out was chosen. */
  onWayOut?: (op: Op, label: string) => void;
  disabled?: boolean;
}

export function ProblemList({ problems, onMeant, onWayOut, disabled }: ProblemListProps) {
  return (
    <ul className={styles.list}>
      {problems.map((problem, at) => {
        const names = [...(problem.candidates ?? []), ...(problem.near ?? [])];
        const { said } = problem;
        return (
          <li key={at} className={styles.problem} data-level={problem.level}>
            <Icon icon={ICONS[problem.level]} size={14} className={styles.icon} />
            <div className={styles.body}>
              <p className={styles.text}>{problem.text}</p>
              {((onMeant && said !== undefined && names.length > 0) || (onWayOut && problem.offers)) && (
                <div className={styles.ways}>
                  {onMeant &&
                    said !== undefined &&
                    names.map((candidate) => (
                      <Button
                        key={candidate.ref}
                        size="sm"
                        disabled={disabled}
                        title={candidate.line}
                        onClick={() => onMeant(said, candidate, problem)}
                      >
                        <span>
                          <Name>{candidate.name}</Name>
                          {candidate.line && <span className={styles.line}> {candidate.line}</span>}
                        </span>
                      </Button>
                    ))}
                  {onWayOut &&
                    problem.offers?.map((offer) => (
                      <Button key={offer.label} size="sm" disabled={disabled} onClick={() => onWayOut(offer.op, offer.label)}>
                        {offer.label}
                      </Button>
                    ))}
                </div>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
