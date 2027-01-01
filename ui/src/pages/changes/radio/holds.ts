/**
 * What verification waits for before a radio change is confirmed, as
 * sentences a person can check the plan against (`verify.rs` in
 * `docs/dev/spec-radio.md`).
 */

import { formatNumber } from '@/lib/format';
import { inSeconds, startPeer, type RadioFacts } from './words';

export interface Hold {
  id: string;
  text: string;
}

const dbm = (value: number) => `${formatNumber(value)}\u00a0dBm`;

/** The properties a plan changes, by name: `frequency`, `scan-list`. */
function planned(facts: RadioFacts): string {
  const names = (facts.plan?.changes ?? []).map((change) => change.property);
  return names.length === 0 ? 'nothing' : names.join(', ');
}

function configuration(facts: RadioFacts): Hold {
  return {
    id: 'configuration',
    text: `Nothing else in the configuration of ${facts.device} differs: every other line is compared, and in the radio’s own line only ${planned(facts)} may.`,
  };
}

/**
 * The signal check. Its limit does not exist before the change runs: it is
 * tonight's signal, read just before the frequency is set. So a limit that is
 * missing says nothing about the check by itself; once the change has run,
 * the check's own line is the record of how it came out.
 */
function signal(facts: RadioFacts, ran: boolean): Hold {
  const { device, peer, plan, verify } = facts;
  const [master, slave] = verify?.signal_floor_dbm ?? [null, null];
  if (master == null && slave == null) {
    return {
      id: 'signal',
      text: ran
        ? 'The signal is compared with a reading made just before the frequency was set, where there was one. The checks after the change say how that came out.'
        : `The signal is not much weaker than just before the move. The limit is worked out from a reading made at that moment${
            plan?.home ? '; if the link is down then, there is nothing to compare with and this is not checked' : ''
          }.`,
    };
  }
  const end = (name: string, floor: number | null) =>
    floor == null ? `not checked at ${name}, which reported none` : `at least ${dbm(floor)} at ${name}`;
  return {
    id: 'signal',
    text: `The signal is ${end(device, master)}${peer.read || slave != null ? `, and ${end(peer.name, slave)}` : ''}.`,
  };
}

/** `ran`: the change has been applied, or was tried. */
export function holdsOf(facts: RadioFacts, ran: boolean): Hold[] {
  const { step, device, peer, plan, verify } = facts;
  if (!plan || facts.nothing) return [];
  switch (step) {
    case 'retune': {
      const on = verify?.on ?? plan.to;
      const frequency = on ? `${on.control_mhz}\u00a0MHz` : 'the new frequency';
      return [
        { id: 'master', text: `${device} reports ${frequency} as its control frequency.` },
        {
          id: 'peer',
          text: peer.read
            ? `${peer.name} reports the same frequency, and ${device} as the master it is registered with.`
            : `${device} reports ${peer.name} as registered. ${startPeer(peer)} is not read itself, so what ${device} says of it is all there is.`,
        },
        {
          id: 'stable',
          text: verify
            ? `${startPeer(peer)} stays registered, its uptime growing, for ${inSeconds(verify.stable_s)}.`
            : `${startPeer(peer)} stays registered.`,
        },
        signal(facts, ran),
        configuration(facts),
        ...(plan.guard
          ? [
              {
                id: 'guard',
                text: `${device} has not restarted, its clock was not moved, and the dead-man has not run.`,
              },
            ]
          : []),
      ];
    }
    case 'prepare':
      return [
        { id: 'peer', text: `${device} is registered with ${peer.name}.` },
        { id: 'list', text: 'Its list of frequencies reads exactly as planned.' },
        configuration(facts),
      ];
    case 'survey':
      return [
        { id: 'peer', text: `${startPeer(peer)} is registered again, on the channel the link was on.` },
        { id: 'configuration', text: `The configuration of ${device} is what it was.` },
      ];
    case 'drill':
      return [
        {
          id: 'gone',
          text: plan.guard
            ? `The revert is gone ${inSeconds(plan.guard.delay_s)} after it was armed, give or take what the device type allows.`
            : 'The revert is gone when it should be.',
        },
        { id: 'mark', text: 'Its mark is in the log, so the lines after its own removal ran too.' },
        { id: 'clock', text: `The clock of ${device} was not moved meanwhile.` },
        ...(plan.link_effect === 'none'
          ? []
          : [
              {
                id: 'values',
                text: `The radio’s values read as they were, and ${peer.name} is registered again if it was before.`,
              },
            ]),
      ];
    case 'guard_remove':
      return [{ id: 'gone', text: `A read of ${device} shows no revert of that name.` }];
  }
}
