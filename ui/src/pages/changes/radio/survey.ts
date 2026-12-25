/**
 * What a survey may claim, in words. A radio that decoded nothing has not
 * measured silence, and a survey whose coverage cannot be told rules nothing
 * in or out: these read differently here, because a person picks a channel
 * by them.
 */

import type { Coverage, Survey } from '@/api/types/changes';
import { plural } from '@/lib/format';

/** Above this many, a list of frequencies is shortened to its stretches. */
const LISTED = 12;
/** Neighbouring frequencies this far apart or closer belong to one stretch. */
const STEP_MHZ = 20;

/** `5180–5240, 5745, 5765`: every stretch, whatever its length. */
export function stretches(mhz: readonly number[]): string {
  const sorted = [...new Set(mhz)].sort((a, b) => a - b);
  if (sorted.length <= LISTED) return sorted.join(', ');
  const runs: [number, number][] = [];
  for (const value of sorted) {
    const run = runs[runs.length - 1];
    if (run && value - run[1] <= STEP_MHZ) run[1] = value;
    else runs.push([value, value]);
  }
  return runs.map(([from, to]) => (from === to ? String(from) : `${from}–${to}`)).join(', ');
}

/** What a survey covers, or will cover. */
export function coverageText(covered: Coverage, when: 'before' | 'after'): string {
  if (!covered.known) {
    return when === 'before'
      ? 'Which frequencies it will walk cannot be told, so whatever it hears rules none of them out.'
      : 'Which frequencies it walked cannot be told, so what it did not hear rules none of them out.';
  }
  if (covered.control_mhz.length === 0) {
    return when === 'before' ? 'It will cover no frequency.' : 'It covered no frequency.';
  }
  return `${when === 'before' ? 'It will cover' : 'It covered'} ${plural(covered.control_mhz.length, 'frequency', 'frequencies')}: ${stretches(covered.control_mhz)}\u00a0MHz.`;
}

/** What the survey found, never more than it can claim. */
export function surveyFinding(survey: Survey): string {
  if (!survey.ok) return survey.error ? `The survey failed: ${survey.error}` : 'The survey failed.';
  switch (survey.measures) {
    case 'networks':
      return survey.networks.length === 0
        ? 'No network was decoded. That is not the same as quiet: this survey hears only networks it can decode, and is silent about everything else.'
        : `${plural(survey.networks.length, 'network')} decoded. Whatever cannot be decoded is not in this list.`;
    case 'usage':
      return survey.rows.length === 0
        ? 'It measured nothing.'
        : `How busy ${plural(survey.rows.length, 'frequency was', 'frequencies were')}, as measured.`;
    case 'spectrum':
      return survey.rows.length === 0
        ? 'It measured nothing.'
        : `The power on ${plural(survey.rows.length, 'frequency', 'frequencies')}, as measured.`;
  }
}
