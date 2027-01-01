/**
 * Whether the dead-man has been seen to work on this radio (`changes.proofs`).
 *
 * The engine refuses to arm a revert it has no valid proof for, so a plan
 * that arms one has one. It is shown all the same, because the person who
 * approves the plan trusts the link to that revert: when it was tested, how
 * punctual it was, and whether its own run can interrupt the link.
 */

import { Link } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { ChangesProofsParams, Proof } from '@/api/types/changes';
import { formatDateTime } from '@/lib/time';
import { asSentence, inSeconds, type RadioFacts } from './words';
import styles from './radio.module.css';

function useProofs(facts: RadioFacts) {
  const kept = useHasMethod('changes.proofs');
  const params: ChangesProofsParams = { device_id: facts.deviceId, interface: facts.interface };
  return useRpc<Proof[]>('changes.proofs', params, {
    enabled: kept === true && facts.interface !== undefined,
    invalidateOn: ['changes.changed'],
  });
}

/** What the revert's own run does to the link: the wait for the way home starts again where it can restart the radio. */
function blinkSentence(proof: Proof): string {
  switch (proof.measured.blinked ?? undefined) {
    case true:
      return 'Setting this radio to the value it already had restarted it, so the revert’s own run can interrupt the link.';
    case false:
      return 'Setting this radio to the value it already had did not restart it.';
    default:
      return 'Whether setting this radio to the value it already has restarts it is not known.';
  }
}

function borrowed(proof: Proof): string {
  return proof.real_line_from
    ? ' The line that sets the radio was not tried here: that part is taken from a test on another radio of the same role, software, login and line.'
    : '';
}

/** For the step that arms the dead-man. */
export function ProofLine({ facts }: { facts: RadioFacts }) {
  const proofs = useProofs(facts);
  if (proofs.error) {
    return (
      <p className={styles.text} data-testid="guard-proof">
        Whether the dead-man was ever tested here could not be read: {asSentence(proofs.error.message)}
      </p>
    );
  }
  if (!proofs.data) return null;
  const tests = proofs.data.filter((proof) => proof.kind === 'guard').sort((a, b) => b.at - a.at);
  const proof = tests.find((test) => test.valid) ?? tests[0];
  if (!proof) {
    return (
      <p className={styles.text} data-testid="guard-proof">
        No test of the dead-man on this radio is on record.
      </p>
    );
  }
  const when = <Link to={`/changes/${proof.change_id}`}>{formatDateTime(proof.at)}</Link>;
  return (
    <p className={styles.text} data-testid="guard-proof" data-valid={proof.valid}>
      {proof.valid ? (
        <>
          Tested here at {when}
          {proof.measured.fired_after_s != null && <>: it ran {inSeconds(proof.measured.fired_after_s)} after it was armed</>}
          . {blinkSentence(proof)}
          {borrowed(proof)}
        </>
      ) : (
        <>
          The last test here, at {when}, no longer counts
          {proof.invalid_because ? `: ${asSentence(proof.invalid_because)}` : '.'}
        </>
      )}
    </p>
  );
}

/** What a finished test found: the proof it left. */
export function DrillResult({ facts, changeId }: { facts: RadioFacts; changeId: string }) {
  const proofs = useProofs(facts);
  if (proofs.error) {
    return (
      <p className={styles.text} data-testid="drill-result">
        What this test found could not be read: {asSentence(proofs.error.message)}
      </p>
    );
  }
  if (!proofs.data) return null;
  const proof = proofs.data.find((entry) => entry.change_id === changeId);
  const asked = facts.plan?.guard?.delay_s;
  return (
    <p className={styles.text} data-testid="drill-result">
      {proof ? (
        <>
          {proof.measured.fired_after_s == null
            ? 'The revert ran; how long after it was armed was not recorded.'
            : `The revert ran ${inSeconds(proof.measured.fired_after_s)} after it was armed${asked === undefined ? '' : `, for a delay of ${inSeconds(asked)}`}.`}{' '}
          {blinkSentence(proof)}
          {borrowed(proof)}
          {!proof.valid && ` It no longer counts${proof.invalid_because ? `: ${asSentence(proof.invalid_because)}` : '.'}`}
        </>
      ) : (
        'No proof of this test is on record, so no plan will rest on it.'
      )}
    </p>
  );
}
