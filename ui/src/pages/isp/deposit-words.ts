/** What a deposit is now, and what can be done with it. No React in here. */

import type { Deposit, DepositState } from '@/api/types/isp';
import type { StatusTone } from '@/design/tone';
import { named } from './bidi';
import { dayText, type Offset } from './calendar';
import type { DepositStep } from './DepositDialogs';

export const DEPOSIT_WORDS: Record<DepositState, { label: string; tone: StatusTone }> = {
  held: { label: 'Held', tone: 'info' },
  given_back: { label: 'Given back', tone: 'ok' },
  kept: { label: 'Kept', tone: 'warn' },
  void: { label: 'Void', tone: 'maint' },
};

/** How it ended, in one line; empty while it is held. */
export function endText(deposit: Deposit, calendar: Offset): string {
  if (deposit.state === 'held') return '';
  const by = deposit.ended_by === '' ? '' : ` by ${named(deposit.ended_by)}`;
  const why = deposit.ended_note === '' ? '' : `: ${deposit.ended_note}`;
  return `on ${dayText(deposit.ended_at, calendar)}${by}${why}`;
}

/** Ends that were taken back, oldest first, each with its reason. */
export function undoneText(deposit: Deposit, calendar: Offset): string[] {
  return deposit.undone.map(
    (end) =>
      `marked ${DEPOSIT_WORDS[end.state].label.toLowerCase()} on ${dayText(end.ended_at, calendar)}, and taken back: ${end.reason}`,
  );
}

export const STEP_WORDS: Record<DepositStep, string> = {
  give_back: 'Give back…',
  keep: 'Keep…',
  reopen: 'Hold it again…',
  void: 'Void…',
};

export function depositSteps(deposit: Pick<Deposit, 'state'>): DepositStep[] {
  switch (deposit.state) {
    case 'held':
      return ['give_back', 'keep', 'void'];
    case 'given_back':
    case 'kept':
      return ['reopen'];
    default:
      return [];
  }
}
